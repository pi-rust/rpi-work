//! Dedicated per-binding process. The desktop owns the binding and resolves requests on its UI task.
use super::{Archive, Process, Record, Store, archive_path, validate_inspector_grants};
use crate::plugins::settings_directory;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeSet, path::PathBuf, time::Duration};
use tokio::sync::{mpsc, oneshot};
use tokio::time::{Instant, sleep_until, timeout};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Batch {
    calls: Vec<Call>,
    logs: Vec<String>,
    wait: Option<u64>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Call {
    key: u64,
    action: String,
    args: Value,
    tool: Option<String>,
}
pub struct Invocation {
    pub action: String,
    pub arguments: Value,
    pub tool: Option<String>,
    pub reply: oneshot::Sender<Result<Value, String>>,
}

pub struct ProjectWorker {
    pub requests: mpsc::Receiver<Invocation>,
    pub events: mpsc::Sender<Value>,
    pub logs: mpsc::Receiver<String>,
    cancel: Option<oneshot::Sender<()>>,
    task: tokio::task::JoinHandle<Result<(), String>>,
}
impl Drop for ProjectWorker {
    fn drop(&mut self) {
        self.cancel.take();
    }
}
impl ProjectWorker {
    /// Start from the current registry and its verified archive only.
    pub async fn start(record: Record, version: String) -> Result<Self, String> {
        Self::start_at(
            record,
            version,
            std::env::current_exe().map_err(|e| e.to_string())?,
        )
        .await
    }
    #[cfg(feature = "test-fixtures")]
    pub async fn fixture(record: Record, version: String, exe: PathBuf) -> Result<Self, String> {
        Self::start_at(record, version, exe).await
    }
    async fn start_at(record: Record, version: String, exe: PathBuf) -> Result<Self, String> {
        let directory = settings_directory()?;
        let (record, script) = tokio::task::spawn_blocking(move || {
            let path = archive_path(&directory, &record.sha256)?;
            if !path.symlink_metadata().is_ok_and(|m| m.is_file()) {
                return Err("Missing project worker archive".to_string());
            }
            let (archive, _) = Archive::read(&path, &version)?;
            if archive.sha256() != record.sha256
                || archive.manifest().id != record.manifest.id
                || archive.manifest().background != record.manifest.background
                || archive.manifest().limits != record.manifest.limits
            {
                return Err("Project worker archive changed".into());
            }
            validate_inspector_grants(
                archive.manifest(),
                archive.inspector_bundle(),
                &record.inspector_grants,
            )?;
            drop(Store::admit_worker_at(
                &directory,
                &record,
                "background.run",
            )?);
            let script = archive
                .project_script()
                .ok_or("No approved project entry")?
                .to_owned();
            Ok((record, script))
        })
        .await
        .map_err(|_| "Worker verification interrupted")??;
        let actions = record
            .manifest
            .background
            .as_ref()
            .ok_or("No worker")?
            .project_actions();
        let process = Process::launch(&exe, &record.manifest.id, &script, Some(actions)).await?;
        let (tx, requests) = mpsc::channel(8);
        let (events, rx) = mpsc::channel(16);
        let (log, logs) = mpsc::channel(64);
        let (cancel, stop) = oneshot::channel();
        let (ready, started) = oneshot::channel();
        let mut driver = Driver {
            record,
            process,
            tx,
            rx,
            log,
            ready: Some(ready),
        };
        let task = tokio::spawn(async move {
            let result = tokio::select! {biased; _=stop=>Ok(()), result=driver.run()=>result};
            let _ = timeout(
                Duration::from_millis(300),
                driver.process.exchange(&json!({"kind":"shutdown"})),
            )
            .await;
            result
        });
        let runtime = Self {
            requests,
            events,
            logs,
            cancel: Some(cancel),
            task,
        };
        started
            .await
            .map_err(|_| "Project script could not start")?;
        Ok(runtime)
    }
    pub async fn outcome(&mut self) -> Result<(), String> {
        (&mut self.task).await.map_err(|_| "Project worker lost")?
    }
}
struct Driver {
    record: Record,
    process: Process,
    tx: mpsc::Sender<Invocation>,
    rx: mpsc::Receiver<Value>,
    log: mpsc::Sender<String>,
    ready: Option<oneshot::Sender<()>>,
}
impl Driver {
    fn authorize(&self, capability: &str) -> Result<(), String> {
        Store::admit_worker_at(&settings_directory()?, &self.record, capability).map(drop)
    }
    fn submit(&self, call: Call) -> Result<oneshot::Receiver<Result<Value, String>>, String> {
        let grant =
            work_plugin_api::host_permission(&call.action).ok_or("Unknown background action")?;
        self.authorize(&grant)?;
        let tool = call.tool.as_deref().unwrap_or_default();
        if !call.args.is_object()
            || call.args.to_string().len() > 16384
            || (call.action == "desktop.tools.call") != call.tool.is_some()
            || self
                .record
                .manifest
                .limits
                .as_ref()
                .is_some_and(|limits| !limits.allows(&call.action, tool, &call.args))
        {
            return Err("Background action outside approved limits".into());
        }
        let (reply, rx) = oneshot::channel();
        self.tx
            .try_send(Invocation {
                action: call.action,
                arguments: call.args,
                tool: call.tool,
                reply,
            })
            .map_err(|_| "Background request queue unavailable")?;
        Ok(rx)
    }
    async fn run(&mut self) -> Result<(), String> {
        let mut next = json!({"kind":"activate"});
        let mut inflight = BTreeSet::new();
        let mut replies = tokio::task::JoinSet::new();
        let mut budget = 64usize;
        let mut reset = Instant::now();
        loop {
            self.authorize("background.run")?;
            let frame = timeout(Duration::from_secs(3), self.process.exchange(&next))
                .await
                .map_err(|_| "Project callback timed out")??;
            let batch: Batch = serde_json::from_value(frame["result"].clone())
                .map_err(|_| "Invalid project response")?;
            self.authorize("background.run")?;
            if let Some(ready) = self.ready.take() {
                ready
                    .send(())
                    .map_err(|()| "Project activation cancelled")?;
            }
            if reset.elapsed() >= Duration::from_secs(1) {
                budget = 64;
                reset = Instant::now();
            }
            budget = budget
                .checked_sub(batch.calls.len())
                .ok_or("Project worker rate exceeded")?;
            if batch.calls.len() + inflight.len() > 8 || batch.logs.len() > 16 {
                return Err("Worker queue limit".into());
            }
            for line in batch.logs {
                let _ = self.log.try_send(line.chars().take(256).collect());
            }
            for call in batch.calls {
                let key = call.key;
                if !inflight.insert(key) {
                    return Err("Duplicate project request".into());
                }
                let response = self.submit(call);
                replies.spawn(async move {
                    let result = match response {
                        Ok(receiver) => timeout(Duration::from_secs(240), receiver)
                            .await
                            .ok()
                            .and_then(Result::ok)
                            .unwrap_or_else(|| {
                                Err("Response uncertain; check before retrying".into())
                            }),
                        Err(reason) => Err(reason),
                    };
                    (key, result)
                });
            }
            let wake =
                Instant::now() + Duration::from_millis(batch.wait.unwrap_or(1000).clamp(50, 1000));
            next = tokio::select! {
                msg=self.rx.recv()=>json!({"kind":"event","event":msg.ok_or("Project binding closed")?}),
                response=replies.join_next(), if !replies.is_empty()=>{
                    let (key,result)=response.ok_or("Worker reply lost")?.map_err(|_|"Project invocation interrupted")?;
                    inflight.remove(&key);
                    match result {
                        Ok(value) if value.to_string().len()<60*1024=>json!({"kind":"reply","key":key,"value":value}),
                        Ok(_)=>json!({"kind":"reply","key":key,"error":"Project response too large"}),
                        Err(error)=>json!({"kind":"reply","key":key,"error":error.chars().take(512).collect::<String>()}),
                    }
                }
                ()=sleep_until(wake)=>json!({"kind":"tick"}),
            };
        }
    }
}
