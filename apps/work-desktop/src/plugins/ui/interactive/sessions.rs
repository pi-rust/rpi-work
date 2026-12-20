//! A handle is meaningful only inside one live panel mount and navigation.
use super::{
    AbortOnDrop, InspectorDocument, Shell,
    project::{self, ProjectPanel},
};
use crate::data::{
    Node,
    plugin_sessions::{Reply, Request, Target},
};
use gpui::{AsyncWindowContext, PromptButton, PromptLevel, Task, WeakEntity, Window};
use serde_json::{Value, json};
use std::{collections::HashMap, sync::Arc};
use uuid::Uuid;
use work_host::plugins::{InspectorAdmission, Store};

const LIMIT: usize = 8;
const STALE: &str = "面板、项目或会话已切换，请重新关联。";

#[derive(Default)]
pub(super) struct Handles {
    navigation: Option<u64>,
    bound: Option<Scope>,
    sessions: HashMap<String, Target>,
    subscriptions: HashMap<String, Task<()>>,
}

#[derive(Clone)]
struct Scope {
    owner: ProjectPanel,
    node: Node,
    token: Arc<()>,
    navigation: u64,
    changed: tokio::sync::watch::Receiver<()>,
}

impl Scope {
    fn live(&self, shell: &Shell, window: &Window) -> bool {
        shell.live_inspector(&self.token, window)
            && shell.navigation_revision == self.navigation
            && project::binding_for(shell, &self.token).is_ok_and(|current| current == self.owner)
            && shell
                .node
                .as_ref()
                .is_some_and(|node| node.same_connection(&self.node))
    }

    async fn admit(
        &self,
        cx: &AsyncWindowContext,
        capability: &str,
    ) -> Result<InspectorAdmission, String> {
        let owner = self.owner.clone();
        let capability = capability.to_owned();
        cx.background_executor()
            .spawn(async move {
                Store::admit_inspector_call(
                    owner.revision,
                    &owner.plugin,
                    &owner.digest,
                    &capability,
                )
            })
            .await
    }

