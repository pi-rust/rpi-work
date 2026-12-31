//! A handle is meaningful only inside one live panel mount and navigation.
mod hooks;
mod receipts;
use super::{
    AbortOnDrop, InspectorDocument, Shell,
    project::{self, ProjectPanel},
};
use crate::data::{
    Node,
    plugin_sessions::{
        Reply, Request, Target, Topic,
        control::{Lease, Permit},
        models,
        persistent::Access,
        workspaces::Operation as Workspace,
    },
};
use gpui::{AsyncWindowContext, PromptButton, PromptLevel, Task, WeakEntity, Window};
use receipts::{Key, Receipts};
use serde_json::{Value, json};
use std::{collections::HashMap, sync::Arc};
use uuid::Uuid;
use work_host::plugins::background::{
    Client as WorkerClient,
    hooks::{Hook, OBSERVE},
};
use work_host::plugins::{InspectorAdmission, Store};

const LIMIT: usize = 8;
const STALE: &str = "面板、项目或会话已切换，请重新关联。";

#[derive(Default)]
pub(super) struct Handles {
    navigation: Option<u64>,
    bound: Option<Scope>,
    sessions: HashMap<String, Target>,
    streams: HashMap<String, models::Stream>,
    references: HashMap<String, Target>,
    leases: HashMap<String, Arc<Lease>>,
    subscriptions: HashMap<String, Subscription>,
    calls: HashMap<String, ToolCall>,
    receipts: Receipts,
}

struct Subscription {
    handle: String,
    _task: Task<()>,
    done: std::rc::Weak<()>,
}

struct ToolCall {
    handle: String,
    cancel: Option<tokio::sync::oneshot::Sender<()>>,
    _delivery: Task<()>,
    done: std::rc::Weak<()>,
}

#[derive(Clone)]
struct Scope {
    stream: Option<Arc<()>>,
    hooks: Option<WorkerClient>,
    background: Option<super::background::Binding>,
    owner: ProjectPanel,
    node: Node,
    token: Arc<()>,
    navigation: u64,
    changed: tokio::sync::watch::Receiver<()>,
}

impl Scope {
    fn observe_job(&self, shell: &mut Shell, capability: &str, value: &Value) {
        if let Some(id) = &self.stream
            && let Some(stream) = super::lifecycle::panel_stream(shell, &self.token)
            && Arc::ptr_eq(id, &stream.generation())
        {
            stream.observe_jobs(capability, value);
        }
    }
    fn live(&self, shell: &Shell, window: &Window) -> bool {
        let active = if let Some(binding) = &self.background {
            binding.live(shell, &self.token)
        } else {
            shell.live_inspector(&self.token, window)
                && project::binding_for(shell, &self.token)
                    .is_ok_and(|current| current == self.owner)
        };
        active
            && shell.navigation_revision == self.navigation
            && shell
                .node
                .as_ref()
                .is_some_and(|node| node.same_connection(&self.node))
    }

