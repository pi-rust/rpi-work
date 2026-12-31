//! A project worker belongs to one window navigation, never to the WebView that requested it.
use super::{
    AbortOnDrop, Shell,
    lifecycle::{Lifecycle, Stream},
    project::{self, ProjectPanel},
    sessions::Handles,
    state::Observe,
};
use crate::data::{Node, SessionFrame, plugin_project::Operation};
use gpui::{AsyncWindowContext, Context, PromptButton, PromptLevel, Task, WeakEntity, Window};
use serde_json::{Value, json};
use std::{cell::RefCell, collections::VecDeque, rc::Rc, sync::Arc, time::Duration};
use tokio::sync::mpsc;
use work_host::plugins::{
    Record, Store,
    background::project::{Invocation, ProjectWorker},
};
use work_plugin_api::{
    Background, Contribution, OBSERVE_CORRELATED, OBSERVE_LIFECYCLE, UiAction, UiScope, UiSlot,
};

const LIFECYCLE_INTERVAL: Duration = Duration::from_millis(250);
const ACTION_INTERVAL: Duration = Duration::from_millis(100);
const RECEIVE_UI_ACTION: &str = Background::RECEIVE_UI_ACTION;
const STALE: &str = "项目后台任务的授权或工作区已变化。";
#[derive(Clone)]
pub(super) struct Binding {
    pub record: Arc<Record>,
    owner: ProjectPanel,
    node: Node,
    navigation: u64,
    events: mpsc::Sender<Value>,
    // The job feed and the request loop share only this worker instance's active stream.
    stream: Rc<RefCell<Option<Stream>>>,
    feed_generation: Option<Arc<()>>,
    pub changed: tokio::sync::watch::Receiver<()>,
}
#[derive(Default)]
struct Actions {
    generation: Arc<()>,
    busy: bool,
}
pub(in crate::shell) struct Active {
    activity: Option<Task<()>>,
    actions: Option<Actions>,
    pub(in super::super) publication: super::super::presentation::Publication,
    binding: Binding,
    token: Arc<()>,
    logs: Rc<RefCell<VecDeque<String>>>,
    _lifetime: tokio::sync::watch::Sender<()>,
    _task: Task<()>,
}
impl Active {
    pub(in super::super) fn presentation_live(&self, shell: &Shell) -> bool {
        self.binding.live(shell, &self.token)
    }
    pub(in crate::shell) fn authorized(&self, current: &Record) -> bool {
        let previous = &self.binding.record;
        current.enabled
            && current.sha256 == previous.sha256
            && current.worker_revision == previous.worker_revision
            && current.inspector_grants == previous.inspector_grants
    }
}
pub(super) fn binding(shell: &Shell, token: &Arc<()>) -> Option<Binding> {
    shell
        .plugin_ui
        .workers
        .values()
        .find(|run| Arc::ptr_eq(&run.token, token))
        .map(|run| {
            let mut binding = run.binding.clone();
            binding.feed_generation = binding.stream.borrow().as_ref().map(Stream::generation);
            binding
        })
}
impl Binding {
    pub(super) fn owner(&self, shell: &Shell) -> Result<ProjectPanel, String> {
        let mut owner = self.owner.clone();
        owner.revision = shell.desktop_plugins.archives.revision;
        if !current(shell, &owner, &self.node, self.navigation) {
            return Err(STALE.into());
        }
        Ok(owner)
    }
    pub(super) fn live(&self, shell: &Shell, token: &Arc<()>) -> bool {
        current(shell, &self.owner, &self.node, self.navigation)
            && !self.events.is_closed()
            && shell
                .plugin_ui
                .workers
                .get(&self.owner.plugin)
                .is_some_and(|run| {
                    Arc::ptr_eq(&run.token, token)
                        && shell
                            .desktop_plugins
                            .archives
                            .records()
                            .iter()
                            .any(|r| r.manifest.id == self.owner.plugin && run.authorized(r))
                })
    }
    pub(super) fn emit(&self, field: &str, value: Value) -> bool {
        let Ok(permit) = self.events.try_reserve() else {
            return false;
        };
        // Scope::project_feed has already checked the binding and the feed's own grant.
        if field == "projectEvent"
            && value["event"]["kind"] == "job"
            && let Some(generation) = self.feed_generation.as_ref()
            && let Some(stream) = self.stream.borrow_mut().as_mut()
            && Arc::ptr_eq(generation, &stream.generation())
        {
            stream.observe_jobs("desktop.jobs.subscribe", &value["event"]);
        }
        permit.send(json!({"type":"hostState","field":field,"value":value}));
        true
    }
    async fn invoke(
        &self,
        shell: &WeakEntity<Shell>,
        cx: &mut AsyncWindowContext,
        token: &Arc<()>,
        handles: &mut Handles,
        input: (&str, Option<&str>, Value),
    ) -> Result<Value, String> {
        let (capability, tool, args) = input;
        let action = tool.unwrap_or(capability);
        let check = |shell: &Shell| {
            if self.live(shell, token) {
                Ok(())
            } else {
                Err(STALE.to_owned())
            }
        };
        shell
            .update(cx, |shell, _| check(shell))
            .map_err(|_| STALE)??;
        let record = self.record.clone();
        let name = capability.to_owned();
        let grant = cx
            .background_executor()
            .spawn(async move { Store::admit_project_call(&record, &name) })
            .await?;
        if matches!(
            capability,
            OBSERVE_LIFECYCLE | OBSERVE_CORRELATED | RECEIVE_UI_ACTION
        ) {
            let Observe { subscribe } =
                serde_json::from_value(args).map_err(|_| "Expected a subscribe boolean")?;
            return shell
                .update(cx, |shell, cx| {
                    check(shell)?;
                    let plugin = &self.owner.plugin;
                    if capability != RECEIVE_UI_ACTION {
                        let stream = if !subscribe {
                            None
                        } else if capability == OBSERVE_CORRELATED {
                            Some(Stream::new_correlated(shell)?)
                        } else {
                            Some(Stream::new(shell)?)
                        };
                        let activity = stream
                            .as_ref()
                            .map(|stream| self.watch_activity(stream, token, cx));
                        self.stream.replace(stream);
                        shell
                            .plugin_ui
                            .workers
                            .get_mut(plugin)
                            .ok_or(STALE)?
                            .activity = activity;
                    } else {
                        shell
                            .plugin_ui
                            .workers
                            .get_mut(plugin)
                            .ok_or(STALE)?
                            .actions = subscribe.then(Actions::default);
                        cx.notify();
                    }
                    Ok(json!({"subscribed":subscribe}))
                })
                .map_err(|_| STALE)?;
        }
        if matches!(
            capability,
            work_plugin_api::PATCH_UI_ITEMS
                | work_plugin_api::REMOVE_UI_ITEMS
                | work_plugin_api::CLEAR_UI_ITEMS
        ) {
            return shell
                .update(cx, |shell, cx| {
                    check(shell)?;
                    let response =
                        shell.change_worker_items(&self.owner.plugin, capability, args)?;
                    shell.repaint_transcript(cx);
                    cx.notify();
                    Ok(response)
                })
                .map_err(|_| STALE)?;
        }
        if capability == work_plugin_api::SET_UI_ITEMS {
            return shell
                .update(cx, |shell, cx| {
                    check(shell)?;
                    let count = shell.publish_worker_items(&self.owner.plugin, args)?;
                    shell.repaint_transcript(cx);
                    cx.notify();
                    Ok(json!({"count":count}))
                })
                .map_err(|_| STALE)?;
        }
        drop(grant);
        let result = if capability == Background::SCHEDULE_SUMMARY {
            if args != json!({}) {
                return Err("invalid_summary_arguments".into());
            }
            let read = self.node.plugin_capability(
                work_core::components::jobs::SUMMARY.into(),
                json!({(work_core::components::jobs::PROJECT_FIELD): self.owner.project}),
            );
            let _abort = AbortOnDrop(read.abort_handle());
            read.await.map_err(|_| STALE)?
        } else if work_plugin_api::PROJECT_OPERATIONS.contains(&capability) {
            let op = Operation::parse(capability, args)?;
            if let Some(review) = op.review() {
                let detail = format!(
                    "后台插件 {}\n项目 {}\n{capability}\n\n{review}",
                    self.owner.plugin, self.owner.root
                );
                let answer = cx.prompt(
                    PromptLevel::Warning,
                    "允许后台插件执行此次操作？",
                    Some(&detail),
                    &[PromptButton::ok("允许一次"), PromptButton::cancel("取消")],
                );
                if answer.await != Ok(0) {
                    return Err("已取消。".into());
                }
            }
            let record = self.record.clone();
            let name = capability.to_owned();
            let grant = cx
                .background_executor()
                .spawn(async move { Store::admit_project_call(&record, &name) })
                .await?;
            let job = shell
                .update(cx, |shell, _| {
                    check(shell)?;
                    if let Operation::Save(save) = &op
                        && shell
                            .files
                            .has_open_document(&self.owner.project, &save.path)
                    {
                        return Err("请先关闭编辑器中打开的文件。".to_owned());
                    }
                    Ok(self.node.plugin_project(
                        op,
                        self.owner.project.clone(),
                        self.owner.root.clone(),
                        self.owner.digest.clone(),
                    ))
                })
                .map_err(|_| STALE)??;
            drop(grant);
            let _abort = AbortOnDrop(job.abort_handle());
            job.await.map_err(|_| STALE)?
        } else {
            handles
                .invoke(
                    shell,
                    cx,
                    token,
                    (capability, action),
                    args,
                    Some(self.navigation),
                )
                .await
        };
        shell
            .update(cx, |shell, _| check(shell))
            .map_err(|_| STALE)??;
        if capability.starts_with("desktop.jobs.")
            && let Ok(value) = &result
            && let Some(stream) = self.stream.borrow_mut().as_mut()
        {
            stream.observe_jobs(capability, value);
        }
        result
    }
}

