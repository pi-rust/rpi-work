//! One desktop-local supervisor. No worker receives a raw host handle or filesystem path.
mod bindings;
pub mod hooks;
mod mailbox;
mod metrics;
mod process;
pub mod project;
mod router;
mod runtime;
mod sandbox;
mod service;
mod supervisor;
mod tools;
mod worker;
use super::{Archive, InspectorAdmission, Record, Store, archive_path, validate_inspector_grants};
use process::Process;
#[cfg(target_os = "macos")]
pub use process::{ChildUsage, child_usage};
pub use runtime::Lifecycle;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    path::PathBuf,
    time::{Duration, Instant},
};
pub use supervisor::{Client, Command, Supervisor};
pub use tools::GRANT as TOOL_GRANT;
use work_plugin_api::{Activation, Background};
use worker::FRAME;
pub use worker::{WORKER_FLAG, run_worker};

struct Worker {
    record: Record,
    process: Option<Process>,
    services: BTreeMap<String, service::Service>,
    bindings: bindings::Bindings,
    tools: BTreeMap<String, tools::Tool>,
    subscriptions: BTreeSet<(String, String)>,
    metrics: metrics::Metrics,
    logs: VecDeque<String>,
    retry: Instant,
    failures: u32,
    stopped: bool,
    notified: bool,
    recovery_pending: bool,
    restarts: u32,
    quota: Option<runtime::Quota>,
}
impl Worker {
    fn new(record: Record) -> Self {
        Self {
            quota: record
                .inspector_grants
                .contains(Background::RUNTIME_QUOTA)
                .then(runtime::Quota::new),
            record,
            process: None,
            services: BTreeMap::new(),
            bindings: bindings::Bindings::default(),
            tools: BTreeMap::new(),
            subscriptions: BTreeSet::new(),
            metrics: metrics::Metrics::default(),
            logs: VecDeque::new(),
            retry: Instant::now(),
            failures: 0,
            stopped: false,
            notified: false,
            recovery_pending: false,
            restarts: 0,
        }
    }
    fn log(&mut self, message: &str) {
        if self.logs.len() >= 64 {
            self.logs.pop_front();
        }
        self.logs.push_back(message.into());
    }
    fn clear(&mut self) {
        self.process = None;
        self.services.clear();
        self.bindings.clear();
        self.tools.clear();
        self.subscriptions.clear();
    }
    fn fail(&mut self, error: &'static str) {
        self.clear();
        self.log(error);
        self.stopped |= self.recovery_exhausted();
        self.recovery_pending = !self.stopped;
        self.failures = self.failures.saturating_add(1);
        self.retry = Instant::now() + Duration::from_secs(1 << self.failures.min(6));
    }
}

struct Manager {
    directory: PathBuf,
    exe: PathBuf,
    version: String,
    revision: Option<u64>,
    safe_epoch: u64,
    workers: BTreeMap<String, Worker>,
    stack: Vec<String>,
    events: VecDeque<(String, Value)>,
    remaining: usize,
}

impl Manager {
    fn refresh(&mut self) -> Result<(), String> {
        let preferences = crate::plugins::Preferences::load_at(&self.directory);
        if preferences
            .as_ref()
            .ok()
            .is_none_or(|prefs| prefs.safe_mode() || prefs.safe_epoch() != self.safe_epoch)
        {
            self.workers.clear();
            self.events.clear();
            self.revision = None;
            let preferences = preferences?;
            self.safe_epoch = preferences.safe_epoch();
            if preferences.safe_mode() {
                return Ok(());
            }
        }
        let mut store = Store::load_at(&self.directory).inspect_err(|_| {
            self.workers.clear();
            self.events.clear();
            self.revision = None;
        })?;
        // Device policy can change independently of the archive registry. Reconcile
        // the eligible set even if only the policy changed or expired.
        store.records.retain(|record| {
            record.enabled
                && !record.development
                && record
                    .manifest
                    .background
                    .as_ref()
                    .is_some_and(|bg| bg.activation != Activation::Project)
                && record.inspector_grants.contains("background.run")
                && crate::plugins::policy::check(&self.directory, record).is_ok()
        });
        if self.revision == Some(store.revision)
            && self.workers.len() == store.records.len()
            && store
                .records
                .iter()
                .all(|r| self.workers.contains_key(&r.manifest.id))
        {
            return Ok(());
        }
        // Device workers are independent. Never carry a process across an owner change.
        let mut previous = std::mem::take(&mut self.workers);
        self.events.clear();
        self.revision = Some(store.revision);
        for record in store.records {
            let id = record.manifest.id.clone();
            let worker = previous
                .remove(&id)
                .filter(|old| {
                    old.record.worker_revision == record.worker_revision
                        && old.record.sha256 == record.sha256
                        && old.record.inspector_grants == record.inspector_grants
                        && old.record.manifest.background == record.manifest.background
                })
                .unwrap_or_else(|| Worker::new(record));
            self.workers.insert(id, worker);
        }
        Ok(())
    }

    fn permits(&self, id: &str, permission: &str) -> bool {
        self.workers
            .get(id)
            .is_some_and(|w| !w.stopped && w.record.inspector_grants.contains(permission))
    }

