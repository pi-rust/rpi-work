use super::{Activation, Duration, Instant, Lifecycle, Manager, Value, json};
use crate::plugins::settings_directory;
use std::{path::PathBuf, thread};
use tokio::sync::{mpsc, oneshot};

/// Native desktop actions. The panel bridge must bind the installation and action itself.
pub enum Command {
    /// Native-only, payload-free user signal to an approved on-demand registration.
    Signal,
    /// Native-only lifecycle notification bound to the exact store revision and archive.
    Lifecycle(Lifecycle),
    Start,
    Stop,
    Reload,
    Status,
    /// Native diagnostics. Includes a fresh `processUsage` sample if running.
    Metrics,
    /// Panel-compatible timings, quotas and retry counts without process data.
    PanelMetrics,
    Logs,
    Message(Value),
    Job(Value),
    Hook {
        event: super::hooks::Hook,
        input: Value,
        context: Value,
    },
    ListTools,
    CallTool {
        name: String,
        registration: String,
        input: Value,
    },
}
impl Command {
    pub fn from_panel(capability: &str, args: Value) -> Result<Self, String> {
        if capability == "desktop.runtime.message" {
            let mut args = args;
            if let Some(object) = args.as_object_mut()
                && object.len() == 1
                && let Some(input) = object.remove("input")
            {
                return Ok(Self::Message(input));
            }
            return Err("Expected only input".into());
        }
        if args != json!({}) {
            return Err("Runtime controls take no arguments".into());
        }
        match capability {
            "desktop.runtime.start" => Ok(Self::Start),
            "desktop.runtime.stop" => Ok(Self::Stop),
            "desktop.runtime.reload" => Ok(Self::Reload),
            "desktop.runtime.status" => Ok(Self::Status),
            "desktop.runtime.metrics" => Ok(Self::PanelMetrics),
            "desktop.runtime.logs" => Ok(Self::Logs),
            _ => Err("Unknown runtime action".into()),
        }
    }
}
struct Request {
    id: String,
    revision: u64,
    digest: String,
    command: Command,
    safe_epoch: Option<u64>,
    reply: oneshot::Sender<Result<Value, String>>,
    admit: Box<dyn FnOnce() -> Result<(), String> + Send>,
}

#[derive(Clone)]
pub struct Client(mpsc::Sender<Request>);
impl Client {
    pub async fn invoke(
        &self,
        id: &str,
        revision: u64,
        digest: &str,
        command: Command,
    ) -> Result<Value, String> {
        self.invoke_if(id, revision, digest, command, || Ok(()))
            .await
    }

    /// Apply a host-only cancellation check on the supervisor after queueing.
    /// The check must be short and cannot replace registry or operation grants.
    pub async fn invoke_if(
        &self,
        id: &str,
        revision: u64,
        digest: &str,
        command: Command,
        admit: impl FnOnce() -> Result<(), String> + Send + 'static,
    ) -> Result<Value, String> {
        if let Command::Message(input) = &command
            && input.to_string().len() > 16384
        {
            return Err("Worker message too big".into());
        }
        let safe_epoch = if matches!(
            command,
            Command::Signal | Command::Lifecycle(_) | Command::Metrics
        ) {
            let preferences = crate::plugins::Preferences::load()?;
            if preferences.safe_mode() {
                return Err("plugin_safe_mode".into());
            }
            Some(preferences.safe_epoch())
        } else {
            None
        };
        let (reply, rx) = oneshot::channel();
        self.0
            .try_send(Request {
                id: id.into(),
                revision,
                digest: digest.into(),
                command,
                safe_epoch,
                admit: Box::new(admit),
                reply,
            })
            .map_err(|_| "Worker queue unavailable")?;
        tokio::time::timeout(Duration::from_secs(5), rx)
            .await
            .map_err(|_| "Worker response timed out")?
            .map_err(|_| "Worker supervisor stopped")?
    }
}

