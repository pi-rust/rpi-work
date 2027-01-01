//! Each mounted panel has a separate token, archive revision and navigation binding.
use std::{collections::BTreeMap, sync::Arc, time::Duration};

#[cfg(feature = "agent-flow-preview")]
mod agent_flow;
pub(super) mod background;
mod completions;
mod controls;
pub(super) mod lifecycle;
mod project;
mod scoped_data;
#[cfg(all(test, target_os = "macos"))]
pub(super) use scoped_data::mock_cipher;

#[cfg(target_os = "macos")]
pub(super) use scoped_data::DesktopCipher;
mod sessions;
mod state;
use state::{StateField, Subscription};

use gpui::{AnyElement, Bounds, Context, Pixels, Task, Window, canvas, div, prelude::*};
use serde::Deserialize;
use serde_json::{Value, json};
use work_core::api::usage::{UsageBatchQuery, UsageEntriesQuery};
use work_host::plugins::InspectorAdmission;
use work_plugin_api::InspectorAction;
use work_viewmodel::conversation::markdown::MarkdownView;

use super::{Document, InspectorDocument, Overlay, Shell, Surface, UiSlot};
use crate::shell::desktop_plugins::{Store, panel_native::View};

pub(super) const LOCAL_USAGE_NODE: &str = "rpi-work://local";
const READ_SESSION_TRACE: &str = "desktop.readSessionTrace";
const READ_LANGFUSE_TRACE: &str = "desktop.readLangfuseTrace";

pub(super) enum Loaded {
    Static(MarkdownView),
    Interactive {
        html: String,
        actions: BTreeMap<String, InspectorAction>,
        sha256: String,
    },
}

impl From<Loaded> for Document {
    fn from(loaded: Loaded) -> Self {
        match loaded {
            Loaded::Static(view) => Self::Static(view),
            Loaded::Interactive {
                html,
                actions,
                sha256,
            } => Self::Interactive(Box::new(Panel {
                html,
                actions,
                sha256,
                mount: None,
                panel_storage: Default::default(),
                error: None,
            })),
        }
    }
}

pub(super) struct Panel {
    html: String,
    actions: BTreeMap<String, InspectorAction>,
    sha256: String,
    mount: Option<Mount>,
    panel_storage: work_host::plugins::PanelStorage,
    pub(super) error: Option<String>,
}

impl Panel {
    pub(super) fn workspace_entry(&self) -> Option<&str> {
        self.actions
            .values()
            .any(|a| a.capability == work_plugin_api::LAUNCH_WORKSPACE)
            .then_some(&self.html)
    }
    pub(super) fn uses_browser_tab(&self) -> bool {
        self.error.is_none()
            && self
                .actions
                .values()
                .any(|a| work_plugin_api::BROWSER_OPERATIONS.contains(&a.capability.as_str()))
    }
}

struct Mount {
    view: View,
    _requests: Task<()>,
    _watch: Task<()>,
    _state: Task<()>,
    rpidive_watch: Option<Task<()>>,
    history_watch: BTreeMap<std::path::PathBuf, Task<()>>,
    subscriptions: BTreeMap<StateField, Subscription>,
    lifecycle: Option<lifecycle::Stream>,
    completions: completions::Registration,
    controls: Option<controls::Registration>,
    last_notice: Option<std::time::Instant>,
    theme: PanelTheme,
}

#[derive(PartialEq, Eq)]
struct PanelTheme {
    locale: &'static str,
    id: String,
    dark: bool,
    colors: [u32; 9],
}

impl PanelTheme {
    fn current(shell: &Shell) -> Self {
        let palette = shell.palette;
        Self {
            locale: shell.tr("zh-CN", "en"),
            id: shell.preferences.theme_definition().id.clone(),
            dark: shell.dark,
            colors: [
                palette.bg,
                palette.subtle,
                palette.text,
                palette.muted,
                palette.line,
                palette.keyword,
                palette.danger,
                palette.success,
                palette.warning,
            ]
            .map(|color| u32::from(gpui::Rgba::from(color))),
        }
    }