    fn authorize(&self, id: &str, permission: &str) -> Result<InspectorAdmission, String> {
        let worker = self.workers.get(id).ok_or("Worker unavailable")?;
        let admission = Store::admit_worker_at(&self.directory, &worker.record, permission)?;
        self.check_epoch()?;
        Ok(admission)
    }

    // Called under registry admission. A safe-mode round trip expires in-flight work.
    fn check_epoch(&self) -> Result<(), String> {
        if crate::plugins::Preferences::load_at(&self.directory)?.safe_epoch() != self.safe_epoch {
            return Err("Worker authorization expired".into());
        }
        Ok(())
    }

    fn script(&self, id: &str) -> Result<String, String> {
        let record = &self.workers.get(id).ok_or("Worker unavailable")?.record;
        let path = archive_path(&self.directory, &record.sha256)?;
        if !path.symlink_metadata().is_ok_and(|m| m.is_file()) {
            return Err("Worker TAR unavailable".into());
        }
        let (archive, _) = Archive::read(&path, &self.version)?;
        if archive.sha256() != record.sha256
            || archive.manifest().id != id
            || archive.manifest().background != record.manifest.background
        {
            return Err("Worker TAR registration changed".into());
        }
        validate_inspector_grants(
            archive.manifest(),
            archive.inspector_bundle(),
            &record.inspector_grants,
        )?;
        Ok(archive
            .background_script()
            .ok_or("Missing worker script")?
            .to_owned())
    }

    async fn activate(&mut self, id: &str) -> Result<(), String> {
        let worker = self.workers.get(id).ok_or("Worker unavailable")?;
        if worker.stopped || Instant::now() < worker.retry {
            return Err("Worker stopped or cooling down".into());
        }
        if self.stack.len() >= 4 || self.stack.iter().any(|item| item == id) {
            return Err("Recursive worker call".into());
        }
        if worker.process.is_some() {
            return Ok(());
        }
        let result = self.launch(id).await;
        if result.is_err()
            && let Some(worker) = self.workers.get_mut(id)
            && worker.retry <= Instant::now()
        {
            worker.fail("Worker launch failed");
        }
        result
    }

    async fn launch(&mut self, id: &str) -> Result<(), String> {
        let script = self.script(id)?;
        drop(self.authorize(id, "background.run")?);
        let process = Process::start(&self.exe, id, &script).await?;
        self.workers.get_mut(id).ok_or("Missing worker")?.process = Some(process);
        let lifecycle = self.permits(id, Background::LIFECYCLE);
        Box::pin(self.dispatch(id, json!({"kind":"activate", "lifecycle":lifecycle}))).await?;
        self.workers
            .get_mut(id)
            .ok_or("Missing worker")?
            .recovery_pending = false;
        Ok(())
    }

    async fn dispatch(&mut self, id: &str, message: Value) -> Result<Value, String> {
        drop(self.authorize(id, "background.run")?);
        let mut process = self
            .workers
            .get_mut(id)
            .and_then(|w| w.process.take())
            .ok_or("Worker unavailable")?;
        let started = Instant::now();
        let kind = message["kind"].as_str().unwrap_or("unknown").to_owned();
        self.stack.push(id.into());
        let result = self.exchange(id, &mut process, message).await;
        self.stack.pop();
        let worker = self.workers.get_mut(id).ok_or("Missing worker")?;
        worker.metrics.record(&kind, started, result.is_ok());
        if result.is_ok() {
            worker.process = Some(process);
        } else {
            worker.fail("Worker dispatch failed");
        }
        result
    }

    async fn exchange(
        &mut self,
        id: &str,
        process: &mut Process,
        mut message: Value,
    ) -> Result<Value, String> {
        process.used = Instant::now();
        let shutdown = message["kind"] == "shutdown";
        loop {
            // A nested service can outlive either caller's grant.
            drop(self.authorize(id, "background.run")?);
            let frame = process.exchange(&message).await?;
            drop(self.authorize(id, "background.run")?);
            if let Some(result) = frame.get("result") {
                process.wake = result["wait"]
                    .as_u64()
                    .map(|ms| Instant::now() + Duration::from_millis(ms.min(86_400_000)));
                return Ok(result["value"].clone());
            }
            self.remaining = self
                .remaining
                .checked_sub(1)
                .ok_or("Worker operation limit")?;
            let request = frame.get("request").ok_or("Expected a worker request")?;
            if shutdown
                && !matches!(
                    request["op"].as_str(),
                    Some("unregister" | "unsubscribe" | "withdraw" | "log")
                )
            {
                return Err("Worker is shutting down".into());
            }
            if let Some(quota) = self
                .workers
                .get_mut(id)
                .and_then(|worker| worker.quota.as_mut())
                && !quota.admit(Instant::now())
            {
                message = json!({"error":"Worker bridge quota exceeded"});
                continue;
            }
            message = match self.route(id, request).await {
                Ok(value) => json!({"value":value}),
                Err(error) => json!({"error":error}),
            };
        }
    }
}
