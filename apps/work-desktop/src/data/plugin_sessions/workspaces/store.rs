use super::{Binding, git};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

pub(super) struct Owner {
    pub root: PathBuf,
    pub directory: PathBuf,
    _lock: crate::file_lock::FileLock,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Record {
    pub base: String,
    pub project: Option<String>,
}

// Match the project identity returned by rpi-extcore while keeping native
// canonical paths for filesystem checks and worktree ownership.
pub(super) fn project_path(path: &Path) -> Result<&str, String> {
    let value = path.to_str().ok_or("工作树路径无法编码。")?;
    #[cfg(windows)]
    let value = value.trim_start_matches(r"\\?\");
    Ok(value)
}

impl Owner {
    pub async fn open(
        config: &Path,
        root: &str,
        project: &str,
        digest: &str,
    ) -> Result<Self, String> {
        let root = Path::new(root)
            .canonicalize()
            .map_err(|_| "项目根目录不可用。")?;
        if git::top(&root).await? != root {
            return Err("需绑定 Git 仓库根目录。".into());
        }
        let key = work_plugin_api::Archive::digest(
            &serde_json::to_vec(&(digest, project, &root)).map_err(|_| "无效项目路径。")?,
        );
        let directory = config.join("plugin-workspaces-v1").join(key);
        fs::create_dir_all(&directory).map_err(|_| "无法访问工作树记录目录。")?;
        if !directory.symlink_metadata().is_ok_and(|m| m.is_dir()) {
            return Err("无效工作树记录目录。".into());
        }
        let lock = fs::File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .read(true)
            .open(directory.join("registry.lock"))
            .map_err(|_| "无法打开工作树锁。")?;
        let lock = crate::file_lock::FileLock::acquire(lock).map_err(|_| "工作树正在使用中。")?;
        Ok(Self {
            root,
            directory,
            _lock: lock,
        })
    }
    pub fn path(&self, id: &str) -> Result<PathBuf, String> {
        if !super::super::tools::is_id(id) {
            return Err("无效工作树标识。".into());
        }
        Ok(self
            .root
            .parent()
            .ok_or("缺少项目父目录。")?
            .join(format!("workrpi-{id}")))
    }
    pub fn ids(&self) -> Result<Vec<String>, String> {
        let mut ids = Vec::new();
        for entry in fs::read_dir(&self.directory).map_err(|_| "无法读取工作树目录。")? {
            let path = entry.map_err(|_| "无法读取记录。")?.path();
            if path.extension().is_some_and(|e| e == "json")
                && let Some(id) = path.file_stem().and_then(|s| s.to_str())
                && super::super::tools::is_id(id)
            {
                ids.push(id.into());
            }
        }
        ids.sort();
        Ok(ids)
    }
    pub fn save(&self, id: &str, record: &Record) -> Result<(), String> {
        self.path(id)?;
        let mut tmp =
            tempfile::NamedTempFile::new_in(&self.directory).map_err(|_| "无法写工作树记录。")?;
        serde_json::to_writer(&mut tmp, record).map_err(|_| "无法保存工作树元数据。")?;
        tmp.flush()
            .and_then(|()| tmp.as_file().sync_all())
            .map_err(|_| "写工作树记录失败。")?;
        tmp.persist(self.directory.join(format!("{id}.json")))
            .map_err(|_| "无法提交工作树记录。")?;
        Ok(())
    }
    pub fn forget(&self, id: &str) -> Result<(), String> {
        self.path(id)?;
        fs::remove_file(self.directory.join(format!("{id}.json")))
            .map_err(|_| "移除工作树记录失败。".into())
    }
    pub fn record(&self, id: &str) -> Result<Record, String> {
        self.path(id)?;
        let path = self.directory.join(format!("{id}.json"));
        if !path
            .symlink_metadata()
            .is_ok_and(|m| m.is_file() && m.len() <= 4096)
        {
            return Err("工作树不属于当前项目和插件版本。".into());
        }
        serde_json::from_slice(&fs::read(path).map_err(|_| "无法读取记录。")?)
            .map_err(|_| "无效工作树记录。".into())
    }
    pub async fn verify(&self, id: &str) -> Result<(Record, PathBuf), String> {
        let record = self.record(id)?;
        let path = self.path(id)?;
        if !path.symlink_metadata().is_ok_and(|m| m.is_dir())
            || git::top(&path).await? != path
            || !super::oid(&record.base)
            || git::text(&path, &["symbolic-ref", "HEAD"]).await?
                != format!("refs/heads/workrpi/{id}")
            || git::text(
                &self.root,
                &["rev-parse", "--path-format=absolute", "--git-common-dir"],
            )
            .await?
                != git::text(
                    &path,
                    &["rev-parse", "--path-format=absolute", "--git-common-dir"],
                )
                .await?
        {
            return Err("工作树目录、分支或所属仓库已改变。".into());
        }
        git::text(
            &path,
            &["merge-base", "--is-ancestor", &record.base, "HEAD"],
        )
        .await?;
        Ok((record, path))
    }
    pub async fn bound(&self, workspace: &Binding) -> Result<String, String> {
        let (record, path) = self.verify(&workspace.id).await?;
        if record.project.as_deref() != Some(&workspace.project) {
            return Err("工作树项目已改变。".into());
        }
        Ok(project_path(&path)?.to_owned())
    }
}