    fn admission(
        &self,
        capability: &str,
    ) -> impl Fn() -> Result<InspectorAdmission, String> + Clone + Send + 'static {
        let owner = self.owner.clone();
        let capability = capability.to_owned();
        let worker = self.background.as_ref().map(|b| b.record.clone());
        let changed = self.changed.clone();
        move || {
            if !matches!(changed.has_changed(), Ok(false)) {
                return Err(STALE.into());
            }
            if let Some(record) = &worker {
                return Store::admit_project_call(record, &capability);
            }
            Store::admit_inspector_call(owner.revision, &owner.plugin, &owner.digest, &capability)
        }
    }

    async fn admit(
        &self,
        cx: &AsyncWindowContext,
        capability: &str,
    ) -> Result<InspectorAdmission, String> {
        let admit = self.admission(capability);
        cx.background_executor().spawn(async move { admit() }).await
    }

    fn deliver_tool(
        self,
        shell: WeakEntity<Shell>,
        cx: &AsyncWindowContext,
        handle: String,
        pending: crate::data::plugin_sessions::tools::Pending,
        receipt: std::rc::Rc<std::cell::OnceCell<Value>>,
    ) -> ToolCall {
        let mut changed = self.changed.clone();
        let alive = std::rc::Rc::new(());
        let done = std::rc::Rc::downgrade(&alive);
        let target = handle.clone();
        let task = cx.spawn(async move |cx| {
            let _alive = alive;
            let mut result = pending.result;
            let value = loop {
                let timer = cx
                    .background_executor()
                    .timer(std::time::Duration::from_secs(1));
                tokio::select! {
                    biased;
                    _ = changed.changed() => return,
                    response = &mut result => break response.unwrap_or_else(|_| {
                        json!({"callId":pending.id,"unknown":true})
                    }),
                    _ = timer => {
                        if self.admit(cx, "desktop.tools.call").await.is_err() { return; }
                    }
                }
            };
            let Ok(value) = self.tool_result(value).await else {
                return;
            };
            let Ok(_grant) = self.admit(cx, "desktop.tools.call").await else {
                return;
            };
            let _ = cx.update(|window, cx| {
                shell.update(cx, |shell, _| {
                    if !self.live(shell, window) {
                        return;
                    }
                    if value["unknown"] != true {
                        let _ = receipt.set(value.clone());
                    }
                    if let Some(binding) = &self.background {
                        binding.emit("toolResult", json!({"handle":target,"result":value}));
                    } else if let Some(mount) = shell
                        .plugin_ui
                        .document_for_mut(&self.token)
                        .and_then(InspectorDocument::interactive)
                        .and_then(|panel| panel.mount.as_ref())
                    {
                        mount.view.event(&json!({
                            "type":"hostState", "field":"toolResult",
                            "value":{"handle":target,"result":value}
                        }));
                    }
                })
            });
        });
        ToolCall {
            handle,
            cancel: Some(pending.cancel),
            _delivery: task,
            done,
        }
    }

    fn project_feed(
        self,
        shell: WeakEntity<Shell>,
        cx: &AsyncWindowContext,
        mut feed: crate::data::plugin_sessions::feed::Feed,
        subscription: String,
    ) -> Subscription {
        let mut changed = self.changed.clone();
        let alive = std::rc::Rc::new(());
        let done = std::rc::Rc::downgrade(&alive);
        let task=cx.spawn(async move|cx|{
            let _alive=alive;
            loop {
                let timer=cx.background_executor().timer(std::time::Duration::from_secs(2));
                let event=tokio::select!{
                    biased;
                    _=changed.changed()=>break,
                    event=feed.receiver.recv()=>Some(event),
                    _=timer=>None,
                };
                let Ok(_grant)=self.admit(cx,feed.grant).await else {break;};
                let end=matches!(event,Some(None));
                let delivered=cx.update(|window,cx|shell.update(cx,|shell,_|{
                    if !self.live(shell,window){return false;}
                    if let Some(binding)=&self.background {
                        return event.is_none_or(|value|binding.emit("projectEvent",json!({"subscription":subscription,"event":value.unwrap_or_else(||json!({"kind":"reset"}))})));
                    }
                    if let Some(Some(value))=&event{self.observe_job(shell,feed.grant,value);}
                    let Some(mount)=shell.plugin_ui.document_for_mut(&self.token).and_then(InspectorDocument::interactive).and_then(|panel|panel.mount.as_ref()) else {return false;};
                    if let Some(value)=event {mount.view.event(&json!({"type":"hostState","field":"projectEvent","value":{"subscription":subscription,"event":value.unwrap_or_else(||json!({"kind":"reset"}))}}));}
                    true
                }));
                if end || !matches!(delivered,Ok(Ok(true))){break;}
            }
        });
        Subscription {
            handle: String::new(),
            _task: task,
            done,
        }
    }

    fn watch(
        self,
        shell: WeakEntity<Shell>,
        cx: &AsyncWindowContext,
        topic: Topic,
        stream: work_client::EventStream,
        subscription: String,
        handle: String,
    ) -> Subscription {
        let mut changed = self.changed.clone();
        let (tx, mut rx) = tokio::sync::mpsc::channel(16);
        let worker = self.node.panel_events(topic, stream, tx);
        let cancel = AbortOnDrop(worker.abort_handle());
        let alive = std::rc::Rc::new(());
        let done = std::rc::Rc::downgrade(&alive);
        let owner = handle.clone();
        let task = cx.spawn(async move |cx| {
            let _alive = alive;
            let _worker = cancel;
            loop {
                let event = tokio::select! {
                    biased;
                    _ = changed.changed() => break,
                    event = rx.recv() => event,
                };
                let terminal = event.is_none();
                if self.hooks.is_some()
                    && let Some(value) = &event
                {
                    self.observe_hook(&handle, value).await;
                }
                let Ok(_grant) = self.admit(cx, topic.grant()).await else {
                    break;
                };
                let delivered = cx.update(|window, cx| {
                    shell.update(cx, |shell, _| {
                        if !self.live(shell, window) {
                            return false;
                        }
                        if let Some(binding)=&self.background {return binding.emit("sessionEvent",json!({"subscription":subscription,"handle":handle,"event":event.unwrap_or_else(||json!({"kind":"reset"}))}));}
                        let Some(mount) = shell
                            .plugin_ui
                            .document_for_mut(&self.token)
                            .and_then(InspectorDocument::interactive)
                            .and_then(|panel| panel.mount.as_ref())
                        else {
                            return false;
                        };
                        let event = event.unwrap_or_else(|| json!({"kind":"reset"}));
                        mount.view.event(
                            &json!({"type":"hostState","field":"sessionEvent","value":{
                                "subscription":subscription,"handle":handle,"event":event
                            }}),
                        );
                        true
                    })
                });
                if terminal || !matches!(delivered, Ok(Ok(true))) {
                    break;
                }
            }
        });
        Subscription {
            handle: owner,
            _task: task,
            done,
        }
    }
}