    fn message(&self) -> Value {
        let values = [
            "--bg", "--card", "--fg", "--muted", "--line", "--accent", "--red", "--green", "--gold",
        ]
        .into_iter()
        .zip(self.colors.map(|color| format!("#{color:08x}")))
        .map(|(key, color)| (key.into(), Value::String(color)))
        .collect::<serde_json::Map<String, Value>>();
        json!({"id": self.id, "locale":self.locale, "mode": if self.dark { "dark" } else { "light" }, "values": values})
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    id: String,
    action: String,
    arguments: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Draft {
    text: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EmptyArguments {}

struct AbortOnDrop(tokio::task::AbortHandle);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl InspectorDocument {
    fn interactive(&mut self) -> Option<&mut Panel> {
        match self.result.as_mut()? {
            Ok(Some(Document::Interactive(panel))) => Some(panel),
            _ => None,
        }
    }

    pub(super) fn sync_mount(&mut self, active: bool) {
        if !active {
            self.slash = None;
            self.invocation = None;
            self.publication.suspend();
        }
        if let Some(panel) = self.interactive()
            && (!active || panel.error.is_some())
        {
            panel.mount = None;
        }
    }
}

impl Shell {
    pub(super) fn interactive_plugin_panel(
        &self,
        document: &InspectorDocument,
        cx: &Context<Self>,
    ) -> AnyElement {
        let request = document.request.clone();
        let shell = cx.weak_entity();
        div()
            .id(match document.slot {
                UiSlot::FloatingPanel => "plugin-interactive-floating",
                UiSlot::CenterTabs => "plugin-interactive-center",
                UiSlot::BottomPanels => "plugin-interactive-bottom",
                UiSlot::EditorTabs => "plugin-interactive-editor",
                UiSlot::SidebarTabs => "plugin-interactive-sidebar",
                _ => "plugin-interactive-inspector",
            })
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .w_full()
            .p_2()
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, cx| {
                        window.defer(cx, move |window, cx| {
                            let _ = shell.update(cx, |shell, cx| {
                                shell.mount_plugin_panel(&request, bounds, window, cx);
                            });
                        });
                    },
                )
                .flex_1()
                .min_h_0()
                .w_full(),
            )
            .into_any_element()
    }

    pub(in crate::shell) fn plugin_panel_visible(&self, slot: UiSlot, window: &Window) -> bool {
        let width = f32::from(window.viewport_size().width);
        if slot == UiSlot::FloatingPanel {
            return self.floating_visible() && self.plugin_panel_window_active(window);
        }
        let visible = match slot {
            UiSlot::SidebarTabs => {
                (self.sidebar_plugin_width(width) > 0. && self.layout.overlay.is_none())
                    || (self.sidebar_plugin_uses_drawer(width)
                        && self.layout.overlay == Some(Overlay::PluginSidebar))
            }
            UiSlot::InspectorTabs if self.inspector_uses_drawer(width) => {
                self.layout.overlay == Some(Overlay::Inspector)
            }
            UiSlot::InspectorTabs => self.desktop_inspector_open(),
            UiSlot::EditorTabs => {
                self.plugin_ui.inspector.is_none()
                    && self.files.tab == crate::shell::project_files::Tab::Files
                    && (if self.inspector_uses_drawer(width) {
                        self.layout.overlay == Some(Overlay::Inspector)
                    } else {
                        self.desktop_inspector_open()
                    })
            }
            UiSlot::CenterTabs | UiSlot::BottomPanels => {
                self.plugin_ui.dock_displayed(slot)
                    && !self.layout.inspector_fullscreen
                    && self.layout.overlay.is_none()
            }
            _ => false,
        };
        visible
            && !self.layout.immersive
            && self.browser_surface_available()
            && self.plugin_panel_window_active(window)
    }

    pub(crate) fn plugin_panel_window_active(&self, window: &Window) -> bool {
        #[cfg(target_os = "linux")]
        {
            window.is_window_active() || self.focused_native_panel().is_some()
        }
        #[cfg(not(target_os = "linux"))]
        {
            window.is_window_active()
        }
    }

    #[cfg(any(target_os = "linux", target_os = "windows"))]
    fn focused_native_panel(&self) -> Option<&View> {
        UiSlot::PANELS.iter().copied().find_map(|slot| {
            let Ok(Some(Document::Interactive(panel))) =
                self.plugin_ui.document(slot)?.result.as_ref()?
            else {
                return None;
            };
            let view = &panel.mount.as_ref()?.view;
            (panel.error.is_none() && view.has_native_focus()).then_some(view)
        })
    }

    #[cfg(any(target_os = "linux", target_os = "windows"))]
    pub(in crate::shell) fn focus_workbench_from_plugin_panel(&self) {
        if let Some(view) = self.focused_native_panel() {
            view.focus_workbench();
        }
    }

    pub(in crate::shell) fn live_inspector(&self, request: &Arc<()>, window: &Window) -> bool {
        self.plugin_ui
            .document_for(request)
            .is_some_and(|document| {
                self.plugin_panel_visible(document.slot, window)
                    && (document.surface.binding.follows_session()
                        || document.navigation == self.navigation_revision)
                    && document.revision == self.desktop_plugins.archives.revision
                    && self.plugin_ui.surface(document.slot) == Some(&document.surface)
                    && self
                        .plugin_surface(&document.surface, document.slot)
                        .is_some()
            })
    }

    fn mount_plugin_panel(
        &mut self,
        token: &Arc<()>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        #[cfg(all(test, feature = "ui-tests"))]
        if self.plugin_ui.headless_panel_port {
            return;
        }
        if !self.live_inspector(token, window) {
            return;
        }
        if bounds.size.width <= gpui::px(0.) || bounds.size.height <= gpui::px(0.) {
            if let Some(doc) = self.plugin_ui.document_for_mut(token) {
                doc.sync_mount(false);
            }
            return;
        }
        #[cfg(target_os = "linux")]
        self.ensure_gtk_events(cx);
        let theme = PanelTheme::current(self);
        let Some(document) = self.plugin_ui.document_for_mut(token) else {
            return;
        };
        let surface = document.surface.clone();
        let surface_slot = document.slot;
        let revision = document.revision;
        let Some(panel) = document.interactive() else {
            return;
        };
        if panel.error.is_some() || panel.workspace_entry().is_some() {
            return;
        }
        if let Some(mount) = &mut panel.mount {
            mount.view.mount(window, bounds);
            if mount.theme != theme {
                mount.view.set_theme(&theme.message());
                mount.theme = theme;
            }
            return;
        }
        let (tx, mut incoming) = tokio::sync::mpsc::channel::<String>(9);
        let view = match View::new(window, &panel.html, move |message| {
            let _ = tx.try_send(message);
        }) {
            Ok(view) => view,
            Err(error) => {
                panel.error = Some(error);
                cx.notify();
                return;
            }
        };
        view.set_theme(&theme.message());
        view.mount(window, bounds);

        let background = cx.background_executor().clone();
        let sha256 = panel.sha256.clone();
        let token_for_calls = token.clone();
        let watched_revision = revision;
        let watch_plugin = surface.key.plugin.clone();
        let watched_grants = self
            .desktop_plugins
            .archives
            .records()
            .iter()
            .find(|r| r.manifest.id == watch_plugin)
            .map(|r| r.inspector_grants.clone());
        let token_for_watch = token.clone();
        let watch_background = background.clone();
        let watch = cx.spawn(async move |this, cx| {
            loop {
                watch_background.timer(Duration::from_secs(1)).await;
                let checking = watch_plugin.clone();
                let observed = watch_background
                    .spawn(async move {
                        let store = work_host::plugins::Store::load()?;
                        if let Some(record) =
                            store.records().iter().find(|r| r.manifest.id == checking)
                        {
                            work_host::plugins::policy::inspect(record)?;
                        }
                        Ok::<_, String>(store.desktop_snapshot())
                    })
                    .await;
                let Ok(keep_watching) = this.update(cx, |shell, cx| match observed {
                    Ok(store) if store.revision == watched_revision => {
                        if store
                            .records()
                            .iter()
                            .find(|r| r.manifest.id == watch_plugin)
                            .map(|r| &r.inspector_grants)
                            == watched_grants.as_ref()
                        {
                            return true;
                        }
                        if store.revision == shell.desktop_plugins.archives.revision {
                            cx.set_global(Store(store));
                        }
                        if shell.plugin_ui.document_for(&token_for_watch).is_some() {
                            *shell.plugin_ui.document_mut(surface_slot) = None;
                        }
                        cx.notify();
                        false
                    }
                    Ok(store) if store.revision > shell.desktop_plugins.archives.revision => {
                        cx.set_global(Store(store));
                        false
                    }
                    _ => {
                        if let Some(panel) = shell
                            .plugin_ui
                            .document_for_mut(&token_for_watch)
                            .and_then(InspectorDocument::interactive)
                        {
                            panel.error = Some("The plugin registration is unavailable".into());
                            cx.notify();
                        }
                        false
                    }
                }) else {
                    break;
                };
                if !keep_watching {
                    break;
                }
            }
        });
        let state = state::watch(
            cx,
            window,
            token.clone(),
            revision,
            surface.key.plugin.clone(),
            sha256.clone(),
        );
        let requests = cx.spawn_in(window, async move |this, cx| {
            let mut trace_cursor = None;
            let mut sessions = sessions::Handles::default();
            while let Some(message) = incoming.recv().await {
                if message.is_empty() {
                    let _ = this.update(cx, |shell, cx| {
                        shell.fail_plugin_panel(&token_for_calls, cx)
                    });
                    break;
                }
                let Ok(request) = serde_json::from_str::<Request>(&message) else {
                    continue;
                };
                let admitted_action = cx
                    .update(|window, cx| {
                        this.update(cx, |shell, _| {
                            shell.panel_action(&token_for_calls, &request, window)
                        })
                    })
                    .ok()
                    .and_then(Result::ok)
                    .flatten();
                let trace = admitted_action.as_ref().and_then(|(action,_)| {
                    this.update(cx,|shell,_|shell.begin_permission_trace(&surface.key.plugin,&action.capability)).ok().flatten()
                });
                let mut navigation = admitted_action.as_ref().and_then(|(_, navigation)| *navigation);
                let action = admitted_action.map(|(action, _)| action);
                let trace_read = action.as_ref().is_some_and(|action| action.capability == READ_SESSION_TRACE);
                let result = if let Some(action) = action.as_ref() {
                    let id = surface.key.plugin.clone();
                    let digest = sha256.clone();
                    let capability = action.capability.clone();
                    let authorized = background
                        .spawn(async move {
                            work_host::plugins::Store::admit_inspector_call(
                                revision,
                                &id,
                                &digest,
                                &capability,
                            )
                        })
                        .await;
                    match authorized {
                        Ok(_) if trace_read && !valid_trace_cursor(&request.arguments, trace_cursor.as_ref()) => {
                            Err("The session trace cursor expired. Refresh the trace.".into())
                        }
                        Ok(admission) if work_core::components::SCOPED_DATA_OPERATIONS.contains(&action.capability.as_str()) || work_core::components::workflow::OPERATIONS.contains(&action.capability.as_str())=>{
                            drop(admission);
                            scoped_data::invoke(&this,cx,&token_for_calls,&action.capability,request.arguments,navigation).await
                        }
                        Ok(admission) if work_plugin_api::PROJECT_WORKER_CONTROLS.contains(&action.capability.as_str()) => {
                            drop(admission);
                            background::manage(&this,cx,&token_for_calls,&action.capability,request.arguments,navigation).await
                        }
                        Ok(admission) if work_plugin_api::SESSION_OPERATIONS.contains(&action.capability.as_str()) => {
                            drop(admission);
                            sessions.invoke(&this, cx, &token_for_calls, (&action.capability, &request.action), request.arguments, navigation).await
                        }
                        Ok(admission) if work_plugin_api::PROJECT_OPERATIONS.contains(&action.capability.as_str()) => {
                            drop(admission);
                            project::invoke_operation(&this, cx, &token_for_calls, &action.capability, request.arguments, navigation).await
                        }
                        Ok(admission) if action.capability == "desktop.openProjectSession" => {
                            drop(admission);
                            project::confirm(&this,cx,&token_for_calls,request.arguments,navigation).await.map(|(value,selected_revision)|{
                                // Selecting the approved conversation advances navigation by design.
                                navigation=Some(selected_revision);
                                value
                            })
                        }
                        #[cfg(feature="agent-flow-preview")]
                        Ok(admission) if matches!(action.capability.as_str(), "desktop.startAgentFlow" | "desktop.controlAgentFlow") => {
                            drop(admission);
                            agent_flow::confirm(&this, cx, &token_for_calls, &action.capability, request.arguments, navigation).await
                        }
                        Ok(admission) => {
                            invoke(
                                &this,
                                cx,
                                &token_for_calls,
                                action.clone(),
                                request.arguments,
                                navigation,
                                admission,
                            )
                            .await
                        }
                        Err(error) => Err(error),
                    }
                } else {
                    Err("Inspector action is unavailable or undeclared".into())
                };
                if let (Ok(value), Some(action)) = (&result, action.as_ref())
                    && action.capability == "node.rpidive.events.subscribe"
                    && let Some(subscription) = value.get("subscription").and_then(Value::as_str)
                {
                    let Some(project) = surface.binding.project.clone() else { continue };
                    let Some(node) = cx
                        .update(|_, cx| this.update(cx, |shell, _| shell.node.clone()))
                        .ok()
                        .and_then(Result::ok)
                        .flatten()
                    else { continue };
                    let token = token_for_calls.clone();
                    let subscription = subscription.to_owned();
                    let shell_entity = this.clone();
                    let watch = cx.spawn(async move |cx| {
                        loop {
                            cx.background_executor()
                                .timer(Duration::from_millis(500))
                                .await;
                            let value = node
                                .plugin_capability(
                                    "node.rpidive.events.poll".into(),
                                    json!({"__workProject": project, "subscription": subscription}),
                                )
                                .await
                                .ok()
                                .and_then(Result::ok);
                            let Some(value) = value else { break };
                            let Some(events) = value.get("events").and_then(Value::as_array) else { continue };
                            for event in events {
                                let _ = cx.update(|window, cx| {
                                    let _ = shell_entity.update(cx, |shell, _| {
                                    if !shell.live_inspector(&token, window)
                                        || shell
                                            .plugin_ui
                                            .document_for_mut(&token)
                                            .and_then(InspectorDocument::interactive)
                                            .and_then(|panel| panel.mount.as_mut())
                                            .is_none()
                                    {
                                        return;
                                    }
                                    if let Some(mount) = shell
                                        .plugin_ui
                                        .document_for_mut(&token)
                                        .and_then(InspectorDocument::interactive)
                                        .and_then(|panel| panel.mount.as_ref())
                                    {
                                        mount.view.event(&json!({
                                            "type":"hostState",
                                            "field":"rpidiveEvent",
                                            "value":{"subscription":subscription.clone(),"event":event}
                                        }));
                                    }
                                    });
                                });
                            }
                        }
                    });
                    let _ = cx.update(|_, cx| {
                        this.update(cx, |shell, _| {
                            if let Some(mount) = shell
                                .plugin_ui
                                .document_for_mut(&token_for_calls)
                                .and_then(InspectorDocument::interactive)
                                .and_then(|panel| panel.mount.as_mut())
                            {
                                mount.rpidive_watch = Some(watch);
                            }
                        })
                    });
                }
                let delivery = if let (Ok(_), Some(action)) = (&result, action) {
                    let owner = surface.key.plugin.clone();
                    let digest = sha256.clone();
                    Some(
                        background
                            .spawn(async move {
                                work_host::plugins::Store::admit_inspector_call(
                                    revision,
                                    &owner,
                                    &digest,
                                    &action.capability,
                                )
                            })
                            .await,
                    )
                } else {
                    None
                };
                let result = match &delivery {
                    Some(Err(error)) => Err(error.clone()),
                    _ => result,
                };
                if let Some(trace)=trace {
                    let _=this.update(cx,|shell,cx|shell.finish_permission_trace(trace,result.is_ok(),cx));
                }
                let response = match result {
                    Ok(value) => json!({"id": request.id, "value": value}),
                    Err(error) => json!({"id": request.id, "error": error}),
                };
                let _ = cx.update(|window, cx| {
                    let _ = this.update(cx, |shell, _| {
                        if shell.live_inspector(&token_for_calls, window)
                            && let Some(mount) = shell
                                .plugin_ui
                                .document_for_mut(&token_for_calls)
                                .and_then(InspectorDocument::interactive)
                                .and_then(|panel| panel.mount.as_ref())
                        {
                            if navigation.is_some_and(|revision| revision != shell.navigation_revision) {
                                mount.view.reply(&json!({"id": request.id, "error": "The current workspace context changed"}));
                            } else {
                                if trace_read && response["value"].is_object() {
                                    trace_cursor = response["value"]["nextCursor"]
                                        .as_object().map(|cursor| Value::Object(cursor.clone()));
                                }
                                mount.view.reply(&response);
                            }
                        }
                    });
                });
                drop(delivery);
            }
        });
        panel.mount = Some(Mount {
            view,
            _requests: requests,
            _watch: watch,
            _state: state,
            rpidive_watch: None,
            history_watch: BTreeMap::new(),
            subscriptions: BTreeMap::new(),
            lifecycle: None,
            completions: Default::default(),
            controls: None,
            last_notice: None,
            theme,
        });
    }

    fn fail_plugin_panel(&mut self, token: &Arc<()>, cx: &mut Context<Self>) {
        let error = self.tr(
            "无法加载交互面板。",
            "Could not load the interactive panel.",
        );
        if let Some(document) = self.plugin_ui.document_for_mut(token)
            && let Some(panel) = document.interactive()
        {
            panel.error = Some(error.into());
            cx.notify();
        }
    }

    fn plugin_nodes(
        &self,
        window: &Window,
        cx: &gpui::App,
    ) -> Vec<(String, String, work_client::WorkspaceClient)> {
        let Some(active) = &self.node else {
            return Vec::new();
        };
        let mut nodes = Vec::new();
        if let Some(client) = active
            .is_local()
            .then(|| active.resource_client())
            .or_else(work_host::client)
        {
            nodes.push((
                LOCAL_USAGE_NODE.into(),
                self.tr("此电脑", "This computer").into(),
                client,
            ));
        }
        let remote_node = |shell: &Shell| {
            let node = shell.node.as_ref().filter(|node| !node.is_local())?;
            let address = shell.snapshot.node.clone();
            let id = shell
                .snapshot
                .node_id
                .clone()
                .unwrap_or_else(|| address.clone());
            Some((id, address, node.resource_client()))
        };
        nodes.extend(remote_node(self));
        for node in crate::shell::collaboration::other_nodes(window, None, cx) {
            if let Some(remote) = remote_node(node.view.read(cx))
                && !nodes
                    .iter()
                    .any(|(id, address, _)| id == &remote.0 || address == &remote.1)
            {
                nodes.push(remote);
            }
        }
        nodes
    }

    fn panel_action(
        &mut self,
        token: &Arc<()>,
        call: &Request,
        window: &Window,
    ) -> Option<(InspectorAction, Option<u64>)> {
        if !self.live_inspector(token, window) {
            return None;
        }
        let document = self.plugin_ui.document_for_mut(token)?;
        let slot = document.slot;
        let plugin = &document.surface.key.plugin;
        let record = self
            .desktop_plugins
            .archives
            .records()
            .iter()
            .find(|r| r.manifest.id == *plugin)?;
        let panel = document.interactive()?;
        if panel.error.is_some() || panel.mount.is_none() {
            return None;
        }
        let action = panel.actions.get(&call.action)?.clone();
        if record.sha256 != panel.sha256
            || record.manifest.limits.as_ref().is_some_and(|limits| {
                !limits.allows(&action.capability, &call.action, &call.arguments)
            })
            || !action_in_slot(slot, &action)
        {
            return None;
        }
        let navigation = (StateField::from_capability(&action.capability).is_none()
            && !matches!(
                action.capability.as_str(),
                "desktop.usageNodes"
                    | "desktop.queryUsage"
                    | "desktop.queryUsageEntries"
                    | "desktop.storage.get"
                    | "desktop.storage.set"
                    | "desktop.storage.delete"
            ))
        .then_some(self.navigation_revision);
        Some((action, navigation))
    }
}

fn action_in_slot(slot: UiSlot, action: &InspectorAction) -> bool {
    // Browser origins, sidebar children and agent-flow links are owned by the right inspector.
    !(slot != UiSlot::InspectorTabs
        && (work_plugin_api::BROWSER_OPERATIONS.contains(&action.capability.as_str())
            || matches!(
                action.capability.as_str(),
                work_plugin_api::TAKE_SLASH_COMMAND
                    | "desktop.setProjectEntries"
                    | "desktop.startAgentFlow"
                    | "desktop.controlAgentFlow"
                    | "desktop.observeAgentFlow"
                    | "desktop.openAgentFlowWorker"
            )))
}

async fn invoke(
    shell: &gpui::WeakEntity<Shell>,
    cx: &mut gpui::AsyncWindowContext,
    token: &Arc<()>,
    action: InspectorAction,
    arguments: Value,
    navigation: Option<u64>,
    admission: InspectorAdmission,
) -> Result<Value, String> {
    enum Dispatch {
        Immediate(Value),
        Browser(tokio::sync::oneshot::Receiver<desktop_tools_protocol::Reply>),
        ExtensionHistory(Value),
        ExtensionSnapshot(String, Value),
        Storage(Value),
        Query(tokio::task::JoinHandle<Result<Value, String>>),
    }
    let request = cx
        .update(|window, cx| {
            shell.update(cx, |shell, cx| -> Result<Dispatch, String> {
                if !shell.live_inspector(token, window)
                    || shell
                        .plugin_ui
                        .document_for_mut(token)
                        .and_then(InspectorDocument::interactive)
                        .is_none_or(|panel| panel.error.is_some() || panel.mount.is_none())
                {
                    return Err("Inspector panel closed".into());
                }
                if navigation.is_some_and(|revision| revision != shell.navigation_revision) {
                    return Err("The current workspace context changed".into());
                }
                let surface: &Surface = &shell
                    .plugin_ui
                    .document_for(token)
                    .expect("live panel")
                    .surface;
                if action.local_only
                    && !shell.node.as_ref().is_some_and(crate::data::Node::is_local)
                {
                    return Err("Inspector action requires the local node".into());
                }
                if action.capability.starts_with("desktop.runtime.") {
                    let client = cx
                        .try_global::<crate::PluginWorkers>()
                        .ok_or("Worker runtime unavailable")?
                        .0
                        .client
                        .clone();
                    let document = shell.plugin_ui.document_for(token).ok_or("Missing panel")?;
                    let revision = document.revision;
                    let plugin = surface.key.plugin.clone();
                    let digest = shell
                        .desktop_plugins
                        .archives
                        .records()
                        .iter()
                        .find(|r| r.manifest.id == plugin)
                        .ok_or("Missing registration")?
                        .sha256
                        .clone();
                    let command = work_host::plugins::background::Command::from_panel(
                        &action.capability,
                        arguments,
                    )?;
                    let node = shell.node.as_ref().ok_or("Local node unavailable")?;
                    return Ok(Dispatch::Query(node.provider_request_runtime().spawn(
                        async move { client.invoke(&plugin, revision, &digest, command).await },
                    )));
                }
                if work_plugin_api::BROWSER_OPERATIONS.contains(&action.capability.as_str()) {
                    return shell
                        .panel_browser_request(
                            &action.capability,
                            arguments,
                            token.clone(),
                            window,
                            cx,
                        )
                        .map(Dispatch::Browser);
                }
                if action.capability == "desktop.setProjectEntries" {
                    return shell
                        .update_project_entries(arguments, cx)
                        .map(Dispatch::Immediate);
                }
                if action.capability == "desktop.listProjectModels" {
                    if arguments != json!({}) {
                        return Err("模型目录不接受参数。".into());
                    }
                    project::binding_for(shell, token)?;
                    return Ok(Dispatch::Query(
                        shell.node.as_ref().ok_or("节点不可用。")?.project_models(),
                    ));
                }
                #[cfg(feature = "agent-flow-preview")]
                if action.capability == "desktop.openAgentFlowWorker" {
                    return agent_flow::open_worker(shell, arguments, cx).map(Dispatch::Immediate);
                }
                if let Some(field) = StateField::from_capability(&action.capability) {
                    #[cfg(feature = "agent-flow-preview")]
                    if field == StateField::AgentFlow {
                        if let Some(source) = arguments.get("source").and_then(Value::as_str) {
                            let owner = agent_flow::source_owner(shell, Some(source))?;
                            let node = shell.node.as_ref().ok_or("节点不可用。")?;
                            if arguments == json!({"source":source,"history":true}) {
                                return Ok(Dispatch::Query(node.flow_history(owner)));
                            }
                            if arguments != json!({"source":source}) {
                                return Err("项目面板只支持按会话查询。".into());
                            }
                            return Ok(Dispatch::Immediate(node.agent_flow_state(&owner)));
                        }
                        let owner = agent_flow::binding(shell)?;
                        if arguments.get("roomPage").is_some() {
                            let node = shell.node.as_ref().ok_or("节点不可用。")?;
                            return Ok(Dispatch::Query(node.room_page(owner, arguments)?));
                        }
                        if arguments == json!({"models":true}) {
                            let node = shell.node.as_ref().ok_or("节点不可用。")?;
                            return Ok(Dispatch::Query(node.flow_models(owner)));
                        }
                        if arguments == json!({"history":true}) {
                            let node = shell.node.as_ref().ok_or("节点不可用。")?;
                            return Ok(Dispatch::Query(node.flow_history(owner)));
                        }
                    }
                    let subscribe = serde_json::from_value::<state::Observe>(arguments)
                        .map_err(|_| "Expected a subscribe boolean")?
                        .subscribe;
                    let value = field.value(shell, token);
                    let mount = shell
                        .plugin_ui
                        .document_for_mut(token)
                        .and_then(InspectorDocument::interactive)
                        .and_then(|panel| panel.mount.as_mut())
                        .ok_or("Inspector panel closed")?;
                    if subscribe {
                        mount.subscriptions.insert(
                            field,
                            Subscription {
                                last: value.clone(),
                                local_only: action.local_only,
                            },
                        );
                    } else {
                        mount.subscriptions.remove(&field);
                    }
                    return Ok(Dispatch::Immediate(
                        json!({"field": field.name(), "value": value, "subscribed": subscribe}),
                    ));
                }
                match action.capability.as_str() {
                    work_plugin_api::OBSERVE_CORRELATED | work_plugin_api::OBSERVE_LIFECYCLE => {
                        let subscribe = serde_json::from_value::<state::Observe>(arguments)
                            .map_err(|_| "Expected a subscribe boolean")?
                            .subscribe;
                        let stream = subscribe
                            .then(|| {
                                if action.capability == work_plugin_api::OBSERVE_CORRELATED {
                                    lifecycle::Stream::new_correlated(shell)
                                } else {
                                    lifecycle::Stream::new(shell)
                                }
                            })
                            .transpose()?;
                        let mount = shell
                            .plugin_ui
                            .document_for_mut(token)
                            .and_then(InspectorDocument::interactive)
                            .and_then(|p| p.mount.as_mut())
                            .ok_or("Panel closed")?;
                        mount.lifecycle = stream;
                        Ok(Dispatch::Immediate(json!({"subscribed":subscribe})))
                    }
                    work_plugin_api::READ_UI_ATTACHMENT => {
                        let read = serde_json::from_value(arguments)
                            .map_err(|_| "Invalid attachment request")?;
                        shell
                            .read_ui_attachment(token, &read, cx)
                            .map(Dispatch::Immediate)
                            .ok_or_else(|| "Attachment unavailable".into())
                    }
                    work_plugin_api::PUBLISH_MESSAGE_CARD => {
                        let revision = shell.publish_message_card(token, arguments, cx)?;
                        shell.repaint_transcript(cx);
                        cx.notify();
                        Ok(Dispatch::Immediate(json!({"revision":revision})))
                    }
                    work_plugin_api::TAKE_UI_ACTION => {
                        serde_json::from_value::<EmptyArguments>(arguments)
                            .map_err(|_| "Expected no arguments")?;
                        Ok(Dispatch::Immediate(
                            shell.take_ui_action(token, cx).unwrap_or(Value::Null),
                        ))
                    }
                    work_plugin_api::TAKE_SLASH_COMMAND => {
                        serde_json::from_value::<EmptyArguments>(arguments)
                            .map_err(|_| "Expected no arguments")?;
                        Ok(Dispatch::Immediate(
                            shell.take_slash_command(token).unwrap_or(Value::Null),
                        ))
                    }
                    work_plugin_api::TAKE_SEARCH_RESULT |work_plugin_api::LOCATE_SEARCH_RESULT=> {
                        #[derive(Deserialize)]
                        #[serde(deny_unknown_fields)]
                        struct Reference {
                            reference: String,
                        }
                        let arg = serde_json::from_value::<Reference>(arguments)
                            .map_err(|_| "Expected a search reference")?;
                        if action.capability==work_plugin_api::LOCATE_SEARCH_RESULT {
                            return shell.locate_search_result(token,&arg.reference,window,cx).map(Dispatch::Immediate);
                        }
                        Ok(Dispatch::Immediate(
                            shell
                                .take_search_result(token, &arg.reference, cx)
                                .unwrap_or(Value::Null),
                        ))
                    }
                    work_plugin_api::GET_UI_REVISION=>{
                        serde_json::from_value::<EmptyArguments>(arguments).map_err(|_|"Expected no arguments")?;
                        shell.panel_ui_revision(token).map(Dispatch::Immediate)
                    }
                    work_plugin_api::OFFER_EDITOR_SERVICES => {
                        shell.offer_editor_services(token,arguments,cx).map(Dispatch::Immediate)
                    }
                    work_plugin_api::OFFER_CONTEXT=>{
                        let plugin=surface.key.plugin.clone();
                        let declared=[UiSlot::ComposerContextProviders,UiSlot::ContextSourceProviders].into_iter().flat_map(|slot|shell.desktop_plugins.entries(slot)).any(|entry|entry.plugin==plugin && matches!(entry.view,work_plugin_api::Contribution::Ui{scope,..} if shell.plugin_binding(*scope).as_ref()==Some(&surface.binding)) && shell.display_condition(entry.view,&surface.binding,None) && shell.live_presentation(&entry.key(), &surface.binding).is_none_or(|item|item.visible));
                        if !declared {return Err("Context provider unavailable".into());}
                        shell.offer_plugin_context(&plugin,arguments,cx).map(Dispatch::Immediate)
                    }
                    work_plugin_api::LIST_UI_GROUPS => {
                        serde_json::from_value::<EmptyArguments>(arguments)
                            .map_err(|_| "Expected no arguments")?;
                        shell.local_group_targets(token).map(Dispatch::Immediate)
                    }
                    work_plugin_api::PATCH_UI_ITEMS
                    | work_plugin_api::REMOVE_UI_ITEMS
                    | work_plugin_api::CLEAR_UI_ITEMS => {
                        let response =
                            shell.change_panel_items(token, &action.capability, arguments)?;
                        shell.repaint_transcript(cx);
                        cx.notify();
                        Ok(Dispatch::Immediate(response))
                    }
                    work_plugin_api::SET_UI_ITEMS => {
                        let count = shell.set_live_items(token, arguments)?;
                        shell.repaint_transcript(cx);
                        cx.notify();
                        Ok(Dispatch::Immediate(json!({"count":count})))
                    }
                    work_plugin_api::SET_UI_CONTROLS => {
                        let mount = shell
                            .plugin_ui
                            .document_for_mut(token)
                            .and_then(InspectorDocument::interactive)
                            .and_then(|panel| panel.mount.as_mut())
                            .ok_or("Inspector panel closed")?;
                        let registration = controls::Registration::parse(
                            arguments,
                            shell.navigation_revision,
                            mount.controls.as_ref(),
                        )?;
                        let receipt = registration.receipt();
                        mount.controls = Some(registration);
                        cx.notify();
                        Ok(Dispatch::Immediate(receipt))
                    }
                    "desktop.setComposerCompletions" => {
                        if surface.binding.project.is_none() {
                            return Err("Composer completions require a project".into());
                        }
                        let registration = completions::Registration::parse(arguments)?;
                        let count = registration.len();
                        let mount = shell
                            .plugin_ui
                            .document_for_mut(token)
                            .and_then(InspectorDocument::interactive)
                            .and_then(|panel| panel.mount.as_mut())
                            .ok_or("Inspector panel closed")?;
                        mount.completions = registration;
                        cx.notify();
                        Ok(Dispatch::Immediate(json!({"count":count})))
                    }
                    "desktop.notify" => {
                        let notice = parse_draft(arguments)?;
                        if notice.text.len() > 256 || notice.text.contains(char::is_control) {
                            return Err("Expected a single line up to 256 bytes".into());
                        }
                        let text = format!("[{}] {}", surface.key.plugin, notice.text);
                        let mount = shell
                            .plugin_ui
                            .document_for_mut(token)
                            .and_then(InspectorDocument::interactive)
                            .and_then(|panel| panel.mount.as_mut())
                            .ok_or("Inspector panel closed")?;
                        if mount
                            .last_notice
                            .is_some_and(|t| t.elapsed() < Duration::from_secs(4))
                        {
                            return Ok(Dispatch::Immediate(json!({"shown":false})));
                        }
                        mount.last_notice = Some(std::time::Instant::now());
                        shell.show_workbench_notice(text, Duration::from_secs(4), cx);
                        Ok(Dispatch::Immediate(json!({"shown":true})))
                    }
                    "desktop.insertDraft" => {
                        let draft = parse_draft(arguments)?;
                        if surface.binding.project.is_none()
                            || !shell.append_plugin_draft(&draft.text, cx)
                        {
                            return Err("No editable project draft is available".into());
                        }
                        cx.notify();
                        Ok(Dispatch::Immediate(json!({ "inserted": true })))
                    }
                    "desktop.usageNodes" => {
                        serde_json::from_value::<EmptyArguments>(arguments)
                            .map_err(|_| "Usage node listing expects an empty object")?;
                        let nodes = shell
                            .plugin_nodes(window, cx)
                            .into_iter()
                            .map(|(id, name, _)| json!({"id": id, "name": name}))
                            .collect::<Vec<_>>();
                        Ok(Dispatch::Immediate(json!(nodes)))
                    }
                    "desktop.queryUsage" | "desktop.queryUsageEntries" => {
                        let mut arguments = arguments;
                        let node_id = arguments
                            .as_object_mut()
                            .and_then(|map| map.remove("nodeId"))
                            .and_then(|value| value.as_str().map(str::to_owned))
                            .ok_or("Expected nodeId")?;
                        let node = shell.node.as_ref().ok_or("No node is connected")?;
                        let (_, _, client) = shell
                            .plugin_nodes(window, cx)
                            .into_iter()
                            .find(|(id, _, _)| *id == node_id)
                            .ok_or("The requested usage node is unavailable")?;
                        if action.capability == "desktop.queryUsageEntries" {
                            let query: UsageEntriesQuery = serde_json::from_value(arguments)
                                .map_err(
                                    |_| "Expected startMs, endMs and optional cursor and limit",
                                )?;
                            Ok(Dispatch::Query(
                                node.plugin_usage_entries(client, node_id, query),
                            ))
                        } else {
                            let query: UsageBatchQuery = serde_json::from_value(arguments)
                                .map_err(|_| "Expected startMs, endMs and optional ranges")?;
                            if query.start_ms >= query.end_ms {
                                return Err(
                                    "The end of the date range must follow its start".into()
                                );
                            }
                            Ok(Dispatch::Query(node.plugin_usage_query(client, query)))
                        }
                    }
                    "desktop.readToolDefinitionUsage" => {
                        if !action.local_only || arguments != json!({}) {
                            return Err("Expected an empty local tool usage query".into());
                        }
                        let node = shell.node.as_ref().ok_or("No node is connected")?;
                        let session = shell
                            .session
                            .and_then(|i| shell.snapshot.sessions.get(i))
                            .filter(|s| !s.deleted && !s.project_removed && !s.archived)
                            .ok_or("No current session")?;
                        let names = shell
                            .latest_runtime_state()
                            .map(|r| r.active_tools.clone())
                            .unwrap_or_default();
                        Ok(Dispatch::Query(node.plugin_tool_definition_usage(
                            session.project_id.clone(),
                            session.id.clone(),
                            names,
                        )))
                    }
                    "desktop.readExtensionHistory" | "desktop.setExtensionCollection" => {
                        if !action.local_only {
                            return Err("Local history required".into());
                        }
                        Ok(Dispatch::ExtensionHistory(arguments))
                    }
                    "desktop.readExtensionSnapshot" => {
                        if !action.local_only {
                            return Err("Local extension snapshot required".into());
                        }
                        let session = shell
                            .session
                            .and_then(|index| shell.snapshot.sessions.get(index))
                            .filter(|s| !s.deleted && !s.project_removed)
                            .ok_or("No current session")?;
                        Ok(Dispatch::ExtensionSnapshot(session.id.clone(), arguments))
                    }
                    "desktop.storage.get" | "desktop.storage.set" | "desktop.storage.delete" => {
                        if arguments["scope"] == "panel" {
                            let panel = shell
                                .plugin_ui
                                .document_for_mut(token)
                                .and_then(InspectorDocument::interactive)
                                .ok_or("Inspector panel closed")?;
                            return panel
                                .panel_storage
                                .invoke(&action.capability, arguments)
                                .map(Dispatch::Immediate);
                        }
                        Ok(Dispatch::Storage(arguments))
                    }
                    READ_SESSION_TRACE | READ_LANGFUSE_TRACE => {
                        let session = surface
                            .binding
                            .session
                            .clone()
                            .filter(|_| surface.binding.scope == work_plugin_api::UiScope::Session)
                            .ok_or("Session traces require a session-scoped panel")?;
                        let node = shell.node.as_ref().ok_or("No node is connected")?;
                        let read = if action.capability == READ_SESSION_TRACE {
                            node.read_session_trace(session, arguments)?
                        } else {
                            node.read_langfuse_trace(session, arguments)?
                        };
                        Ok(Dispatch::Query(read))
                    }
                    unsupported if unsupported.starts_with("desktop.") => {
                        Err(format!("当前桌面不支持该能力 {unsupported}"))
                    }
                    _ => {
                        if surface.binding.project.is_none() {
                            return Err(
                                "Node capabilities require a project or session panel".into()
                            );
                        }
                        let node = shell.node.as_ref().ok_or("No node is connected")?;
                        let arguments =
                            if work_core::components::jobs::Operation::parse(&action.capability)
                                .is_some()
                                || action.capability.starts_with("node.rpidive.")
                            {
                                let project = surface
                                    .binding
                                    .project
                                    .clone()
                                    .ok_or("Node jobs require a project panel")?;
                                let mut object = arguments
                                    .as_object()
                                    .cloned()
                                    .ok_or("Node job arguments must be an object")?;
                                object.insert(
                                    work_core::components::jobs::PROJECT_FIELD.into(),
                                    json!(project),
                                );
                                Value::Object(object)
                            } else {
                                arguments
                            };
                        Ok(Dispatch::Query(
                            node.plugin_capability(action.capability, arguments),
                        ))
                    }
                }
            })
        })
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())??;
    match request {
        Dispatch::ExtensionHistory(arguments) => {
            let (value, watch) = cx
                .background_spawn(async move { admission.extension_history(arguments) })
                .await?;
            if let Some(dir) = watch {
                watch_history(shell, cx, token, dir);
            }
            Ok(value)
        }
        Dispatch::ExtensionSnapshot(session, arguments) => {
            cx.background_spawn(async move { admission.extension_snapshot(&session, arguments) })
                .await
        }
        Dispatch::Storage(arguments) => {
            cx.background_spawn(async move { admission.storage(arguments) })
                .await
        }
        Dispatch::Immediate(value) => Ok(value),
        Dispatch::Browser(reply) => {
            drop(admission);
            let mut value = reply.await.map_err(|_| "The browser request ended")??;
            if value["status"] == "captured" {
                value = cx
                    .background_spawn(
                        async move { crate::shell::desktop_tools::bridge::preview(value) },
                    )
                    .await?;
            }
            if serde_json::to_vec(&value).map_err(|e| e.to_string())?.len() > 64 * 1024 {
                return Err("Page response exceeds 64 KiB. Narrow the selector or limit".into());
            }
            Ok(value)
        }
        Dispatch::Query(request) => {
            drop(admission);
            let _cancel = AbortOnDrop(request.abort_handle());
            let value = request.await.map_err(|error| error.to_string())??;
            if serde_json::to_vec(&value)
                .map_err(|error| error.to_string())?
                .len()
                > 64 * 1024
            {
                return Err("Node capability response exceeds 64 KiB".into());
            }
            Ok(value)
        }
    }
}

