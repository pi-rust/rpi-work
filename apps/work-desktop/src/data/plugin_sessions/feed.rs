//! Local project change signals. No file bodies, external paths, or raw Git paths cross the bridge.
use super::workspaces::git;
use crate::data::plugin_project::visible;
use notify::{EventKind, RecursiveMode, Watcher as _};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::sync::mpsc;

pub(crate) struct Feed {
    pub receiver: mpsc::Receiver<Value>,
    pub grant: &'static str,
    task: tokio::task::JoinHandle<()>,
}
impl Drop for Feed {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn relative(root: &Path, path: &Path) -> Option<String> {
    let relative = path.strip_prefix(root).ok()?;
    let mut checked = root.to_path_buf();
    for part in relative.components() {
        if !matches!(part, std::path::Component::Normal(_)) {
            return None;
        }
        checked.push(part);
        match checked.symlink_metadata() {
            Ok(meta) if meta.is_file() || meta.is_dir() => (),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => (),
            _ => return None,
        }
    }
    let path = relative.to_str()?.replace(std::path::MAIN_SEPARATOR, "/");
    visible(&path).then_some(path)
}
fn watch_dir(root: &Path, directory: &str) -> Result<PathBuf, String> {
    if directory.is_empty() {
        return Ok(root.into());
    }
    let path = root.join(directory);
    if !visible(directory)
        || relative(root, &path).is_none()
        || !path.is_dir()
        || !path.canonicalize().is_ok_and(|p| p == path)
    {
        return Err("请选择项目内可见的普通目录。".into());
    }
    Ok(path)
}
impl Feed {
    pub(super) fn jobs(access: super::persistent::Access, id: String) -> Self {
        let (sender, receiver) = mpsc::channel(4);
        let task = tokio::spawn(async move {
            let mut last = Value::Null;
            loop {
                let scope = access.clone();
                let op = super::persistent::Op::Progress { id: id.clone() };
                let Ok(Ok(job)) = tokio::task::spawn_blocking(move || op.run(scope)).await else {
                    break;
                };
                if last != job {
                    if sender.send(json!({"kind":"job","job":job})).await.is_err() {
                        break;
                    }
                    last = job;
                }
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
        });
        Self {
            receiver,
            grant: "desktop.jobs.subscribe",
            task,
        }
    }

    pub(super) fn files(root: &str, directory: &str) -> Result<Self, String> {
        let root = Path::new(root)
            .canonicalize()
            .map_err(|_| "项目根目录不可用。")?;
        let path = watch_dir(&root, directory)?;
        let (tx, mut rx) = mpsc::channel::<notify::Result<notify::Event>>(64);
        let overflow = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let lost = overflow.clone();
        let mut watcher = notify::recommended_watcher(move |event| {
            if tx.try_send(event).is_err() {
                lost.store(true, std::sync::atomic::Ordering::Release);
            }
        })
        .map_err(|_| "无法创建文件监听。")?;
        watcher
            .watch(&path, RecursiveMode::Recursive)
            .map_err(|_| "无法监听目录。")?;
        let (send, receiver) = mpsc::channel(16);
        let task = tokio::spawn(async move {
            let _watcher = watcher;
            while let Some(event) = rx.recv().await {
                let value = match event {
                    Ok(event)
                        if !event.need_rescan()
                            && !overflow.swap(false, std::sync::atomic::Ordering::AcqRel) =>
                    {
                        let change = match event.kind {
                            EventKind::Access(_) => continue,
                            EventKind::Create(_) => "create",
                            EventKind::Remove(_) => "remove",
                            EventKind::Modify(_) => "modify",
                            _ => "change",
                        };
                        let paths = event
                            .paths
                            .iter()
                            .filter(|p| p.starts_with(&path))
                            .filter_map(|p| relative(&root, p))
                            .take(9)
                            .collect::<Vec<_>>();
                        if paths.is_empty() {
                            continue;
                        }
                        if paths.len() > 8 || json!(paths).to_string().len() > 16000 {
                            json!({"kind":"reset"})
                        } else {
                            json!({"kind":"files","change":change,"paths":paths})
                        }
                    }
                    _ => json!({"kind":"reset"}),
                };
                if send.send(value).await.is_err() {
                    break;
                }
            }
        });
        Ok(Self {
            task,
            receiver,
            grant: "desktop.events.files",
        })
    }
    pub(super) async fn git(root: &str) -> Result<Self, String> {
        let root = Path::new(root)
            .canonicalize()
            .map_err(|_| "项目目录不可用。")?;
        if git::top(&root).await? != root {
            return Err("需要 Git 仓库根目录。".into());
        }
        let (send, receiver) = mpsc::channel(4);
        let task = tokio::spawn(async move {
            let mut previous = Value::Null;
            loop {
                let checked=tokio::time::timeout(Duration::from_secs(4),async {
                    let head=git::head(&root).await.ok();
                    let branch=git::text(&root,&["symbolic-ref","--short","HEAD"]).await.ok().filter(|b|b.len()<=256);
                    let args=["status","--porcelain=v1","-z","--untracked-files=normal"];
                    let data=git::run(&root,&args,None,None).await?;
                    Ok::<_,String>(json!({"kind":"git","head":head,"branch":branch,"dirty":!data.is_empty(),"revision":work_plugin_api::Archive::digest(&data)}))
                }).await;
                let Ok(Ok(current)) = checked else {
                    break;
                };
                if previous != current {
                    previous = current.clone();
                    if send.send(current).await.is_err() {
                        break;
                    }
                }
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        });
        Ok(Self {
            task,
            receiver,
            grant: "desktop.events.git",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn actual_watchers_filter_private_paths_and_release_on_drop() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let dir = root.join("src");
        std::fs::create_dir(&dir).unwrap();
        git::text(&root, &["init", "-q"]).await.unwrap();
        let base = root.to_str().unwrap();
        let mut git_feed = Feed::git(base).await.unwrap();
        assert_eq!(git_feed.receiver.recv().await.unwrap()["dirty"], false);
        assert!(Feed::files(base, "../outside").is_err());
        let mut files = Feed::files(base, "src").unwrap();
        assert!(relative(&root, &dir.join(".env")).is_none());
        std::fs::write(dir.join(".env"), "private").unwrap();
        std::fs::write(dir.join("visible.txt"), "public").unwrap();
        tokio::time::timeout(Duration::from_secs(8), async {
            loop {
                let event = files.receiver.recv().await.unwrap();
                assert!(!event.to_string().contains(".env"));
                if event.to_string().contains("visible.txt") {
                    break;
                }
            }
            assert_eq!(git_feed.receiver.recv().await.unwrap()["dirty"], true);
        })
        .await
        .unwrap();
        let task = files.task.abort_handle();
        drop(files);
        tokio::task::yield_now().await;
        assert!(task.is_finished());
    }
}