impl Handles {
    fn release(&mut self, handle: &str) -> Result<Value, String> {
        if self.calls.values().any(|call| call.handle == handle) {
            return Err("仍有未结束的工具调用，请先等待结果或取消调用。".into());
        }
        self.leases.remove(handle);
        self.subscriptions.retain(|_, sub| sub.handle != handle);
        Ok(json!({"released":self.sessions.remove(handle).is_some()}))
    }

    fn enter(&mut self, navigation: u64) {
        if self.navigation != Some(navigation) {
            self.bound = None;
            self.sessions.clear();
            self.streams.clear();
            self.references.clear();
            self.leases.clear();
            self.subscriptions.clear();
            self.calls.clear();
            self.receipts = Receipts::default();
            self.navigation = Some(navigation);
        }
    }

    pub(super) async fn invoke(
        &mut self,
        shell: &WeakEntity<Shell>,
        cx: &mut AsyncWindowContext,
        token: &Arc<()>,
        (capability, action): (&str, &str),
        args: Value,
        navigation: Option<u64>,
    ) -> Result<Value, String> {
        let navigation = navigation.ok_or(STALE)?;
        self.enter(navigation);
        self.calls.retain(|_, call| call.done.upgrade().is_some());
        let mut request = Request::parse(capability, args.clone())?;
        self.streams.retain(|_, stream| stream.live());
        let stream_key = if let Request::Model(op) = &mut request {
            if matches!(op, models::Op::Stream { .. }) && self.streams.len() >= 4 {
                return Err("面板模型流已达上限。".into());
            }
            let key = op.stream().map(str::to_owned);
            if let models::Op::Read { stream, .. } | models::Op::Cancel { stream } = op {
                *stream = self.streams.get(stream).ok_or(STALE)?.id.clone();
            }
            key
        } else {
            None
        };
        if let Request::Unsubscribe { subscription } = &request {
            return Ok(json!({"removed":self.subscriptions.remove(subscription).is_some()}));
        }
        if let Request::Release { handle } = &request {
            return self.release(handle);
        }
        self.subscriptions
            .retain(|_, sub| sub.done.upgrade().is_some());
        if (request.topic().is_some()
            || matches!(
                request,
                Request::JobUpdates { .. } | Request::Files { .. } | Request::Git {}
            ))
            && self.subscriptions.len() >= LIMIT
        {
            return Err("面板订阅已达上限。".into());
        }
        let mut target = request
            .handle()
            .map(|handle| self.sessions.get(handle).cloned().ok_or(STALE))
            .transpose()?;
        if let Request::Attach { reference } | Request::Resume { reference } = &request {
            target = Some(self.references.get(reference).cloned().ok_or(STALE)?);
        }
        if let Request::ReleaseControl { handle } = &request {
            let released = match self.leases.remove(handle) {
                Some(lease) => lease.release().await?,
                None => false,
            };
            return Ok(json!({"released":released}));
        }
        let mut directory = None;
        if self.sessions.len() >= LIMIT
            && matches!(
                request,
                Request::Create { .. }
                    | Request::Workspace(Workspace::Session { .. })
                    | Request::Open {}
                    | Request::Resume { .. }
                    | Request::Attach { .. }
                    | Request::Fork { .. }
            )
        {
            return Err("面板会话已达上限。".into());
        }
        let scope = cx
            .update(|window, cx| {
                shell.update(cx, |shell, cx| -> Result<_, String> {
                    let background = super::background::binding(shell, token);
                    let owner = if let Some(binding) = &background {
                        binding.owner(shell)?
                    } else {
                        project::binding_for(shell, token)?
                    };
                    let hooks = if shell
                        .desktop_plugins
                        .archives
                        .records()
                        .iter()
                        .any(|record| {
                            record.manifest.id == owner.plugin
                                && record.inspector_grants.contains(OBSERVE)
                        }) {
                        Some(
                            cx.try_global::<crate::PluginWorkers>()
                                .ok_or("后台钩子不可用。")?
                                .0
                                .client
                                .clone(),
                        )
                    } else {
                        None
                    };
                    let changed = background.as_ref().map_or_else(
                        || shell.plugin_ui.session_changes(),
                        |binding| binding.changed.clone(),
                    );
                    let scope = Scope {
                        stream: super::lifecycle::panel_stream(shell, token)
                            .map(|s| s.generation()),
                        background,
                        owner,
                        hooks,
                        changed,
                        node: shell.node.clone().ok_or(STALE)?,
                        token: token.clone(),
                        navigation,
                    };
                    if !scope.live(shell, window)
                        || self
                            .bound
                            .as_ref()
                            .is_some_and(|prior| !prior.live(shell, window))
                    {
                        return Err(STALE.into());
                    }
                    if matches!(request, Request::Capabilities { .. }) {
                        let doc = shell.plugin_ui.document_for_mut(token).ok_or(STALE)?;
                        let slot = doc.slot;
                        let panel = doc.interactive().ok_or(STALE)?;
                        directory = Some(
                            panel
                                .actions
                                .iter()
                                .filter(|(_, action)| super::action_in_slot(slot, action))
                                .map(|(id, action)| (id.clone(), json!(action)))
                                .collect::<serde_json::Map<_, _>>(),
                        );
                    }
                    if let Request::ListTools { names, .. } = &mut request {
                        let limits = shell
                            .desktop_plugins
                            .archives
                            .records()
                            .iter()
                            .find(|record| record.manifest.id == scope.owner.plugin)
                            .and_then(|record| record.manifest.limits.as_ref());
                        if scope.background.is_some() {
                            names.extend(
                                limits
                                    .and_then(|l| l.direct_tools.clone())
                                    .ok_or("后台工具清单不可用。")?,
                            );
                        } else {
                            let panel = shell
                                .plugin_ui
                                .document_for_mut(token)
                                .and_then(InspectorDocument::interactive)
                                .ok_or(STALE)?;
                            names.extend(
                                panel
                                    .actions
                                    .iter()
                                    .filter(|(_, a)| {
                                        a.capability == "desktop.tools.call" && a.local_only
                                    })
                                    .filter(|(name, _)| {
                                        limits.is_none_or(|l| {
                                            l.allows("desktop.tools.call", name, &Value::Null)
                                        })
                                    })
                                    .map(|(name, _)| name.clone()),
                            );
                        }
                    }
                    if let Request::CallTool(call) = &mut request {
                        call.name = action.to_owned();
                    }
                    if matches!(request, Request::Open { .. }) {
                        let item = shell
                            .session
                            .and_then(|i| shell.snapshot.sessions.get(i))
                            .filter(|item| item.visible() && item.project_id == scope.owner.project)
                            .ok_or("请先选中本项目的会话。")?;
                        target = Some(Target {
                            ticket: None,
                            id: item.id.clone(),
                            policy: None,
                            workspace: None,
                        });
                    }
                    Ok(scope)
                })
            })
            .map_err(|_| STALE)?
            .map_err(|_| STALE)??;
        // This mount processes actions serially. Resolve retries before
        // confirmation and before counting pending calls against the limit.
        let mut key = None;
        let mut replay = None;
        if let Request::CallTool(call) = &request {
            key = Key::for_call(call);
            if let Some(k) = &key
                && let Some(id) = self.receipts.check(k)?
            {
                replay = Some(id.clone());
                request = Request::ToolStatus {
                    lookup: None,
                    handle: call.handle.clone(),
                    call_id: Some(id),
                    request_id: None,
                };
            } else if self.calls.len() >= LIMIT {
                return Err("面板工具调用已达上限。".into());
            }
        }
        let query = match &mut request {
            Request::ToolStatus {
                call_id,
                request_id,
                handle,
                lookup,
            } => {
                if replay.is_none() {
                    *lookup =
                        self.receipts
                            .recovery(handle, call_id.as_deref(), request_id.as_deref());
                }
                Some((call_id.clone(), request_id.clone()))
            }
            _ => None,
        };
        // Querying results and listing schemas also require the call grant.
        let call_grant = if matches!(
            request,
            Request::ListTools { .. } | Request::ToolStatus { .. }
        ) {
            Some(scope.admit(cx, "desktop.tools.call").await?)
        } else {
            None
        };
        if let Request::CancelTool { handle, call_id } = request {
            let _grant = scope.admit(cx, capability).await?;
            if !matches!(scope.changed.has_changed(), Ok(false)) {
                return Err(STALE.into());
            }
            let requested = self
                .calls
                .get_mut(&call_id)
                .filter(|op| op.handle == handle)
                .and_then(|op| op.cancel.take())
                .is_some_and(|cancel| cancel.send(()).is_ok());
            return Ok(json!({"requested":requested}));
        }
        let acquire = if let Request::Acquire { seconds, .. } = &request {
            Some(*seconds)
        } else {
            None
        };
        let archive = matches!(request, Request::Archive { .. });
        let permit = if Permit::needed(&request) {
            let id = &target.as_ref().ok_or(STALE)?.id;
            if archive
                && self
                    .calls
                    .values()
                    .any(|call| self.sessions.get(&call.handle).is_some_and(|s| s.id == *id))
            {
                return Err("请先等待工具执行结束。".into());
            }
            let handle = request.handle().unwrap_or_default();
            Some(Arc::new(Permit::begin(
                id,
                handle,
                scope.owner.revision,
                self.leases.get(handle),
                acquire.is_some(),
            )?))
        } else {
            None
        };
        if let Some(permit) = permit.as_ref() {
            let bound = target.as_mut().ok_or(STALE)?;
            let project = bound
                .workspace
                .as_ref()
                .map_or(scope.owner.project.as_str(), |w| w.project.as_str());
            bound.ticket = Some(permit.reserve(&scope.node, project).await?);
        }
        scope.before(&mut request, capability, action, args).await?;
        if let Some(review) = request.review(action) {
            let id = target.as_ref().map_or(
                if matches!(request, Request::Workspace(_) | Request::List { .. }) {
                    "项目操作"
                } else {
                    "新会话"
                },
                |target| target.id.as_str(),
            );
            let detail = format!(
                "{} {}\n项目 {}\n会话 {id}\n\n{review}",
                if scope.background.is_some() {
                    "后台插件"
                } else {
                    "插件"
                },
                scope.owner.plugin,
                scope.owner.root
            );
            let answer = cx.prompt(
                PromptLevel::Warning,
                "允许插件操作本机会话？",
                Some(&detail),
                &[PromptButton::ok("允许一次"), PromptButton::cancel("取消")],
            );
            if answer.await != Ok(0) {
                return Err("已取消。".into());
            }
        }
        if let Request::StoreSecret(credential) = &mut request {
            let picker = cx
                .update(|_, cx| {
                    cx.prompt_for_paths(gpui::PathPromptOptions {
                        files: true,
                        directories: false,
                        multiple: false,
                        prompt: Some("选择单行令牌文件".into()),
                    })
                })
                .map_err(|_| STALE)?;
            let Ok(Ok(Some(mut paths))) = picker.await else {
                return Err("已取消凭据导入。".into());
            };
            if paths.len() != 1 {
                return Err("只能选择一个凭据文件。".into());
            }
            credential.file = paths.pop();
        }
        let grant = scope.admit(cx, capability).await?;
        let created = matches!(
            request,
            Request::Create { .. }
                | Request::Workspace(Workspace::Session { .. })
                | Request::Fork { .. }
                | Request::Resume { .. }
                | Request::Archive { .. }
                | Request::Configure { .. }
        );
        let handle = request.handle().map(str::to_owned);
        // Node reads may outlive the initial admission. Check the grant again
        // directly before dispatch, without holding a file lock across RPC.
        let admit = scope.admission(capability);
        let changed = scope.changed.clone();
        let permission = permit.clone();
        let admit_write = move || {
            let permission = permission.clone();
            let changed = changed.clone();
            let admit = admit.clone();
            async move {
                if let Some(permit) = permission.as_ref() {
                    permit.check()?;
                }
                let _guard = tokio::task::spawn_blocking(admit)
                    .await
                    .map_err(|_| STALE)??;
                if !matches!(changed.has_changed(), Ok(false)) {
                    return Err(STALE.into());
                }
                if let Some(permit) = permission.as_ref() {
                    permit.check()?;
                }
                Ok(())
            }
        };
        let job = cx
            .update(|window, cx| {
                shell.update(cx, |shell, cx| {
                    scope.live(shell, window).then(|| {
                        scope.node.panel_session(
                            scope.owner.project.clone(),
                            scope.owner.root.clone(),
                            Access {
                                project_worker: scope
                                    .background
                                    .as_ref()
                                    .map(|binding| binding.record.clone()),
                                changed: scope.changed.clone(),
                                limits: shell
                                    .desktop_plugins
                                    .archives
                                    .records()
                                    .iter()
                                    .find(|r| r.manifest.id == scope.owner.plugin)
                                    .and_then(|r| r.manifest.limits.clone()),
                                revision: scope.owner.revision,
                                plugin: scope.owner.plugin.clone(),
                                digest: scope.owner.digest.clone(),
                                root: scope.owner.root.clone(),
                                project: scope.owner.project.clone(),
                                capability: capability.into(),
                                worker: cx
                                    .try_global::<crate::PluginWorkers>()
                                    .map(|workers| workers.0.client.clone()),
                            },
                            target,
                            request,
                            admit_write,
                        )
                    })
                })
            })
            .map_err(|_| STALE)?
            .map_err(|_| STALE)?
            .ok_or(STALE)?;
        drop(call_grant);
        drop(grant);
        let _cancel = AbortOnDrop(job.abort_handle());
        let mut changed = scope.changed.clone();
        let outcome = tokio::select! {
            biased;
            _ = changed.changed() => return Err(STALE.into()),
            reply = job => reply.map_err(|_| "操作中断，请检查会话状态。")?,
        };
        let mut reply = match outcome {
            Ok(reply) => reply,
            Err(error) => {
                let _ = scope
                    .hook(Hook::AgentError, json!({"action":action}), json!({}))
                    .await;
                return Err(error);
            }
        };
        // Record accepted operations before a delayed grant check can lose
        // the receipt. A dropped delivery leaves an unknown, non-retryable ID.
        let receipt = if let Reply::Tool(pending) = &reply {
            Some(self.receipts.record(
                handle.clone().ok_or(STALE)?,
                pending.id.clone(),
                pending.generation.clone(),
                key,
            ))
        } else {
            None
        };
        if scope.hooks.is_some() {
            match &mut reply {
                Reply::Bound(_) => {
                    let event = if matches!(
                        capability,
                        "desktop.sessions.create"
                            | "desktop.sessions.fork"
                            | "desktop.workspaces.session"
                    ) {
                        Hook::SessionCreated
                    } else {
                        Hook::SessionChanged
                    };
                    let _ = scope.hook(event, json!({"action":action}), json!({})).await;
                }
                Reply::Value(frame)
                    if capability == "desktop.models.read"
                        && frame["delta"].as_str().is_some_and(|s| !s.is_empty()) =>
                {
                    let input = frame["delta"].clone();
                    frame["delta"] = scope
                        .hook(
                            Hook::ModelAfterResponse,
                            input,
                            json!({"done":frame["done"]}),
                        )
                        .await?;
                }
                Reply::ToolStatus(Some(value)) => {
                    *value = scope.tool_result(value.take()).await?;
                }
                _ => {}
            }
        }
        let _delivery = scope.admit(cx, capability).await?;
        let valid = cx.update(|window, cx| {
            shell.update(cx, |shell, cx| {
                if !scope.live(shell, window) {
                    return false;
                }
                if let Reply::Value(value) = &reply {
                    scope.observe_job(shell, capability, value);
                }
                if created {
                    shell.refresh_node_catalog(cx);
                }
                true
            })
        });
        if !matches!(valid, Ok(Ok(true))) {
            return Err(STALE.into());
        }
        if let Some(seconds) = acquire {
            let handle = handle.ok_or(STALE)?;
            let lease = permit.as_ref().ok_or(STALE)?.acquire(
                scope.owner.plugin.clone(),
                handle.clone(),
                seconds,
                scope.changed.clone(),
            )?;
            let Reply::Lease(grant) = reply else {
                return Err(STALE.into());
            };
            lease.attach(grant)?;
            self.leases.insert(handle, lease);
            return Ok(json!({"acquired":true,"seconds":seconds}));
        }
        if archive {
            let id = self
                .sessions
                .get(handle.as_deref().ok_or(STALE)?)
                .ok_or(STALE)?
                .id
                .clone();
            self.references.retain(|_, target| target.id != id);
            let aliases = self
                .sessions
                .iter()
                .filter(|(_, target)| target.id == id)
                .map(|(key, _)| key.clone())
                .collect::<Vec<_>>();
            for alias in aliases {
                self.release(&alias)?;
            }
        }
        if let Some(key) = stream_key
            && let Reply::Value(value) = &reply
            && (value["done"] == true || value["cancelled"] == true)
        {
            self.streams.remove(&key);
        }
        match reply {
            Reply::Lease(_) => Err(STALE.into()),
            Reply::Feed(feed) => {
                let subscription = Uuid::new_v4().to_string();
                self.bound = Some(scope.clone());
                let watch = scope.project_feed(shell.clone(), cx, feed, subscription.clone());
                self.subscriptions.insert(subscription.clone(), watch);
                Ok(json!({"subscription":subscription}))
            }
            Reply::Model(stream) => {
                let id = Uuid::new_v4().to_string();
                self.streams.insert(id.clone(), stream);
                self.bound = Some(scope);
                Ok(json!({"stream":id}))
            }
            Reply::Catalog(entries, next) => {
                self.references.clear();
                self.bound = Some(scope);
                let sessions = entries
                    .into_iter()
                    .map(|mut entry| {
                        let reference = Uuid::new_v4().to_string();
                        entry.metadata["reference"] = json!(reference);
                        self.references.insert(reference, entry.target);
                        entry.metadata
                    })
                    .collect::<Vec<_>>();
                Ok(json!({"sessions":sessions,"nextOffset":next}))
            }
            Reply::Bound(target) => {
                let handle = Uuid::new_v4().to_string();
                self.bound = Some(scope);
                self.sessions.insert(handle.clone(), target);
                Ok(json!({"handle":handle}))
            }
            Reply::Value(value) => match directory {
                Some(actions) => Ok(json!({"protocol":1,"version":env!("CARGO_PKG_VERSION"),
                    "actions":actions,"session":value,"limits":{"handles":LIMIT,"subscriptions":LIMIT,"pendingTools":LIMIT}})),
                None => Ok(value),
            },
            Reply::ToolStatus(recovered) => {
                if let Some(result) = recovered {
                    self.receipts
                        .restore(handle.as_deref().ok_or(STALE)?, result);
                }
                if let Some(id) = replay {
                    return Ok(json!({"callId":id}));
                }
                let (call_id, request_id) = query.ok_or(STALE)?;
                Ok(self.receipts.status(
                    &handle.ok_or(STALE)?,
                    call_id.as_deref(),
                    request_id.as_deref(),
                ))
            }
            Reply::Tool(pending) => {
                let id = pending.id.clone();
                let call = scope.deliver_tool(
                    shell.clone(),
                    cx,
                    handle.ok_or(STALE)?,
                    pending,
                    receipt.ok_or(STALE)?,
                );
                self.calls.insert(id.clone(), call);
                Ok(json!({"callId":id}))
            }
            Reply::Events {
                topic,
                after,
                stream,
            } => {
                let subscription = Uuid::new_v4().to_string();
                let task = scope.watch(
                    shell.clone(),
                    cx,
                    topic,
                    stream,
                    subscription.clone(),
                    handle.ok_or(STALE)?,
                );
                self.subscriptions.insert(subscription.clone(), task);
                Ok(json!({"subscription":subscription,"cursor":after}))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn releasing_a_handle_ends_only_its_own_subscriptions_and_guards_pending_tools() {
        let mut panel = Handles::default();
        let live = std::rc::Rc::new(());
        for key in ["first", "second"] {
            panel.sessions.insert(
                key.into(),
                Target {
                    ticket: None,
                    id: key.into(),
                    policy: None,
                    workspace: None,
                },
            );
            panel.subscriptions.insert(
                key.into(),
                Subscription {
                    handle: key.into(),
                    _task: Task::ready(()),
                    done: std::rc::Rc::downgrade(&live),
                },
            );
        }
        panel.calls.insert(
            "tool".into(),
            ToolCall {
                handle: "first".into(),
                cancel: None,
                _delivery: Task::ready(()),
                done: std::rc::Rc::downgrade(&live),
            },
        );
        assert!(panel.release("first").is_err());
        assert_eq!(panel.subscriptions.len(), 2);
        panel.calls.clear();
        assert_eq!(panel.release("first").unwrap()["released"], true);
        assert_eq!(panel.release("first").unwrap()["released"], false);
        assert!(panel.sessions.contains_key("second"));
        assert!(panel.subscriptions.contains_key("second"));
        assert!(!panel.subscriptions.contains_key("first"));
    }

    #[test]
    fn handles_expire_on_navigation_and_do_not_transfer_between_panels() {
        let mut panel = Handles::default();
        panel.enter(1);
        panel.sessions.insert(
            "one".into(),
            Target {
                ticket: None,
                id: "s".into(),
                policy: None,
                workspace: None,
            },
        );
        panel
            .references
            .insert("r".into(), panel.sessions["one"].clone());
        let (_nav, changed) = tokio::sync::watch::channel(());
        let permit = Permit::begin("s", "one", 1, None, true).unwrap();
        panel.leases.insert(
            "one".into(),
            permit
                .acquire("example".into(), "one".into(), 1, changed)
                .unwrap(),
        );
        drop(permit);
        assert!(Permit::begin("s", "two", 1, None, false).is_err());
        assert!(!Handles::default().sessions.contains_key("one"));
        let receipt = panel
            .receipts
            .record("one".into(), "call".into(), "g".into(), None);
        receipt
            .set(json!({"callId":"call","cancelled":true}))
            .unwrap();
        panel.enter(1);
        assert_eq!(
            panel.receipts.status("one", Some("call"), None)["state"],
            "cancelled"
        );
        assert!(panel.sessions.contains_key("one"));
        panel.enter(2);
        assert!(!panel.sessions.contains_key("one"));
        assert!(panel.references.is_empty());
        assert!(panel.leases.is_empty());
        assert!(Permit::begin("s", "two", 1, None, false).is_ok());
        assert_eq!(
            panel.receipts.status("one", Some("call"), None)["state"],
            "notFound"
        );
    }
}
