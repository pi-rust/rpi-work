mod config;
mod jobs;
mod retention;
pub(crate) use store::import_previous;
mod store;
#[cfg(test)]
mod tests;
use super::tools::is_id;
use crate::data::project_task::Suite;
use jobs::{Job, Status, Task};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use store::Store;
use work_host::plugins::{InspectorAdmission, background::Client};

#[derive(Deserialize)]
#[serde(
    tag = "capability",
    content = "arguments",
    deny_unknown_fields,
    rename_all_fields = "camelCase"
)]
pub(crate) enum Op {
    #[serde(rename = "desktop.config.schema")]
    Schema {},
    #[serde(rename = "desktop.config.get")]
    ReadConfig {},
    #[serde(rename = "desktop.config.set")]
    ChangeConfig {
        revision: u64,
        values: BTreeMap<String, Value>,
    },
    #[serde(rename = "desktop.config.reset")]
    ResetConfig { revision: u64 },
    #[serde(rename = "desktop.state.get")]
    Get { key: String },
    #[serde(rename = "desktop.state.set")]
    Set {
        revision: u64,
        key: String,
        value: Value,
    },
    #[serde(rename = "desktop.state.transaction")]
    Transaction {
        revision: u64,
        values: BTreeMap<String, Value>,
        #[serde(default)]
        remove: Vec<String>,
    },
    #[serde(rename = "desktop.checkpoints.save")]
    Save {
        revision: u64,
        key: String,
        value: Value,
    },
    #[serde(rename = "desktop.checkpoints.restore")]
    Restore { key: String },
    #[serde(rename = "desktop.jobs.create")]
    Create { request_id: String, task: Task },
    #[serde(rename = "desktop.jobs.list")]
    List {},
    #[serde(rename = "desktop.jobs.get")]
    Job { id: String },
    #[serde(rename = "desktop.jobs.pause")]
    Pause { id: String },
    #[serde(rename = "desktop.jobs.progress")]
    Progress { id: String },
    #[serde(rename = "desktop.jobs.archive")]
    Archive { id: String },
    #[serde(rename = "desktop.jobs.delete")]
    Delete { id: String },
    #[serde(rename = "desktop.jobs.prune")]
    Prune { keep: usize },
    #[serde(rename = "desktop.jobs.cancel")]
    Cancel { id: String },
    #[serde(rename = "desktop.jobs.retry")]
    Retry {
        id: String,
        attempt: u32,
        task: Task,
    },
    #[serde(rename = "desktop.jobs.resume")]
    Resume {
        id: String,
        attempt: u32,
        task: Task,
    },
}

