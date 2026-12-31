//! Resolve each inbox ticket against its own local connection. A selection
//! grants UI access only while foreground. Background reads never move focus.
use super::{Action, Reply, Request, Shell, Workbench};
use crate::{data::Node, shell::resource_settings::ResourceTab};
use gpui::{App, AppContext, Context, Entity, EntityId, Window};
use serde_json::json;
use std::rc::Rc;
use work_core::api::SessionSummary;

pub(super) const OFFLINE: &str = "The calling local node is unavailable or reconnecting";
pub(super) const FOREGROUND: &str = "This action requires the calling conversation in the active local column. Select its tab or column first";
const CLOSED: &str =
    "The calling conversation is closed, archived or unavailable in this local workbench";
const CHANGED: &str = "The calling conversation, project or local connection changed";

impl Action {
    fn background_read(self) -> bool {
        self.read_capability().is_some()
            || matches!(
                self,
                Self::FileResolve
                    | Self::Capabilities
                    | Self::SessionInfo
                    | Self::Sessions
                    | Self::Resources
                    | Self::PluginPanels
                    | Self::PluginTools
            )
    }
}

fn target(
    owner: &Entity<Shell>,
    request: &Request,
    window: &Window,
    cx: &App,
) -> Result<(Entity<Shell>, bool), String> {
    let workbench = Workbench::from_window(window, cx).ok_or(OFFLINE)?;
    let workbench = workbench.read(cx);
    let active = workbench.active();
    let host = owner.read(cx);
    if !host.is_local_workbench() || host.local_node_unavailable() {
        return Err(OFFLINE.into());
    }
    let action = Action::resolve(
        &request.action,
        &active.read(cx).preferences.disabled_desktop_actions,
    )?;
    let selected = |view: &Entity<Shell>| {
        let shell = view.read(cx);
        shell
            .session
            .and_then(|i| shell.snapshot.sessions.get(i))
            .is_some_and(|s| s.id == request.session)
    };
    if Workbench::same_node(&active, owner, cx) && selected(&active) {
        return Ok((active, true));
    }
    let view = workbench
        .all_views()
        .filter(|v| Workbench::same_node(v, owner, cx))
        .filter(|v| v.read(cx).session_tabs.reader(&request.session).is_some())
        .max_by_key(|v| {
            (
                selected(v),
                v.read(cx).session_tabs.contains(&request.session),
            )
        })
        .ok_or(CLOSED)?;
    if !action.background_read() {
        return Err(FOREGROUND.into());
    }
    Ok((view.clone(), false))
}

pub(super) fn route(
    owner: &Entity<Shell>,
    request: Request,
    respond: impl FnOnce(Reply) + Send + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let (view, foreground) = match target(owner, &request, window, cx) {
        Ok(view) => view,
        Err(error) => return respond(Err(error)),
    };
    view.update(cx, |shell, cx| {
        if foreground {
            shell.dispatch_workbench_request(request, None, respond, window, cx);
        } else {
            shell.background_request(request, respond, window, cx);
        }
    });
}

/// The token is retired on explicit close, host replacement or the end of
/// an off-tab run. Reopening the same ID cannot revalidate a pending reply.
pub(super) struct Caller {
    node: Node,
    view: EntityId,
    token: Rc<()>,
    session: usize,
    project: usize,
    project_id: String,
    root: String,
}

impl Caller {
    pub(super) fn capture(shell: &Shell, id: &str, view: EntityId) -> Result<Self, String> {
        let node = shell
            .node
            .as_ref()
            .filter(|n| n.is_local())
            .ok_or(OFFLINE)?;
        let token = shell.session_tabs.reader(id).ok_or(CLOSED)?;
        let session = shell
            .snapshot
            .sessions
            .iter()
            .position(|s| s.id == id && s.visible())
            .ok_or(CLOSED)?;
        let (project, item) = shell
            .snapshot
            .registered_projects()
            .find(|(_, p)| p.id == shell.snapshot.sessions[session].project_id)
            .ok_or(CHANGED)?;
        Ok(Self {
            node: node.clone(),
            view,
            token: token.clone(),
            session,
            project,
            project_id: item.id.clone(),
            root: item.path.clone(),
        })
    }

    pub(super) fn check(
        &self,
        shell: &Shell,
        request: &Request,
        window: &Window,
        cx: &App,
    ) -> Result<Action, String> {
        let action = shell.validated_action(request)?;
        if !action.background_read() {
            return Err(FOREGROUND.into());
        }
        self.check_binding(shell, request, window, cx)?;
        Ok(action)
    }

    // Pin delayed UI replies to the original reader even if a tab with the
    // same session ID was closed and reopened before the next poll.
    pub(super) fn check_foreground(
        &self,
        shell: &Shell,
        request: &Request,
        window: &Window,
        cx: &App,
    ) -> Result<(), String> {
        if !Workbench::shows(self.view, window, cx) || shell.project != Some(self.project) {
            return Err(FOREGROUND.into());
        }
        shell.validated_request(request)?;
        self.check_binding(shell, request, window, cx)
    }