// A watcher signals invalidation only. Re-authorize every delivery and drop it
// with the webview. No raw filesystem event is forwarded to panel code.
fn watch_history(
    shell: &gpui::WeakEntity<Shell>,
    cx: &mut gpui::AsyncWindowContext,
    token: &Arc<()>,
    dir: std::path::PathBuf,
) {
    use notify::Watcher;
    let owner = shell.clone();
    let key = token.clone();
    let _ = cx.update(|window, app| {
        shell.update(app, |shell, cx| {
            if !shell.live_inspector(token, window) { return; }
            let Some(doc) = shell.plugin_ui.document_for_mut(token) else { return; };
            let revision = doc.revision;
            let plugin = doc.surface.key.plugin.clone();
            let Some(panel) = doc.interactive() else { return; };
            let digest = panel.sha256.clone();
            let Some(mount) = panel.mount.as_mut() else { return; };
            if mount.history_watch.contains_key(&dir) { return; }
            let (tx, mut rx) = tokio::sync::mpsc::channel(1);
            let Ok(mut watcher) = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
                if event.is_ok_and(|e| !matches!(e.kind, notify::EventKind::Access(_)) && e.paths.iter().any(|p| p.file_name().is_some_and(|f| f == "revision"))) {
                    let _ = tx.try_send(());
                }
            }) else { return; };
            if watcher.watch(&dir, notify::RecursiveMode::NonRecursive).is_err() { return; }
            mount.history_watch.insert(dir, window.spawn(cx, async move |cx| {
                let _watcher = watcher;
                while rx.recv().await.is_some() {
                    let (id, hash) = (plugin.clone(), digest.clone());
                    let Ok(_guard) = cx.background_spawn(async move {
                        work_host::plugins::Store::admit_inspector_call(revision, &id, &hash, "desktop.readExtensionHistory")
                    }).await else { break; };
                    let _ = cx.update(|window, app| owner.update(app, |shell, _| {
                        if !shell.live_inspector(&key, window) || !shell.node.as_ref().is_some_and(crate::data::Node::is_local) { return; }
                        if let Some(mount) = shell.plugin_ui.document_for_mut(&key).and_then(InspectorDocument::interactive).and_then(|p| p.mount.as_ref()) {
                            mount.view.event(&json!({"type":"hostState","field":"extensionHistory","value":{"changed":true}}));
                        }
                    }));
                }
            }));
        })
    });
}