fn current(shell: &Shell, owner: &ProjectPanel, node: &Node, navigation: u64) -> bool {
    shell.navigation_revision == navigation
        && shell
            .node
            .as_ref()
            .is_some_and(|n| n.is_local() && n.same_connection(node))
        && shell
            .project
            .and_then(|i| shell.snapshot.projects.get(i))
            .is_some_and(|p| !p.removed && p.id == owner.project && p.path == owner.root)
}

pub(super) async fn manage(
    shell: &WeakEntity<Shell>,
    cx: &mut AsyncWindowContext,
    token: &Arc<()>,
    capability: &str,
    args: Value,
    navigation: Option<u64>,
) -> Result<Value, String> {
    if args != json!({}) {
        return Err("项目后台操作不接受参数。".into());
    }
    let navigation = navigation.ok_or(STALE)?;
    let (owner, node) = cx
        .update(|window, cx| {
            shell.update(cx, |shell, _| {
                if !shell.live_inspector(token, window) || shell.navigation_revision != navigation {
                    return Err(STALE.to_owned());
                }
                Ok((
                    project::binding_for(shell, token)?,
                    shell.node.clone().ok_or(STALE)?,
                ))
            })
        })
        .map_err(|_| STALE)?
        .map_err(|_| STALE)??;
    if capability == "desktop.runtime.unbindProject" {
        return shell
            .update(cx, |shell, cx| {
                let released = shell.plugin_ui.workers.remove(&owner.plugin).is_some();
                cx.notify();
                json!({"released":released})
            })
            .map_err(|_| STALE.into());
    }
    if capability == "desktop.runtime.projectStatus" {
        return shell
            .update(cx, |shell, _| {
                let active = shell
                    .plugin_ui
                    .workers
                    .get(&owner.plugin)
                    .filter(|run| run.binding.live(shell, &run.token));
                let logs = active
                    .map(|run| run.logs.borrow().clone())
                    .unwrap_or_default();
                json!({"bound":active.is_some(),"logs":logs})
            })
            .map_err(|_| STALE.into());
    }
    start(shell, cx, owner, node, navigation, Some(token)).await
}