    fn watch(
        self,
        shell: WeakEntity<Shell>,
        cx: &AsyncWindowContext,
        stream: work_client::EventStream,
        subscription: String,
        handle: String,
    ) -> Task<()> {
        let mut changed = self.changed.clone();
        let (tx, mut rx) = tokio::sync::mpsc::channel(16);
        let worker = self.node.panel_events(stream, tx);
        let cancel = AbortOnDrop(worker.abort_handle());
        cx.spawn(async move |cx| {
            let _worker = cancel;
            loop {
                let event = tokio::select! {
                    biased;
                    _ = changed.changed() => break,
                    event = rx.recv() => event,
                };
                let terminal = event.is_none();
                let Ok(_grant) = self.admit(cx, "desktop.events.subscribe").await else {
                    break;
                };
                let delivered = cx.update(|window, cx| {
                    shell.update(cx, |shell, _| {
                        if !self.live(shell, window) {
                            return false;
                        }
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
        })
    }
}

impl Handles {
    fn enter(&mut self, navigation: u64) {
        if self.navigation != Some(navigation) {
            self.bound = None;
            self.sessions.clear();
            self.subscriptions.clear();
            self.navigation = Some(navigation);
        }
    }

    pub(super) async fn invoke(
        &mut self,
        shell: &WeakEntity<Shell>,
        cx: &mut AsyncWindowContext,
        token: &Arc<()>,
        capability: &str,
        args: Value,
        navigation: Option<u64>,
    ) -> Result<Value, String> {
        let navigation = navigation.ok_or(STALE)?;
        self.enter(navigation);
        let request = Request::parse(capability, args)?;
        if let Request::Unsubscribe { subscription } = &request {
            return Ok(json!({"removed":self.subscriptions.remove(subscription).is_some()}));
        }
        if matches!(request, Request::Subscribe { .. }) && self.subscriptions.len() >= LIMIT {
            return Err("面板订阅已达上限。".into());
        }
        let mut target = request
            .handle()
            .map(|handle| self.sessions.get(handle).cloned().ok_or(STALE))
            .transpose()?;
        if target.is_none() && self.sessions.len() >= LIMIT {
            return Err("面板会话已达上限。".into());
        }
        let scope = cx
            .update(|window, cx| {
                shell.update(cx, |shell, _| -> Result<_, String> {
                    let scope = Scope {
                        owner: project::binding_for(shell, token)?,
                        changed: shell.plugin_ui.session_changes(),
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
                    if matches!(request, Request::Open { .. }) {
                        let item = shell
                            .session
                            .and_then(|i| shell.snapshot.sessions.get(i))
                            .filter(|item| item.visible() && item.project_id == scope.owner.project)
                            .ok_or("请先选中本项目的会话。")?;
                        target = Some(Target {
                            id: item.id.clone(),
                            policy: None,
                        });
                    }
                    Ok(scope)
                })
            })
            .map_err(|_| STALE)?
            .map_err(|_| STALE)??;
        if let Some(review) = request.review() {
            let id = target
                .as_ref()
                .map_or("新会话", |target| target.id.as_str());
            let detail = format!(
                "插件 {}\n项目 {}\n会话 {id}\n\n{review}",
                scope.owner.plugin, scope.owner.root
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
        let grant = scope.admit(cx, capability).await?;
        let created = matches!(request, Request::Create { .. });
        let handle = request.handle().map(str::to_owned);
        // Node reads may outlive the initial admission. Check the grant again
        // directly before dispatch, without holding a file lock across RPC.
        let owner = scope.owner.clone();
        let changed = scope.changed.clone();
        let action = capability.to_owned();
        let admit_write = async move {
            let _guard = tokio::task::spawn_blocking(move || {
                Store::admit_inspector_call(owner.revision, &owner.plugin, &owner.digest, &action)
            })
            .await
            .map_err(|_| STALE)??;
            if !matches!(changed.has_changed(), Ok(false)) {
                return Err(STALE.into());
            }
            Ok(())
        };
        let job = cx
            .update(|window, cx| {
                shell.update(cx, |shell, _| {
                    scope.live(shell, window).then(|| {
                        scope.node.panel_session(
                            scope.owner.project.clone(),
                            scope.owner.root.clone(),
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
        drop(grant);
        let _cancel = AbortOnDrop(job.abort_handle());
        let mut changed = scope.changed.clone();
        let reply = tokio::select! {
            biased;
            _ = changed.changed() => return Err(STALE.into()),
            reply = job => reply.map_err(|_| "操作中断，请检查会话状态。")??,
        };
        let _delivery = scope.admit(cx, capability).await?;
        let valid = cx.update(|window, cx| {
            shell.update(cx, |shell, cx| {
                if !scope.live(shell, window) {
                    return false;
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
        match reply {
            Reply::Bound(target) => {
                let handle = Uuid::new_v4().to_string();
                self.bound = Some(scope);
                self.sessions.insert(handle.clone(), target);
                Ok(json!({"handle":handle}))
            }
            Reply::Value(value) => Ok(value),
            Reply::Events { after, stream } => {
                let subscription = Uuid::new_v4().to_string();
                let task = scope.watch(
                    shell.clone(),
                    cx,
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
    fn handles_expire_on_navigation_and_do_not_transfer_between_panels() {
        let mut panel = Handles::default();
        panel.enter(1);
        panel.sessions.insert(
            "one".into(),
            Target {
                id: "s".into(),
                policy: None,
            },
        );
        assert!(!Handles::default().sessions.contains_key("one"));
        panel.enter(1);
        assert!(panel.sessions.contains_key("one"));
        panel.enter(2);
        assert!(!panel.sessions.contains_key("one"));
    }
}
