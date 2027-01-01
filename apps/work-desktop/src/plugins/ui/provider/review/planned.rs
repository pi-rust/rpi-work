//! Native pre-registration of one absent project path. The browser cannot pick
//! the source or backup or request a mutation through the review bridge.
use super::prompt::CapturePrompt;
use super::{Context, Path, Shell, Target, Window, bridge, follow, snapshot};
use work_core::api::ProjectFileMutation;
use work_plugin_api::Archive;

fn allowed(path: &str) -> bool {
    bridge::safe_path(path)
        && !path.split('/').any(|s| s.starts_with('.') || s.trim() != s)
        && !path
            .chars()
            .any(|c| matches!(c,'\u{2028}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
}

fn selected(root: &str, file: &Path) -> Option<String> {
    let path = file.strip_prefix(root).ok()?.to_str()?;
    (allowed(path) && Path::new(root).join(path).as_os_str() == file.as_os_str())
        .then(|| path.to_owned())
}

// Only a missing leaf in an existing, canonical parent is eligible. In
// particular a broken symlink, missing parent or permission error is not absence.
pub(super) fn absent(root: &str, path: &str) -> bool {
    if !allowed(path) || !Path::new(root).is_absolute() {
        return false;
    }
    let file = Path::new(root).join(path);
    file.parent().is_some_and(|p| {
        p.canonicalize()
            .is_ok_and(|resolved| resolved == p && resolved.is_dir())
    }) && file
        .symlink_metadata()
        .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
}

impl Target {
    pub(super) fn missing_leaf(&self) -> bool {
        self.planned && absent(&self.root, &self.path)
    }
    pub(super) fn backup(&self) -> Option<Self> {
        if !self.planned {
            return None;
        }
        let path = format!("{}.review-backup", self.path);
        allowed(&path).then(|| Self {
            path,
            ..self.clone()
        })
    }
    pub(super) fn backup_available(&self, shell: &Shell) -> bool {
        self.backup().is_some_and(|dest| {
            !shell
                .retained_edits()
                .any(|(e, _)| e.id.project == dest.project && e.id.path == dest.path)
                && shell
                    .plugin_ui
                    .provider
                    .running
                    .as_ref()
                    .is_some_and(|a| !a.captures.iter().any(|c| c.target.path == dest.path))
        })
    }
    pub(super) fn move_request(&self, expected: &str) -> Option<ProjectFileMutation> {
        Some(ProjectFileMutation::RenameFile {
            source: self.path.clone(),
            destination: self.backup()?.path,
            expected_sha256: Archive::digest(expected.as_bytes()),
        })
    }
    pub(super) async fn verify_move(&self, expected: &str) -> bool {
        let Some(dest) = self.backup() else {
            return false;
        };
        self.missing_leaf()
            && follow::ordinary_file(Path::new(&self.root), &dest.path)
            && dest.read().await.as_deref() == Some(expected)
            && self.missing_leaf()
    }
}

fn pick_path(
    root: &str,
    cx: &mut Context<Shell>,
) -> impl Future<Output = Option<std::path::PathBuf>> + use<> {
    let selection = cx.prompt_for_new_path(Path::new(root), None);
    async move { selection.await.ok()?.ok()? }
}

impl Shell {
    pub(super) fn choose_planned(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(app) = self.plugin_ui.provider.running.as_ref() else {
            return;
        };
        let Some(frame) = self.runtime.frame.as_ref().filter(|f| snapshot::idle(f)) else {
            return;
        };
        if !self.workspace_review_available() || app.review.is_some() || app.resume.is_none() {
            return;
        }
        let root = app.root.clone();
        let started = app.started;
        let tickets: Vec<_> = app.captures.iter().map(|c| c.ticket).collect();
        let generation = frame.projection.generation;
        let cursor = frame.projection.cursor;
        let Some(prompt) = CapturePrompt::start(self) else {
            return;
        };
        let selection = pick_path(&root, cx);
        cx.spawn_in(window, async move |shell, cx| {
            let Some(file) = selection.await else {
                return;
            };
            let _ = cx.update(|w, cx| {
                shell.update(cx, |s, cx| {
                    if !prompt.current(s)
                        || !s.plugin_ui.provider.running.as_ref().is_some_and(|a| {
                            a.started == started
                                && a.root == root
                                && a.captures
                                    .iter()
                                    .map(|c| c.ticket)
                                    .eq(tickets.iter().copied())
                        })
                        || !s.runtime.frame.as_ref().is_some_and(|f| {
                            snapshot::idle(f)
                                && f.projection.generation == generation
                                && f.projection.cursor == cursor
                        })
                    {
                        return;
                    }
                    let Some(path) = selected(&root, &file) else {
                        s.review_warning(cx);
                        return;
                    };
                    s.arm_capture(&path, true, w, cx);
                })
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn move_requires_matching_bytes_and_absent_destination_then_reads_back() {
        use super::super::{Binding, UiScope};
        use crate::data::Node;
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap().join("demo");
        std::fs::create_dir(&root).unwrap();
        let node = Node::share_test_node(temp.path());
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let project = node
                .resource_client()
                .create_project("demo", root.to_str(), false)
                .await
                .unwrap();
            let mut target = Target {
                planned: false,
                session: Binding {
                    node: "local".into(),
                    project: Some(project.id.clone()),
                    session: Some("demo".into()),
                    scope: UiScope::Session,
                },
                nav: 1,
                generation: 0,
                revision: 1,
                started: std::time::Instant::now(),
                node: node.clone(),
                root: root.to_string_lossy().into_owned(),
                project: project.id,
                path: "first.txt".into(),
                plugin: "fixture".into(),
                digest: "0".repeat(64),
            };
            let expected = "created by fixture\n";
            assert!(target.move_request(expected).is_none());
            target.planned = true;
            assert!(target.missing_leaf());
            let source = root.join(&target.path);
            let backup = root.join("first.txt.review-backup");
            let attempt = || {
                node.mutate_project_file(
                    target.project.clone(),
                    target.move_request(expected).unwrap(),
                )
            };
            std::fs::write(&source, "somebody else").unwrap();
            assert!(!target.missing_leaf());
            assert!(attempt().await.unwrap().is_err());
            assert_eq!(std::fs::read_to_string(&source).unwrap(), "somebody else");
            std::fs::write(&source, expected).unwrap();
            std::fs::write(&backup, "keep").unwrap();
            assert!(attempt().await.unwrap().is_err());
            assert_eq!(std::fs::read_to_string(&backup).unwrap(), "keep");
            assert_eq!(std::fs::read_to_string(&source).unwrap(), expected);
            std::fs::remove_file(&backup).unwrap();
            attempt().await.unwrap().unwrap();
            assert!(target.verify_move(expected).await);
            assert!(!source.exists());
            assert_eq!(std::fs::read_to_string(&backup).unwrap(), expected);
            assert!(!target.verify_move("different").await);
            std::fs::write(&source, "new").unwrap();
            assert!(!target.verify_move(expected).await);
        });
    }
    #[test]
    fn only_absent_leaves_in_a_real_project_directory_are_eligible() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().canonicalize().unwrap();
        let root = dir.to_str().unwrap();
        std::fs::create_dir(dir.join("src")).unwrap();
        assert_eq!(
            selected(root, &dir.join("src/新文件.txt")).as_deref(),
            Some("src/新文件.txt")
        );
        assert!(absent(root, "src/new.txt"));
        for path in [
            "../outside",
            "src/../new",
            ".ssh/x",
            "src/.env",
            "target/new",
            "bad\u{202e}name",
            "src/ leading",
            "src/file\nname",
            "/outside",
        ] {
            assert!(!absent(root, path));
            assert!(selected(root, &dir.join(path)).is_none());
        }
        std::fs::write(dir.join("empty"), "").unwrap();
        std::os::unix::fs::symlink(dir.join("gone"), dir.join("broken")).unwrap();
        std::os::unix::fs::symlink(dir.join("src"), dir.join("alias")).unwrap();
        for path in [
            "src",
            "empty",
            "empty/sub",
            "missing/sub",
            "broken",
            "alias/sub",
        ] {
            assert!(!absent(root, path));
        }
    }
}

#[cfg(all(test, feature = "ui-tests"))]
#[gpui::test]
fn workspace_picker_and_confirmation_reject_late_answers(cx: &mut gpui::TestAppContext) {
    use crate::shell::workbench::Workbench;
    let cx = super::super::super::plugin_tabs_fixture(cx, false, false);
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let file = root.join("new.rs");
    let view = cx.update(|window, cx| {
        Workbench::from_window(window, cx)
            .unwrap()
            .read(cx)
            .active()
    });
    cx.update(|_, cx| {
        view.update(cx, |shell, _| {
            shell.project = Some(0);
            let id = &shell.snapshot.projects[0].id;
            shell.session = shell
                .snapshot
                .sessions
                .iter()
                .position(|s| !s.deleted && &s.project_id == id);
            assert!(shell.session.is_some());
        })
    });
    for (cancel, hide) in [(true, false), (false, true), (false, false)] {
        let (send, receive) = std::sync::mpsc::channel();
        cx.update(|_, cx| {
            view.update(cx, |shell, cx| {
                let request = CapturePrompt::start(shell).unwrap();
                let path = pick_path(root.to_str().unwrap(), cx);
                cx.spawn(async move |this, cx| {
                    let picked = path.await;
                    let current = this.update(cx, |s, _| request.current(s)).unwrap();
                    send.send((picked, current)).unwrap();
                })
                .detach();
            })
        });
        cx.run_until_parked();
        assert!(cx.did_prompt_for_new_path());
        assert!(receive.try_recv().is_err());
        if hide {
            cx.update(|_, cx| view.update(cx, |s, _| s.plugin_ui.provider.hide()));
        }
        cx.simulate_new_path_selection(|parent| {
            assert_eq!(parent, root);
            (!cancel).then(|| file.clone())
        });
        cx.run_until_parked();
        let (picked, current) = receive.try_recv().unwrap();
        assert_eq!(picked.is_none(), cancel);
        assert_eq!(current, !hide);
        if let Some(path) = picked.filter(|_| current) {
            assert_eq!(path, file);
        }
    }
    for planned in [false, true] {
        for change in [
            "cancel",
            "hide",
            "reset",
            "revision",
            "navigation",
            "supersede",
            "accept",
        ] {
            let (send, receive) = std::sync::mpsc::channel();
            let label = cx.update(|window, cx| {
                view.update(cx, |s, cx| {
                    let scope = CapturePrompt::start(s).unwrap();
                    let pending = CapturePrompt::confirm(s, "new.rs", planned, window, cx);
                    cx.spawn(async move |this, cx| {
                        let approved = pending.await;
                        send.send(approved && this.update(cx, |s, _| scope.current(s)).unwrap())
                            .unwrap();
                    })
                    .detach();
                    if change == "cancel" {
                        s.tr("取消", "Cancel")
                    } else {
                        s.tr("记录快照", "Record snapshots")
                    }
                })
            });
            cx.run_until_parked();
            assert!(cx.has_pending_prompt());
            assert!(receive.try_recv().is_err());
            cx.update(|_, cx| {
                view.update(cx, |s, _| match change {
                    "hide" => s.plugin_ui.provider.hide(),
                    "reset" => s.plugin_ui.provider.reset(),
                    "revision" => s.desktop_plugins.archives.0.revision += 1,
                    "navigation" => s.navigation_revision += 1,
                    "supersede" => {
                        CapturePrompt::start(s).unwrap();
                    }
                    _ => (),
                })
            });
            cx.simulate_prompt_answer(label);
            cx.run_until_parked();
            assert_eq!(receive.try_recv().unwrap(), change == "accept", "{change}");
            assert!(!file.exists());
        }
    }
}