async fn start(
    shell: &WeakEntity<Shell>,
    cx: &mut AsyncWindowContext,
    owner: ProjectPanel,
    node: Node,
    navigation: u64,
    token: Option<&Arc<()>>,
) -> Result<Value, String> {
    let record = shell
        .update(cx, |shell, _| {
            shell
                .desktop_plugins
                .archives
                .records()
                .iter()
                .find(|r| {
                    r.manifest.id == owner.plugin
                        && r.sha256 == owner.digest
                        && r.enabled
                        && r.inspector_grants.contains("background.run")
                })
                .cloned()
        })
        .map_err(|_| STALE)?
        .ok_or(STALE)?;
    let actions = record
        .manifest
        .background
        .as_ref()
        .ok_or(STALE)?
        .project_actions();
    if actions.is_empty() {
        return Err("未声明项目后台权限。".into());
    }
    let detail = format!(
        "插件 {}\n项目 {}\n关闭面板后仍可调用以下操作。切换会话、项目或节点后停止。敏感操作仍需逐次确认。\n\n{}",
        owner.plugin,
        owner.root,
        actions.join("\n")
    );
    let answer = cx.prompt(
        PromptLevel::Warning,
        "允许插件在此项目后台运行？",
        Some(&detail),
        &[PromptButton::ok("启动"), PromptButton::cancel("取消")],
    );
    if answer.await != Ok(0) {
        return Err("已取消启动。".into());
    }
    let check = |shell: &Shell| -> Result<(), String> {
        if !current(shell, &owner, &node, navigation)
            || shell.desktop_plugins.archives.revision != owner.revision
            || token.is_some_and(|token| project::binding_for(shell, token).as_ref() != Ok(&owner))
        {
            return Err(STALE.into());
        }
        if shell.plugin_ui.workers.contains_key(&owner.plugin) {
            return Err("本插件已在此项目运行。".into());
        }
        Ok(())
    };
    shell
        .update(cx, |shell, _| check(shell))
        .map_err(|_| STALE)??;
    let copy = record.clone();
    let launch = node.provider_request_runtime().spawn(async move {
        #[cfg(test)]
        if let Some(exe) = std::env::var_os("WORKER_DESKTOP") {
            return ProjectWorker::fixture(copy, env!("CARGO_PKG_VERSION").into(), exe.into())
                .await;
        }
        ProjectWorker::start(copy, env!("CARGO_PKG_VERSION").into()).await
    });
    let _abort = AbortOnDrop(launch.abort_handle());
    let worker = launch.await.map_err(|_| STALE)??;
    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| {
            check(shell)?;
            let (lifetime, changed) = tokio::sync::watch::channel(());
            let binding = Binding {
                record: Arc::new(record),
                owner: owner.clone(),
                node: node.clone(),
                navigation,
                events: worker.events.clone(),
                stream: Default::default(),
                feed_generation: None,
                changed,
            };
            let mut navigation_changed = shell.plugin_ui.session_changes();
            let token = Arc::new(());
            let logs = Rc::new(RefCell::new(VecDeque::new()));
            let target = token.clone();
            let output = logs.clone();
            let context = binding.clone();
            let task = cx.spawn_in(window, async move |shell, cx| {
                let result = tokio::select! {
                    biased;
                    _=navigation_changed.changed()=>return,
                    result=run(worker,&shell,cx,&target,context,output)=>result,
                };
                let _ = shell.update(cx, |shell, cx| {
                    shell
                        .plugin_ui
                        .workers
                        .retain(|_, run| !Arc::ptr_eq(&run.token, &target));
                    if let Err(error) = result {
                        shell.show_workbench_notice(error, std::time::Duration::from_secs(5), cx);
                    }
                    cx.notify();
                });
            });
            shell.plugin_ui.workers.insert(
                owner.plugin.clone(),
                Active {
                    activity: None,
                    actions: None,
                    publication: Default::default(),
                    binding,
                    token,
                    logs,
                    _lifetime: lifetime,
                    _task: task,
                },
            );
            cx.notify();
            Ok(json!({"bound":true}))
        })
    })
    .map_err(|_| STALE)?
    .map_err(|_| STALE)?
}