    fn check_binding(
        &self,
        shell: &Shell,
        request: &Request,
        window: &Window,
        cx: &App,
    ) -> Result<(), String> {
        let workbench = Workbench::from_window(window, cx).ok_or(OFFLINE)?;
        let workbench = workbench.read(cx);
        if !workbench
            .all_views()
            .any(|view| view.entity_id() == self.view)
            || !shell
                .node
                .as_ref()
                .is_some_and(|n| n.same_connection(&self.node))
            || !shell
                .snapshot
                .projects
                .get(self.project)
                .is_some_and(|p| !p.removed && p.id == self.project_id && p.path == self.root)
        {
            return Err(CHANGED.into());
        }
        let active = workbench.active();
        if active.entity_id() != self.view {
            Action::resolve(
                &request.action,
                &active.read(cx).preferences.disabled_desktop_actions,
            )?;
        }
        if !shell
            .session_tabs
            .reader(&request.session)
            .is_some_and(|token| Rc::ptr_eq(token, &self.token))
            || shell.closing_agent.as_ref() == Some(&request.session)
            || !shell.snapshot.sessions.get(self.session).is_some_and(|s| {
                s.visible() && s.id == request.session && s.project_id == self.project_id
            })
        {
            return Err(CLOSED.into());
        }
        Ok(())
    }

    fn verify(&self, shell: &Shell, request: &Request, row: &SessionSummary) -> Result<(), String> {
        if row.session_id != request.session
            || row.project_id.as_deref() != Some(&self.project_id)
            || row.archived
        {
            return Err(CHANGED.into());
        }
        // Only an existing host can be the caller. Never wake an offline
        // conversation to satisfy a request from a retired agent.
        match row.status.as_str() {
            "running" | "awaiting_input" | "waiting_for_input" => Ok(()),
            "ready" | "idle"
                if shell.session == Some(self.session)
                    || shell.session_tabs.contains(&request.session) =>
            {
                Ok(())
            }
            _ => Err(CLOSED.into()),
        }
    }
}

impl Shell {
    fn background_request(
        &mut self,
        request: Request,
        respond: impl FnOnce(Reply) + Send + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let caller = match Caller::capture(self, &request.session, cx.entity_id()) {
            Ok(caller) => caller,
            Err(error) => return respond(Err(error)),
        };
        if let Err(error) = caller.check(self, &request, window, cx) {
            return respond(Err(error));
        }
        let read = caller.node.read_session_status(request.session.clone());
        cx.spawn_in(window, async move |this, cx| {
            let _cancel = crate::data::AbortRead(read.abort_handle());
            let Ok(Ok(row)) = read.await else {
                return respond(Err(
                    "The local node could not verify the calling conversation".into(),
                ));
            };
            let mut reply = Some(respond);
            let _ = this.update_in(cx, |shell, window, cx| {
                let Some(respond) = reply.take() else { return };
                let checked = caller
                    .check(shell, &request, window, cx)
                    .and_then(|action| {
                        caller.verify(shell, &request, &row)?;
                        Ok(action)
                    });
                let action = match checked {
                    Ok(action) => action,
                    Err(error) => return respond(Err(error)),
                };
                if let Some(query) = action.project_query(&request.arguments) {
                    return shell.dispatch_project_query(
                        caller.session,
                        request,
                        query,
                        respond,
                        window,
                        cx,
                    );
                }
                let value = match action {
                    Action::Capabilities => shell.background_capabilities(window, cx),
                    Action::SessionInfo => shell.desktop_session_info(caller.session),
                    Action::Sessions => shell.desktop_sessions(Some(&caller.project_id)),
                    Action::PluginPanels => {
                        shell.desktop_plugin_panels_for(Some(caller.project), Some(caller.session))
                    }
                    Action::PluginTools => {
                        return shell.dispatch_plugin_tool(
                            request,
                            action,
                            Some(caller),
                            respond,
                            window,
                            cx,
                        );
                    }
                    Action::Resources => {
                        return shell.background_resources(caller, request, respond, window, cx);
                    }
                    _ => return respond(Err(FOREGROUND.into())),
                };
                respond(Ok(value));
            });
            if let Some(respond) = reply {
                respond(Err(CLOSED.into()));
            }
        })
        .detach();
    }

    fn background_capabilities(&self, window: &Window, cx: &Context<Self>) -> serde_json::Value {
        let mut disabled = self.preferences.disabled_desktop_actions.clone();
        if let Some(active) = Workbench::from_window(window, cx).map(|w| w.read(cx).active())
            && active.entity_id() != cx.entity_id()
        {
            disabled.extend(
                active
                    .read(cx)
                    .preferences
                    .disabled_desktop_actions
                    .iter()
                    .cloned(),
            );
        }
        disabled.extend(
            Action::ALL
                .iter()
                .filter(|a| !a.background_read())
                .map(|a| a.id().to_owned()),
        );
        json!({"actions":Action::catalog(&disabled),"commands":[],"settings":[],"background":true})
    }

    fn background_resources(
        &self,
        caller: Caller,
        request: Request,
        respond: impl FnOnce(Reply) + Send + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tab = match request.arguments["kind"].as_str().unwrap_or("extension") {
            "plugin" => return respond(Ok(self.desktop_installed_plugins())),
            "extension" => ResourceTab::Extensions,
            "package" => ResourceTab::Packages,
            "skill" => ResourceTab::Skills,
            _ => return respond(Err("Unknown resource kind".into())),
        };
        let job = caller
            .node
            .read_native_catalog(Some(caller.project_id.clone()));
        cx.spawn_in(window, async move |this, cx| {
            let _cancel = crate::data::AbortRead(job.abort_handle());
            let result = job.await;
            let reply = this
                .update_in(cx, |shell, window, cx| {
                    caller.check(shell, &request, window, cx)?;
                    let catalog = result
                        .ok()
                        .and_then(Result::ok)
                        .ok_or("Could not read resource catalog")?;
                    Ok(Self::desktop_catalog_rows(&catalog, tab))
                })
                .unwrap_or_else(|_| Err(CLOSED.into()));
            cx.background_spawn(async move { respond(reply) }).await;
        })
        .detach();
    }
}

#[cfg(all(test, feature = "ui-tests"))]
#[path = "caller_tests.rs"]
mod tests;
