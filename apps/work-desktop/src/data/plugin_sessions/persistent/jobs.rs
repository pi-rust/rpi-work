use super::{Access, Store, Suite};
use crate::data::project_task;
use crate::file_lock::FileLock;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{path::Path, time::Duration};
use work_host::plugins::background::Command;

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum Task {
    Suite { suite: Suite },
    Worker { input: Value },
}
impl Task {
    pub(super) fn review(&self) -> String {
        match self {
            Self::Suite { suite } => format!(
                "将在项目目录以当前用户身份运行 {}，可能访问文件、网络或启动子进程。日志将保存在本机。",
                suite.label()
            ),
            Self::Worker { input } => {
                format!("由本插件后台脚本处理。输入、检查点和结果会保存在本机。\n\n{input}")
            }
        }
    }
}
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(super) enum Status {
    Running,
    Interrupted,
    Cancelled,
    Completed,
    Failed,
    Timeout,
}
#[derive(Serialize, Deserialize, Clone)]
pub(super) struct Job {
    pub id: String,
    request_id: String,
    task: Task,
    attempt: u32,
    pub status: Status,
    pub cancelled: bool,
    checkpoint: Value,
    result: Value,
}
impl Job {
    pub fn view(&self, detail: bool) -> Value {
        let mut view = json!({"id":self.id,"requestId":self.request_id,"status":self.status,"attempt":self.attempt});
        if detail {
            view["checkpoint"] = self.checkpoint.clone();
            view["result"] = self.result.clone();
            view["task"] = json!(self.task);
        }
        view
    }
    pub(super) fn reserve(
        store: &Store,
        task: Task,
        key: &str,
        resume: Option<u32>,
    ) -> Result<(Job, Option<FileLock>), String> {
        store.transact(true, |state| {
            if let Some(attempt) = resume {
                let job = state.job(key)?;
                if job.task != task
                    || attempt != job.attempt
                    || !matches!(
                        job.status,
                        Status::Interrupted | Status::Timeout | Status::Failed | Status::Cancelled
                    )
                {
                    return Err("任务参数、状态或尝试次数已改变。".into());
                }
                let lock = store.reserve()?;
                job.attempt = job.attempt.checked_add(1).ok_or("尝试次数已耗尽。")?;
                job.status = Status::Running;
                job.result = Value::Null;
                job.cancelled = false;
                return Ok((job.clone(), Some(lock)));
            }
            if let Some(job) = state.jobs.iter().find(|job| job.request_id == key) {
                if job.task != task {
                    return Err("请求标识已用于其他任务。".into());
                }
                return Ok((job.clone(), None));
            }
            if state.jobs.len() >= 128 {
                return Err("任务记录已达上限。".into());
            }
            let lock = store.reserve()?;
            let job = Self {
                id: uuid::Uuid::new_v4().to_string(),
                request_id: key.into(),
                task,
                attempt: 1,
                status: Status::Running,
                cancelled: false,
                checkpoint: Value::Null,
                result: Value::Null,
            };
            state.jobs.push(job.clone());
            Ok((job, Some(lock)))
        })
    }
    pub fn start(
        store: Store,
        access: Access,
        task: Task,
        key: &str,
        resume: Option<u32>,
    ) -> Result<Value, String> {
        let (mut job, lock) = Self::reserve(&store, task, key, resume)?;
        let receipt = job.view(false);
        if let Some(lease) = lock {
            tokio::spawn(async move {
                let _lease = lease;
                let (status, result) = job
                    .run(&store, &access)
                    .await
                    .unwrap_or_else(|error| (Status::Failed, json!({"error":error})));
                for _ in 0..10 {
                    let granted = access.grant();
                    if store
                        .transact(true, |state| {
                            let current = state.job(&job.id)?;
                            if current.attempt != job.attempt || current.status != Status::Running {
                                return Ok(());
                            }
                            if granted.is_err() {
                                current.status = Status::Interrupted;
                            } else if current.cancelled {
                                current.status = Status::Cancelled;
                            } else {
                                current.status = status;
                                current.result = result.clone();
                            }
                            Ok(())
                        })
                        .is_ok()
                    {
                        break;
                    }
                    drop(granted);
                    tokio::time::sleep(Duration::from_millis(30)).await;
                }
            });
        }
        Ok(receipt)
    }
    fn cancelled(&self, store: &Store, access: &Access) -> bool {
        access.grant().is_err()
            || store
                .transact(false, |state| Ok(state.job(&self.id)?.cancelled))
                .unwrap_or(false)
    }
    async fn run(&mut self, store: &Store, access: &Access) -> Result<(Status, Value), String> {
        if self.cancelled(store, access) {
            return Ok((Status::Cancelled, Value::Null));
        }
        let deadline = Duration::from_secs(180);
        match &self.task {
            Task::Suite { suite } => {
                let cancel = async {
                    loop {
                        tokio::time::sleep(Duration::from_millis(200)).await;
                        if self.cancelled(store, access) {
                            break;
                        }
                    }
                };
                let (status, code, log) =
                    project_task::run_until(Path::new(&access.root), *suite, deadline, cancel)
                        .await?;
                let status = match status {
                    "passed" => Status::Completed,
                    "cancelled" => Status::Cancelled,
                    "timeout" => Status::Timeout,
                    _ => Status::Failed,
                };
                Ok((
                    status,
                    json!({"code":code,"log":log.chars().take(3000).collect::<String>()}),
                ))
            }
            Task::Worker { input } => {
                let worker = access.worker.as_ref().ok_or("后台运行时不可用。")?;
                let start = std::time::Instant::now();
                for step in 0..256 {
                    if start.elapsed() >= deadline {
                        break;
                    }
                    if self.cancelled(store, access) {
                        return Ok((Status::Cancelled, Value::Null));
                    }
                    let message = json!({"id":self.id,"attempt":self.attempt,"step":step,"input":input,"checkpoint":self.checkpoint});
                    let output = worker
                        .invoke(
                            &access.plugin,
                            access.revision,
                            &access.digest,
                            Command::Job(message),
                        )
                        .await?;
                    if output.to_string().len() > 12 * 1024 {
                        return Err("任务输出过大。".into());
                    }
                    if let Some(result) = output.get("result") {
                        return Ok((Status::Completed, result.clone()));
                    }
                    let checkpoint = output
                        .get("checkpoint")
                        .ok_or("任务步骤必须返回 result 或 checkpoint。")?;
                    {
                        let _guard = access.grant()?;
                        store.transact(true, |state| {
                            let job = state.job(&self.id)?;
                            if job.attempt != self.attempt || job.cancelled {
                                return Err("任务已失效。".into());
                            }
                            job.checkpoint = checkpoint.clone();
                            Ok(())
                        })?;
                    }
                    self.checkpoint = checkpoint.clone();
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
                Ok((Status::Timeout, Value::Null))
            }
        }
    }
}