async fn run(
    mut worker: ProjectWorker,
    shell: &WeakEntity<Shell>,
    cx: &mut AsyncWindowContext,
    token: &Arc<()>,
    context: Binding,
    logs: Rc<RefCell<VecDeque<String>>>,
) -> Result<(), String> {
    let mut handles = Handles::default();
    loop {
        tokio::select! {
            request=worker.requests.recv()=>{
                let Some(Invocation{action,tool,arguments,mut reply})=request else {break;};
                let started=std::time::Instant::now();
                let value=tokio::select!{
                    biased;
                    _=reply.closed()=>break,
                    result=context.invoke(shell,cx,token,&mut handles,(&action,tool.as_deref(),arguments))=>result,
                };
                let _=shell.update(cx,|shell,cx|{if context.live(shell,token){shell.record_plugin_metric(&context.record.manifest.id,started.elapsed(),value.is_err());cx.notify();}});
                let _=reply.send(value);
            }
            line=worker.logs.recv()=>{
                let Some(line)=line else {break;};
                let mut logs=logs.borrow_mut();if logs.len()>=64 {logs.pop_front();}logs.push_back(line);
            }
        }
    }
    worker.outcome().await
}

impl Binding {
    fn watch_activity(
        &self,
        stream: &Stream,
        token: &Arc<()>,
        cx: &mut Context<Shell>,
    ) -> Task<()> {
        let generation = stream.generation();
        let capability = stream.capability();
        let binding = self.clone();
        let token = token.clone();
        let executor = cx.background_executor().clone();
        cx.spawn(async move |shell, cx| {
            loop {
                executor.timer(LIFECYCLE_INTERVAL).await;
                let pending = shell.update(cx, |shell, _| {
                    let mut stream = binding.activity(shell, &token, &generation)?;
                    let model = shell
                        .latest_runtime_state()
                        .and_then(|state| state.model_id.clone());
                    Some(stream.has_pending(model))
                });
                match pending {
                    Ok(Some(false)) => continue,
                    Ok(Some(true)) => {}
                    _ => break,
                }
                let record = binding.record.clone();
                let grant = executor
                    .spawn(async move { Store::admit_project_call(&record, capability) })
                    .await;
                let _ = shell.update(cx, |shell, cx| {
                    let Some(mut stream) = binding.activity(shell, &token, &generation) else {
                        return;
                    };
                    if grant.is_err() {
                        shell.plugin_ui.workers.remove(&binding.owner.plugin);
                        cx.notify();
                        return;
                    }
                    // Preserve the bounded batch and overflow count while the channel is full.
                    if let Ok(permit) = binding.events.try_reserve()
                        && let Some(batch) = stream.take_batch(&generation)
                    {
                        permit.send(json!({"type":"hostState","field":"lifecycle","value":batch}));
                    }
                });
            }
        })
    }
    fn activity(
        &self,
        shell: &Shell,
        token: &Arc<()>,
        generation: &Arc<()>,
    ) -> Option<std::cell::RefMut<'_, Stream>> {
        if !self.live(shell, token) {
            return None;
        }
        std::cell::RefMut::filter_map(self.stream.borrow_mut(), |stream| {
            stream
                .as_mut()
                .filter(|s| Arc::ptr_eq(&s.generation(), generation))
        })
        .ok()
    }
}