pub struct Supervisor {
    pub client: Client,
    shutdown: Option<oneshot::Sender<()>>,
    thread: Option<thread::JoinHandle<()>>,
}
impl Supervisor {
    pub fn start(version: &str) -> Result<Self, String> {
        Self::start_at(
            settings_directory()?,
            std::env::current_exe().map_err(|e| e.to_string())?,
            version,
        )
    }
    #[cfg(feature = "test-fixtures")]
    pub fn start_fixture(exe: PathBuf, version: &str) -> Result<Self, String> {
        Self::start_at(settings_directory()?, exe, version)
    }
    fn start_at(directory: PathBuf, exe: PathBuf, version: &str) -> Result<Self, String> {
        let mut manager = Manager {
            directory,
            exe,
            version: version.into(),
            revision: None,
            safe_epoch: 0,
            workers: std::collections::BTreeMap::new(),
            events: std::collections::VecDeque::new(),
            stack: Vec::new(),
            remaining: 0,
        };
        let (tx, rx) = mpsc::channel::<Request>(32);
        let (shutdown, closed) = oneshot::channel();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| e.to_string())?;
        let handle = thread::Builder::new()
            .name("work-plugin-supervisor".into())
            .spawn(move || runtime.block_on(manager.run(rx, closed)))
            .map_err(|e| e.to_string())?;
        Ok(Self {
            client: Client(tx),
            shutdown: Some(shutdown),
            thread: Some(handle),
        })
    }
}
impl Drop for Supervisor {
    fn drop(&mut self) {
        self.shutdown.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

enum Action {
    User(Command),
    Tick,
    Idle,
}
impl Manager {
    async fn run(&mut self, mut rx: mpsc::Receiver<Request>, mut closed: oneshot::Receiver<()>) {
        let mut maintenance = tokio::time::interval(Duration::from_millis(100));
        maintenance.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut poll = Instant::now();
        loop {
            tokio::select! {
                _ = &mut closed => break,
                _ = maintenance.tick() => {
                    let now = Instant::now();
                    if now >= poll {
                        let _ = self.refresh();
                        poll = now + Duration::from_secs(1);
                    }
                    if let Some((id,command)) = self.next(now) { let _ = self.execute(&id,command).await; }
                },
                Some(request) = rx.recv() => {
                    if request.reply.is_closed() {continue;}
                    let result = match (request.admit)() {
                        Ok(()) if request.reply.is_closed() => continue,
                        Ok(()) => self.handle(&request.id,request.revision,&request.digest,request.safe_epoch,request.command).await,
                        Err(reason) => Err(reason),
                    };
                    let _ = request.reply.send(result);
                }
            }
        }
        let _ = tokio::time::timeout(Duration::from_secs(1), async {
            for id in self.workers.keys().cloned().collect::<Vec<_>>() {
                let _ = self.shutdown(&id, None).await;
            }
        })
        .await;
        self.workers.clear();
    }
    fn next(&mut self, now: Instant) -> Option<(String, Action)> {
        let mut next = None;
        for (id, worker) in &mut self.workers {
            if worker.stopped || worker.retry > now {
                continue;
            }
            let startup =
                worker.record.manifest.background.as_ref()?.activation == Activation::Startup;
            if let Some(process) = &mut worker.process {
                if !process.alive() {
                    worker.fail("Worker exited");
                    continue;
                }
                if let Some(wake) = process.wake {
                    if wake <= now && next.as_ref().is_none_or(|(old, _, _)| wake < *old) {
                        next = Some((wake, id.clone(), Action::Tick));
                    }
                } else if !startup && process.used.elapsed() >= Duration::from_secs(60) {
                    return Some((id.clone(), Action::Idle));
                }
            } else if worker.should_start(startup) {
                return Some((id.clone(), Action::User(Command::Start)));
            }
        }
        next.map(|(_, id, action)| (id, action))
    }

    async fn handle(
        &mut self,
        id: &str,
        revision: u64,
        digest: &str,
        safe_epoch: Option<u64>,
        command: Command,
    ) -> Result<Value, String> {
        self.refresh()?;
        if safe_epoch.is_some_and(|epoch| epoch != self.safe_epoch)
            || self.revision != Some(revision)
            || self
                .workers
                .get(id)
                .is_none_or(|w| w.record.sha256 != digest)
        {
            return Err("Worker installation changed".into());
        }
        let value = self.execute(id, Action::User(command)).await?;
        let _admission = super::Store::admit_inspector_call_at(
            &self.directory,
            revision,
            id,
            digest,
            "background.run",
        )?;
        self.check_epoch()?;
        Ok(value)
    }

    async fn execute(&mut self, id: &str, command: Action) -> Result<Value, String> {
        let idle = matches!(command, Action::Idle);
        self.remaining = 64;
        let result =
            tokio::time::timeout(Duration::from_secs(3), self.execute_inner(id, command)).await;
        self.events.clear();
        if let Ok(value) = result {
            value
        } else {
            for active in self
                .stack
                .drain(..)
                .chain(std::iter::once(id.to_owned()))
                .collect::<std::collections::BTreeSet<_>>()
            {
                if let Some(worker) = self.workers.get_mut(&active) {
                    worker.fail("Worker deadline exceeded");
                    if idle {
                        worker.recovery_pending = false;
                    }
                }
            }
            Err("Worker deadline exceeded".into())
        }
    }

    async fn execute_inner(&mut self, id: &str, command: Action) -> Result<Value, String> {
        let mut value = Value::Null;
        match command {
            Action::User(Command::Lifecycle(event)) => self.lifecycle(id, event).await?,
            Action::User(Command::Signal) => self.signal(id).await?,
            Action::User(Command::Metrics) => return self.native_metrics(id),
            Action::User(Command::PanelMetrics) => {
                return Ok(self
                    .workers
                    .get_mut(id)
                    .ok_or("Missing worker")?
                    .metrics_snapshot());
            }
            Action::User(Command::Status) => {
                let worker = self.workers.get(id).ok_or("Missing worker")?;
                return Ok(
                    json!({"running":worker.process.is_some(),"stopped":worker.stopped,"failures":worker.failures,"services":worker.services}),
                );
            }
            Action::User(Command::Logs) => {
                return Ok(json!(self.workers.get(id).ok_or("Missing worker")?.logs));
            }
            Action::Idle | Action::User(Command::Stop) => {
                if matches!(command, Action::User(Command::Stop)) {
                    let worker = self.workers.get_mut(id).ok_or("Missing worker")?;
                    worker.stopped = true;
                    worker.recovery_pending = false;
                }
                let _ = self.shutdown(id, None).await;
            }
            Action::User(Command::Reload | Command::Start) => {
                if matches!(command, Action::User(Command::Reload)) {
                    let _ = self.shutdown(id, None).await;
                }
                let worker = self.workers.get_mut(id).ok_or("Missing worker")?;
                // A rejected restart during cooldown must leave the stop in force.
                if worker.retry <= Instant::now() {
                    worker.stopped = false;
                }
                self.activate(id).await?;
            }
            Action::Tick => {
                self.dispatch(id, json!({"kind":"tick"})).await?;
            }
            Action::User(Command::Hook {
                event,
                input,
                context,
            }) => {
                value = self.hook(id, event, input, context).await?;
            }
            Action::User(Command::ListTools) => {
                value = self.list_tools(id).await?;
            }
            Action::User(Command::CallTool {
                name,
                registration,
                input,
            }) => {
                value = self.call_tool(id, &name, &registration, input).await?;
            }
            Action::User(Command::Job(input)) => {
                self.activate(id).await?;
                value = self
                    .dispatch(id, json!({"kind":"job","input":input}))
                    .await?;
            }
            Action::User(Command::Message(input)) => {
                self.activate(id).await?;
                value = self
                    .dispatch(id, json!({"kind":"message","input":input}))
                    .await?;
            }
        }
        while let Some((peer, message)) = self.events.pop_front() {
            self.remaining = self.remaining.checked_sub(1).ok_or("Worker event limit")?;
            let Some(target) = self.workers.get(&peer) else {
                continue;
            };
            let key = (
                message["caller"].as_str().unwrap_or_default().to_owned(),
                message["name"].as_str().unwrap_or_default().to_owned(),
            );
            if target.subscriptions.contains(&key)
                && self.permits(&key.0, "background.events.publish")
                && self.authorize(&key.0, "background.events.publish").is_ok()
                && self.authorize(&peer, "background.events.subscribe").is_ok()
            {
                let _ = self.dispatch(&peer, message).await;
            }
        }
        Ok(value)
    }
}