fn valid_trace_cursor(arguments: &Value, expected: Option<&Value>) -> bool {
    match arguments.get("cursor") {
        None | Some(Value::Null) => true,
        cursor => cursor == expected,
    }
}

fn parse_draft(arguments: Value) -> Result<Draft, String> {
    let draft: Draft = serde_json::from_value(arguments).map_err(|error| error.to_string())?;
    if draft.text.trim().is_empty()
        || draft.text.len() > 4096
        || draft
            .text
            .chars()
            .any(|ch| ch.is_control() && !matches!(ch, '\n' | '\r' | '\t'))
    {
        return Err("Draft text must be nonempty and at most 4096 bytes".into());
    }
    Ok(draft)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capability_discovery_and_dispatch_share_the_slot_boundary() {
        for (name, sidebar) in [
            ("desktop.tools.status", true),
            ("desktop.capabilities.get", true),
            ("desktop.setProjectEntries", false),
            (work_plugin_api::TAKE_SLASH_COMMAND, false),
            ("desktop.browser.read", false),
        ] {
            let action = super::InspectorAction {
                capability: name.into(),
                local_only: true,
            };
            assert!(super::action_in_slot(super::UiSlot::InspectorTabs, &action));
            for slot in super::UiSlot::WORKSPACE
                .into_iter()
                .chain([super::UiSlot::SidebarTabs])
            {
                assert_eq!(super::action_in_slot(slot, &action), sidebar);
            }
        }
    }

    #[test]
    fn session_trace_cursor_must_match_the_last_issued_cursor() {
        let cursor = json!({"beforeId": "e1", "leafId": "leaf"});
        let request = json!({"cursor": cursor});
        assert!(valid_trace_cursor(&json!({}), None));
        assert!(!valid_trace_cursor(&request, None));
        assert!(valid_trace_cursor(&request, Some(&cursor)));
        assert!(!valid_trace_cursor(
            &json!({"cursor":{"beforeId":"e1","leafId":"other"}}),
            Some(&cursor),
        ));
    }

    #[test]
    fn draft_arguments_accept_text_only_with_composer_limits() {
        assert!(parse_draft(json!({"text": "hello\nreview"})).is_ok());
        assert!(parse_draft(json!({"text": "hello", "session": "other"})).is_err());
        assert!(parse_draft(json!({"text": "  "})).is_err());
        assert!(parse_draft(json!({"text": "hello\u{0}"})).is_err());
        assert!(parse_draft(json!({"text": "草".repeat(1366)})).is_err());
    }
}