impl Shell {
    pub(super) fn record_worker_event(
        &self,
        event: Option<Lifecycle>,
        frame: Option<&SessionFrame>,
    ) {
        for worker in self.plugin_ui.workers.values() {
            if worker.activity.is_some()
                && worker.binding.live(self, &worker.token)
                && let Some(stream) = worker.binding.stream.borrow_mut().as_mut()
            {
                stream.push(event, frame);
            }
        }
    }

    pub(in crate::shell) fn worker_action_available(&self, plugin: &str) -> bool {
        self.plugin_ui.workers.get(plugin).is_some_and(|run| {
            run.actions.as_ref().is_some_and(|actions| !actions.busy)
                && run.binding.live(self, &run.token)
        })
    }

    fn worker_action_target(
        &self,
        key: &super::super::Key,
        slot: UiSlot,
        instance: Option<&str>,
    ) -> Option<super::super::Binding> {
        let entry = self.desktop_plugins.entry(key, slot)?;
        let Contribution::Ui {
            scope,
            action: Some(UiAction::RunWorker {}),
            ..
        } = entry.view
        else {
            return None;
        };
        if !slot.is_outlet() || !matches!(scope, UiScope::Project | UiScope::Session) {
            return None;
        }
        let binding = self.plugin_binding(*scope)?;
        (self.display_condition(
            entry.view,
            &binding,
            Some(&super::super::ActionTarget::Outlet {
                instance: instance.map(str::to_owned),
            }),
        ) && self
            .live_item_for(key, &binding, instance)
            .is_none_or(|item| item.visible))
        .then_some(binding)
    }