#[derive(Clone)]
pub(crate) struct Access {
    pub revision: u64,
    pub plugin: String,
    pub digest: String,
    pub root: String,
    pub project: String,
    pub worker: Option<Client>,
    pub project_worker: Option<std::sync::Arc<work_host::plugins::Record>>,
    pub changed: tokio::sync::watch::Receiver<()>,
    pub limits: Option<work_plugin_api::Limits>,
    pub capability: String,
}
impl Access {
    pub(super) fn grant(&self) -> Result<InspectorAdmission, String> {
        if let Some(record) = &self.project_worker {
            if !matches!(self.changed.has_changed(), Ok(false)) {
                return Err("项目绑定已失效。".into());
            }
            return work_host::plugins::Store::admit_project_call(record, &self.capability);
        }
        work_host::plugins::Store::admit_inspector_call(
            self.revision,
            &self.plugin,
            &self.digest,
            &self.capability,
        )
    }
}
fn key(s: &str) -> bool {
    !s.is_empty() && s.len() <= 96 && !s.contains(char::is_control)
}
impl Op {
    pub fn parse(capability: &str, args: Value) -> Result<Self, String> {
        if !args.is_object() || args.to_string().len() > 16 * 1024 {
            return Err("持久任务参数超过限制。".into());
        }
        let op: Self = serde_json::from_value(json!({"capability":capability,"arguments":args}))
            .map_err(|_| "插件状态或任务参数无效。")?;
        let valid = match &op {
            Self::Get { key: k }
            | Self::Set { key: k, .. }
            | Self::Save { key: k, .. }
            | Self::Restore { key: k } => key(k),
            Self::Transaction { values, remove, .. } => {
                values.len() + remove.len() <= 32
                    && values.keys().all(|k| key(k))
                    && remove.iter().all(|k| key(k) && !values.contains_key(k))
            }
            Self::Create { request_id, .. } => is_id(request_id),
            Self::Prune { keep } => *keep <= 128,
            Self::Pause { id }
            | Self::Progress { id }
            | Self::Archive { id }
            | Self::Delete { id }
            | Self::Job { id }
            | Self::Cancel { id }
            | Self::Retry { id, .. }
            | Self::Resume { id, .. } => is_id(id),
            Self::Schema {}
            | Self::ReadConfig {}
            | Self::ChangeConfig { .. }
            | Self::ResetConfig { .. }
            | Self::List {} => true,
        };
        if matches!(&op,Self::Create{task:Task::Worker{input},..}|Self::Retry{task:Task::Worker{input},..}|Self::Resume{task:Task::Worker{input},..} if input.to_string().len()>8192)
        {
            return Err("后台任务输入最多 8192 字节。".into());
        }
        if !valid {
            return Err("无效键名、任务标识或事务。".into());
        }
        Ok(op)
    }
    pub fn review(&self) -> Option<String> {
        match self {
            Self::ChangeConfig { values, .. } => {
                Some(format!("修改当前项目内的插件配置。\n\n{}", json!(values)))
            }
            Self::ResetConfig { .. } => Some("恢复本插件项目配置的默认值，不删除凭据。".into()),
            Self::Create { task, .. } => Some(format!(
                "启动持久任务。关闭面板后仍会继续。{}",
                task.review()
            )),
            Self::Retry { id, task, .. } => Some(format!(
                "从头重试任务 {id}。旧检查点将被清除，已发生的副作用可能重复。{}",
                task.review()
            )),
            Self::Resume { id, task, .. } => Some(format!(
                "继续任务 {id}。从上次检查点继续，未保存的步骤可能重复。命令任务会重新执行。{}",
                task.review()
            )),
            Self::Pause { id } => {
                Some(format!("在下一个安全点暂停任务 {id}，已完成的步骤会保留。"))
            }
            Self::Archive { id } => Some(format!("归档任务 {id}，不再允许恢复。")),
            Self::Delete { id } => Some(format!(
                "删除任务 {id} 的输入、结果和检查点，仅保留防重复执行的回执。"
            )),
            Self::Prune { keep } => Some(format!(
                "清理已完成及已归档的任务详情，保留最近 {keep} 条和防重回执。"
            )),
            Self::Cancel { id } => Some(format!("取消此插件的任务 {id}，已经产生的副作用会保留。")),
            _ => None,
        }
    }
    fn state(self, store: &Store) -> Result<Value, String> {
        let checkpoint = matches!(self, Self::Restore { .. } | Self::Save { .. });
        let write = matches!(
            self,
            Self::Set { .. }
                | Self::Save { .. }
                | Self::Transaction { .. }
                | Self::Pause { .. }
                | Self::Archive { .. }
                | Self::Delete { .. }
                | Self::Prune { .. }
                | Self::Cancel { .. }
        );
        store.transact(write, |state| match self {
            Self::Get { key } | Self::Restore { key } => Ok(state.get(&key, checkpoint)),
            Self::Set {
                revision,
                key,
                value,
            }
            | Self::Save {
                revision,
                key,
                value,
            } => state.change(revision, BTreeMap::from([(key, value)]), vec![], checkpoint),
            Self::Transaction {
                revision,
                values,
                remove,
            } => state.change(revision, values, remove, false),
            Self::Job { id } => Ok(state.job(&id)?.view(true)),
            Self::Progress { id } => Ok(state.job(&id)?.view(false)),
            Self::Pause { id } => {
                let job = state.job(&id)?;
                if !matches!(job.task, Task::Worker { .. })
                    || job.status != Status::Running
                    || job.cancelled
                {
                    return Err("只能暂停运行中的脚本任务。".into());
                }
                job.paused = true;
                Ok(json!({"requested":true}))
            }
            Self::Archive { id } => {
                let job = state.job(&id)?;
                if job.status == Status::Running {
                    return Err("运行中任务不能归档。".into());
                }
                job.archived = true;
                Ok(job.view(false))
            }
            Self::Delete { id } => {
                store.retire(state, &id)?;
                Ok(json!({"deleted":true}))
            }
            Self::Prune { keep } => Ok(json!({"removed":store.compact(state,keep,true)?})),
            Self::List {} => {
                Ok(json!({"jobs":state.jobs.iter().map(|job|job.view(false)).collect::<Vec<_>>() }))
            }
            Self::Cancel { id } => {
                let job = state.job(&id)?;
                job.paused = false;
                job.cancelled = job.status == Status::Running;
                Ok(json!({"requested":job.cancelled}))
            }
            _ => Err("无效状态操作。".into()),
        })
    }
    pub(super) fn run(self, access: Access) -> Result<Value, String> {
        let _admission = access.grant()?;
        let config = work_client::native_config_directory().ok_or("配置目录不可用。")?;
        let store = Store::open(&config, &access.digest, &access.project, &access.root)?;
        match self {
            Self::Schema {}
            | Self::ReadConfig {}
            | Self::ChangeConfig { .. }
            | Self::ResetConfig { .. } => {
                let registry = work_host::plugins::Store::load()?;
                let record = registry
                    .records()
                    .iter()
                    .find(|r| {
                        r.enabled && r.manifest.id == access.plugin && r.sha256 == access.digest
                    })
                    .ok_or("配置归属已改变。")?;
                config::run(&store, &record.manifest.configuration, self)
            }
            Self::Create { request_id, task } => Job::start(store, access, task, &request_id, None),
            Self::Retry { id, attempt, task } => {
                Job::start(store, access, task, &id, Some((attempt, true)))
            }
            Self::Resume { id, attempt, task } => {
                Job::start(store, access, task, &id, Some((attempt, false)))
            }
            other => other.state(&store),
        }
    }
}

#[cfg(all(test, feature = "ui-tests"))]
pub(crate) fn seed_previous(
    record: &work_host::plugins::Record,
    project: &str,
    root: &str,
) -> std::path::PathBuf {
    let config = work_client::native_config_directory().unwrap();
    let (version, digest) = record.data_predecessors.first().unwrap();
    assert_eq!(version, "1.0.0");
    let old = Store::open(&config, digest, project, root).unwrap();
    Op::Set {
        key: "counter".into(),
        revision: 0,
        value: json!(1),
    }
    .state(&old)
    .unwrap();
    Store::open(&config, &record.sha256, project, root)
        .unwrap()
        .0
        .join("state.json")
}
