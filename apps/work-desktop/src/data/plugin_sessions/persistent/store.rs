//! A transaction replaces a single bounded JSON file. The execution lock is separate so
//! cancellation and reads do not wait for a background task to finish.
use super::jobs::{Job, Status};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
};

const BUDGET: u64 = 4 * 1024 * 1024;
type Map = BTreeMap<String, Value>;
#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct State {
    revision: u64,
    #[serde(default)]
    pub config_revision: u64,
    #[serde(default)]
    pub config: Map,
    values: Map,
    checkpoints: Map,
    pub jobs: Vec<Job>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub receipt_sources: Vec<String>,
}

impl State {
    pub fn get(&self, key: &str, checkpoint: bool) -> Value {
        let map = if checkpoint {
            &self.checkpoints
        } else {
            &self.values
        };
        json!({"revision":self.revision,"found":map.contains_key(key),"value":map.get(key)})
    }
    pub fn change(
        &mut self,
        revision: u64,
        values: Map,
        remove: Vec<String>,
        checkpoint: bool,
    ) -> Result<Value, String> {
        if self.revision != revision {
            return Err("版本冲突，请重新读取插件状态。".into());
        }
        let map = if checkpoint {
            &mut self.checkpoints
        } else {
            &mut self.values
        };
        for key in remove {
            map.remove(&key);
        }
        map.extend(values);
        if map.len() > 256 {
            return Err("最多保存 256 个键。".into());
        }
        self.revision = self.revision.checked_add(1).ok_or("插件状态版本已耗尽。")?;
        Ok(json!({"revision":self.revision}))
    }
    pub fn job(&mut self, id: &str) -> Result<&mut Job, String> {
        self.jobs
            .iter_mut()
            .find(|j| j.id == id)
            .ok_or_else(|| "未找到该插件任务。".into())
    }
}
#[derive(Clone)]
pub(super) struct Store(pub(super) PathBuf);
fn lock(path: &Path) -> Result<crate::file_lock::FileLock, String> {
    if path.symlink_metadata().is_ok_and(|meta| !meta.is_file()) {
        return Err("无效插件锁路径。".into());
    }
    let file = File::options()
        .read(true)
        .write(true)
        .truncate(false)
        .create(true)
        .open(path)
        .map_err(|_| "无法打开插件状态锁。")?;
    crate::file_lock::FileLock::acquire(file).map_err(|_| "插件状态忙，请稍后重试。".into())
}
impl Store {
    pub fn open(config: &Path, digest: &str, project: &str, root: &str) -> Result<Self, String> {
        let key =
            work_plugin_api::Archive::digest(json!([digest, project, root]).to_string().as_bytes());
        let dir = config.join("plugin-project-state-v1").join(key);
        fs::create_dir_all(&dir).map_err(|_| "插件状态目录不可用。")?;
        if !dir.symlink_metadata().is_ok_and(|m| m.is_dir()) {
            return Err("无效插件状态目录。".into());
        }
        Ok(Self(dir))
    }
    pub fn reserve(&self) -> Result<crate::file_lock::FileLock, String> {
        lock(&self.0.join("execution.lock"))
    }
    fn read(&self) -> Result<State, String> {
        let file = self.0.join("state.json");
        if !file.try_exists().map_err(|_| "插件状态不可用。")? {
            return Ok(State::default());
        }
        if !file
            .symlink_metadata()
            .is_ok_and(|m| m.is_file() && m.len() <= BUDGET)
        {
            return Err("插件状态文件无效。".into());
        }
        let input = File::open(file)
            .map_err(|_| "无法读取插件状态。")?
            .take(BUDGET + 1);
        serde_json::from_reader(input).map_err(|_| "插件状态损坏，未覆盖。".into())
    }
    pub fn transact<T>(
        &self,
        write: bool,
        action: impl FnOnce(&mut State) -> Result<T, String>,
    ) -> Result<T, String> {
        let _guard = lock(&self.0.join("state.lock"))?;
        let mut state = self.read()?;
        let mut changed = false;
        if state.jobs.iter().any(|job| job.status == Status::Running)
            && let Ok(_orphan) = self.reserve()
        {
            for job in &mut state.jobs {
                if job.status == Status::Running {
                    job.status = Status::Interrupted;
                    changed = true;
                }
            }
        }
        let result = action(&mut state)?;
        if write || changed {
            let bytes = serde_json::to_vec(&state).map_err(|_| "状态序列化失败。")?;
            if bytes.len() as u64 > BUDGET {
                return Err("插件持久状态已达 4 MiB。".into());
            }
            let mut tmp =
                tempfile::NamedTempFile::new_in(&self.0).map_err(|_| "插件临时存储不可用。")?;
            tmp.write_all(&bytes)
                .and_then(|()| tmp.as_file().sync_all())
                .map_err(|_| "持久化插件状态失败。")?;
            tmp.persist(self.0.join("state.json"))
                .map_err(|_| "提交插件状态失败。")?;
        }
        Ok(result)
    }
}

pub(crate) fn import_previous(
    record: &work_host::plugins::Record,
    revision: u64,
    project: &str,
    root: &str,
) -> Result<String, String> {
    let _admission = work_host::plugins::Store::admit_data_copy(record, revision)?;
    let config = work_client::native_config_directory().ok_or("配置目录不可用。")?;
    let destination = Store::open(&config, &record.sha256, project, root)?;
    for (version, digest) in &record.data_predecessors {
        if !work_plugin_api::is_digest(digest) || digest == &record.sha256 {
            continue;
        }
        let source = Store::open(&config, digest, project, root)?;
        if !source
            .0
            .join("state.json")
            .try_exists()
            .map_err(|_| "无法核对旧版状态。")?
        {
            continue;
        }
        let dropped = source.copy_into(&destination, &record.manifest.configuration)?;
        return Ok(format!(
            "已复制版本 {version} 的项目数据，跳过 {dropped} 个不兼容的配置项。"
        ));
    }
    Err("本项目没有可导入的旧版数据。".into())
}
impl Store {
    pub(super) fn copy_into(
        &self,
        destination: &Self,
        schema: &BTreeMap<String, work_plugin_api::Setting>,
    ) -> Result<usize, String> {
        let _source = lock(&self.0.join("state.lock"))?;
        let _execution = self.reserve().map_err(|_| "旧版任务仍在执行。")?;
        let mut state = self.read()?;
        let before = state.config.len();
        state.config.retain(|name, value| {
            schema
                .get(name)
                .is_some_and(|setting| setting.accepts(value))
        });
        let dropped = before - state.config.len();
        for job in &mut state.jobs {
            if job.status == Status::Running {
                job.status = Status::Interrupted;
            }
        }
        let namespace = self
            .0
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or("旧版数据目录无效。")?;
        state.receipt_sources.push(namespace.to_owned());
        state.receipt_sources.sort();
        state.receipt_sources.dedup();
        destination.transact(true, |current| {
            if destination
                .0
                .join("state.json")
                .try_exists()
                .map_err(|_| "无法核对目标数据。")?
            {
                return Err("当前版本已有项目数据，未覆盖。".into());
            }
            *current = state;
            Ok(dropped)
        })
    }
}