    pub(in crate::shell) fn dispatch_worker_action(
        &mut self,
        plugin: &str,
        contribution: &str,
        slot: UiSlot,
        instance: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        if !self.worker_action_available(plugin) {
            return;
        }
        let key = super::super::Key {
            plugin: plugin.into(),
            contribution: contribution.into(),
        };
        let Some(target) = self.worker_action_target(&key, slot, instance) else {
            return;
        };
        let Some(run) = self.plugin_ui.workers.get_mut(plugin) else {
            return;
        };
        let Some(actions) = &mut run.actions else {
            return;
        };
        actions.busy = true;
        let generation = actions.generation.clone();
        let token = run.token.clone();
        let binding = run.binding.clone();
        let instance = instance.map(str::to_owned);
        let executor = cx.background_executor().clone();
        cx.notify();
        cx.spawn(async move |shell, cx| {
            let record = binding.record.clone();
            let grant = executor
                .spawn(async move { Store::admit_project_call(&record, RECEIVE_UI_ACTION) })
                .await;
            let current = |shell: &Shell| {
                binding.live(shell, &token)
                    && shell
                        .plugin_ui
                        .workers
                        .get(&key.plugin)
                        .and_then(|run| run.actions.as_ref())
                        .is_some_and(|actions| Arc::ptr_eq(&generation, &actions.generation))
            };
            let _ = shell.update(cx, |shell, cx| {
                if !current(shell) {
                    return;
                }
                if grant.is_err() {
                    shell.plugin_ui.workers.remove(&key.plugin);
                    cx.notify();
                } else if shell
                    .worker_action_target(&key, slot, instance.as_deref())
                    .as_ref()
                    == Some(&target)
                {
                    binding.emit(
                        "uiAction",
                        json!({"action":key.contribution, "slot":slot, "instance":instance}),
                    );
                }
            });
            drop(grant);
            executor.timer(ACTION_INTERVAL).await;
            let _ = shell.update(cx, |shell, cx| {
                if current(shell)
                    && let Some(actions) = shell
                        .plugin_ui
                        .workers
                        .get_mut(&key.plugin)
                        .and_then(|run| run.actions.as_mut())
                {
                    actions.busy = false;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(in crate::shell) fn project_worker_active(&self, id: &str) -> bool {
        self.plugin_ui.workers.contains_key(id)
    }
    pub(in crate::shell) fn toggle_project_worker(
        &mut self,
        id: &str,
        stop: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if stop {
            self.plugin_ui.workers.remove(id);
            cx.notify();
            return;
        }
        let Some(record) = self
            .desktop_plugins
            .archives
            .records()
            .iter()
            .find(|r| r.enabled && r.manifest.id == id)
        else {
            return;
        };
        let Some(node) = self.node.clone().filter(Node::is_local) else {
            return;
        };
        let Some(project) = self
            .project
            .and_then(|i| self.snapshot.projects.get(i))
            .filter(|p| !p.removed)
        else {
            return;
        };
        let owner = ProjectPanel {
            plugin: id.into(),
            digest: record.sha256.clone(),
            revision: self.desktop_plugins.archives.revision,
            project: project.id.clone(),
            root: project.path.clone(),
        };
        let navigation = self.navigation_revision;
        cx.spawn_in(window, async move |shell, cx| {
            if let Err(error) = start(&shell, cx, owner, node, navigation, None).await {
                let _ = shell.update(cx, |shell, cx| {
                    shell.show_workbench_notice(error, std::time::Duration::from_secs(5), cx)
                });
            }
        })
        .detach();
    }
}

#[cfg(all(test, feature = "ui-tests"))]
mod tests;
