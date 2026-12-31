//! Bounded current-window projections, delivered only while the grant and mount are live.
use std::{collections::BTreeMap, sync::Arc, time::Duration};

use gpui::{Context, Task, Window};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{InspectorDocument, PanelTheme, Shell};
use crate::shell::Row;

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
pub(super) enum StateField {
    Session,
    SessionContext,
    Workspace,
    Chat,
    Tools,
    Input,
    Theme,
    #[cfg(feature = "agent-flow-preview")]
    AgentFlow,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Observe {
    pub(super) subscribe: bool,
}

pub(super) struct Subscription {
    pub(super) last: Value,
    pub(super) local_only: bool,
}

impl StateField {
    pub(super) fn from_capability(name: &str) -> Option<Self> {
        [
            Self::Session,
            Self::SessionContext,
            Self::Workspace,
            Self::Chat,
            Self::Tools,
            Self::Input,
            Self::Theme,
            #[cfg(feature = "agent-flow-preview")]
            Self::AgentFlow,
        ]
        .into_iter()
        .find(|field| field.capability() == name)
    }

    fn capability(self) -> &'static str {
        match self {
            Self::Session => "desktop.observeSession",
            Self::SessionContext => "desktop.observeContext",
            Self::Workspace => "desktop.observeWorkspace",
            Self::Chat => "desktop.observeChat",
            Self::Tools => "desktop.observeTools",
            Self::Input => "desktop.observeInput",
            Self::Theme => "desktop.observeTheme",
            #[cfg(feature = "agent-flow-preview")]
            Self::AgentFlow => "desktop.observeAgentFlow",
        }
    }

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Session => "session",
            Self::SessionContext => "context",
            Self::Workspace => "workspace",
            Self::Chat => "chat",
            Self::Tools => "tools",
            Self::Input => "input",
            Self::Theme => "theme",
            #[cfg(feature = "agent-flow-preview")]
            Self::AgentFlow => "agentFlow",
        }
    }

    pub(super) fn value(self, shell: &Shell, token: &Arc<()>) -> Value {
        match self {
            Self::Session => {
                let Some(index) = shell.session else {
                    return Value::Null;
                };
                let Some(session) = shell
                    .snapshot
                    .sessions
                    .get(index)
                    .filter(|session| !session.deleted && !session.project_removed)
                else {
                    return Value::Null;
                };
                let run_stats = shell
                    .runtime
                    .run_stats
                    .get(&index)
                    .map(|tracker| tracker.snapshot())
                    .map(|stats| {
                        json!({
                            "running": stats.running,
                            "ttftMs": stats.ttft_ms,
                            "latencyMs": stats.latency_ms,
                            "outputTps": stats.output_tps,
                            "outputTpsEstimated": stats.output_tps_estimated,
                            "rollingTpm": stats.rolling_tpm,
                            "outputTokens": stats.output_tokens,
                            "reasoningTokens": stats.reasoning_tokens,
                        })
                    });
                json!({
                    "id": session.id, "projectId": session.project_id,
                    "title": bounded_text(&session.title, 512),
                    "activity": session.activity, "archived": session.archived,
                    "runStats": run_stats,
                })
            }
            Self::SessionContext => {
                let Some(session) = shell
                    .session
                    .and_then(|i| shell.snapshot.sessions.get(i))
                    .filter(|session| !session.deleted && !session.project_removed)
                else {
                    return Value::Null;
                };
                let (usage, _, _) = shell.composer_usage();
                json!({"sessionId": session.id,
                    "local": shell.node.as_ref().is_some_and(crate::data::Node::is_local),
                    "tokens": usage.tokens, "window": usage.window, "percent": usage.percent,
                    "threshold": usage.threshold, "estimated": usage.estimated})
            }
            Self::Workspace => {
                let project = shell.project.and_then(|index| shell.snapshot.projects.get(index))
                    .filter(|project| !project.removed)
                    .map(|project| json!({"id": project.id, "name": bounded_text(&project.name, 512)}));
                let document = shell.plugin_ui.document_for(token).filter(|doc| {
                    doc.revision == shell.desktop_plugins.archives.revision
                        && shell.plugin_ui.surface(doc.slot) == Some(&doc.surface)
                        && shell.plugin_surface(&doc.surface, doc.slot).is_some()
                });
                let action = document.and_then(|doc| {
                    let (target, action) = shell.plugin_ui.project_action.as_ref()?;
                    Arc::ptr_eq(target, &doc.request).then_some(action)
                });
                let inspector =
                    document.is_some_and(|doc| doc.slot == super::UiSlot::InspectorTabs);
                json!({
                    "connected": shell.node.is_some(),
                    "local": shell.node.as_ref().is_some_and(crate::data::Node::is_local),
                    "nodeId": shell.snapshot.node_id, "project": project,
                    "projectAction": action,
                    "projectEntry": inspector.then(|| shell.plugin_ui.project_entries.selection())
                })
            }
            Self::Chat if shell.session.is_some() && shell.transcript.session == shell.session => {
                let rows = shell.transcript.rows.iter().rev().filter_map(|row| match row {
                    Row::User { key, text, .. } => Some((key, text, "user")),
                    Row::Assistant { key, source, .. } => Some((key, source, "assistant")),
                    _ => None,
                }).take(12).map(|(key, text, role)| json!({
                    "id": bounded_text(key, 512), "role": role, "text": bounded_text(text, 768)
                })).collect::<Vec<_>>();
                let mut rows = rows;
                rows.reverse();
                json!({"messages": rows})
            }
            Self::Chat => Value::Null,
            Self::Tools if shell.session.is_some() && shell.transcript.session == shell.session => {
                use work_viewmodel::conversation::transcript_view::ActivityItem;
                let mut tools = shell.transcript.rows.iter().rev().filter_map(|row| match row {
                    Row::Activity {items, ..} => Some(items.iter().rev()),
                    _ => None,
                }).flatten().filter_map(|item| match item {
                    ActivityItem::Tool {block,..} => Some(json!({
                        "id":bounded_text(&block.id, 128), "name":bounded_text(&block.name,128), "status":block.status
                    })),
                    _ => None,
                }).take(12).collect::<Vec<_>>();
                tools.reverse();
                json!({"tools":tools})
            }
            Self::Tools => Value::Null,
            Self::Input => shell.drafts.get(&shell.draft_key()).map_or_else(
                || json!({"text": "", "truncated": false}),
                |draft| {
                    json!({"text": bounded_text(&draft.input.text, 4096),
                    "truncated": draft.input.text.len() > 4096})
                },
            ),
            Self::Theme => PanelTheme::current(shell).message(),
            #[cfg(feature = "agent-flow-preview")]
            Self::AgentFlow => super::agent_flow::snapshot(shell),
        }
    }
}

fn bounded_text(text: &str, max: usize) -> &str {
    let mut end = max.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

pub(super) fn watch(
    cx: &mut Context<Shell>,
    window: &mut Window,
    token: Arc<()>,
    revision: u64,
    owner: String,
    digest: String,
) -> Task<()> {
    let background = cx.background_executor().clone();
    cx.spawn_in(window, async move |shell, cx| {
        loop {
            background.timer(Duration::from_millis(250)).await;
            let observed = cx.update(|window, cx| shell.update(cx, |shell, cx| {
                if !shell.live_inspector(&token, window) {
                    if !shell.plugin_panel_window_active(window) { cx.notify(); }
                    return None;
                }
                let generation=super::lifecycle::pending(shell,&token);
                let fields = subscriptions(shell, &token)?.iter().map(|(field, sub)| (*field, sub.last.clone()))
                    .collect::<Vec<_>>();
                Some((generation,fields.into_iter().filter_map(|(field, last)| {
                    let value = field.value(shell, &token);
                    (last != value).then_some((field, value))
                }).collect::<Vec<_>>()))
            })).ok().and_then(Result::ok).flatten();
            let Some((generation,observed)) = observed else { break };
            if let Some(generation)=generation {
                let owner=owner.clone();let digest=digest.clone();
                let grant=background.spawn(async move {
                    work_host::plugins::Store::admit_inspector_call(revision,&owner,&digest,work_plugin_api::OBSERVE_LIFECYCLE)
                }).await;
                let _=cx.update(|window,cx| shell.update(cx,|shell,_| {
                    if shell.live_inspector(&token,window){super::lifecycle::deliver(shell,&token,&generation,grant.is_ok());}
                }));
            }
            for (field, value) in observed {
                let owner = owner.clone();
                let digest = digest.clone();
                let admission = background.spawn(async move {
                    work_host::plugins::Store::admit_inspector_call(revision, &owner, &digest, field.capability())
                }).await;
                let _ = cx.update(|window, cx| shell.update(cx, |shell, _cx| {
                    if !shell.live_inspector(&token, window) { return; }
                    let local = shell.node.as_ref().is_some_and(crate::data::Node::is_local);
                    let current = field.value(shell, &token);
                    let Some(mount) = shell.plugin_ui.document_for_mut(&token)
                        .and_then(InspectorDocument::interactive).and_then(|panel| panel.mount.as_mut()) else { return };
                    let Some(subscription) = mount.subscriptions.get_mut(&field) else { return };
                    if current != value || current == subscription.last || (subscription.local_only && !local) { return; }
                    if let Ok(_guard) = admission {
                        #[cfg(feature="agent-flow-preview")]
                        let refresh = field == StateField::AgentFlow && super::agent_flow::sessions_changed(&subscription.last, &current);
                        subscription.last = current;
                        mount.view.event(&json!({"type": "hostState", "field": field.name(), "value": subscription.last}));
                        #[cfg(feature="agent-flow-preview")]
                        if refresh { shell.refresh_node_catalog(_cx); }
                    }
                }));
            }
        }
    })
}

fn subscriptions<'a>(
    shell: &'a mut Shell,
    token: &Arc<()>,
) -> Option<&'a BTreeMap<StateField, Subscription>> {
    Some(
        &shell
            .plugin_ui
            .document_for_mut(token)?
            .interactive()?
            .mount
            .as_ref()?
            .subscriptions,
    )
}

#[cfg(all(test, feature = "ui-tests"))]
#[gpui::test]
fn project_actions_follow_only_the_target_workspace_document(cx: &mut gpui::TestAppContext) {
    use super::super::plugin_tabs_fixture;
    use crate::shell::{desktop_plugins::Store, workbench::Workbench};
    use work_plugin_api::UiSlot;

    let cx = plugin_tabs_fixture(cx, false, true);
    let view = cx.update(|window, cx| {
        Workbench::from_window(window, cx)
            .unwrap()
            .read(cx)
            .active()
    });
    let store = Store(serde_json::from_value(json!({"records":[{
        "manifest":{"schemaVersion":2,"id":"workspace-kit","name":"Workspace Kit","version":"1.0.0",
            "engines":{"work":"*"},"contributions":[
                {"type":"ui","id":"create","slot":"project.create.actions","scope":"project","title":"Create","action":{"type":"openPanel","target":"center"}},
                {"type":"ui","id":"tree","slot":"project.tree.actions","scope":"project","title":"Tree","action":{"type":"openPanel","target":"editor"}},
                {"type":"ui","id":"menu","slot":"project.row.menu","scope":"project","title":"Menu","action":{"type":"openPanel","target":"bottom"}},
                {"type":"ui","id":"center","slot":"workspace.center.tabs","scope":"project","title":"Center"},
                {"type":"ui","id":"editor","slot":"workspace.editor.tabs","scope":"project","title":"Editor"},
                {"type":"ui","id":"bottom","slot":"workspace.bottom.panels","scope":"project","title":"Bottom"}
            ]},"enabled":true,"sha256":"a".repeat(64),"inspector_grants":["desktop.observeWorkspace"]
    }]})).unwrap());
    cx.update(|_, cx| {
        view.update(cx, |shell, cx| {
            shell.desktop_plugins.set_archives(store);
            cx.notify();
        });
    });
    cx.run_until_parked();
    let row = cx.debug_bounds("project-controls-1").unwrap().center();
    cx.simulate_mouse_down(row, gpui::MouseButton::Right, Default::default());
    cx.simulate_mouse_up(row, gpui::MouseButton::Right, Default::default());
    cx.run_until_parked();
    let item = cx.debug_bounds("project-menu-row-1").unwrap().center();
    cx.simulate_click(item, Default::default());
    cx.run_until_parked();
    cx.update(|window, cx| {
        view.update(cx, |shell, cx| {
            let action = |shell: &Shell, slot| {
                let doc = shell.plugin_ui.document(slot).unwrap();
                assert_eq!(doc.surface.binding.project.as_deref(), Some("pi-rust"));
                assert!(doc.surface.binding.session.is_none());
                let state = StateField::Workspace.value(shell, &doc.request);
                assert!(state["projectEntry"].is_null());
                state["projectAction"].clone()
            };
            assert_eq!(shell.project, Some(1));
            assert!(shell.session.is_none());
            assert_eq!(action(shell, UiSlot::BottomPanels), "menu");
            let create = shell
                .project_destinations(UiSlot::ProjectCreateActions)
                .remove(0);
            shell.set_project_destination(create.clone(), window, cx);
            assert_eq!(action(shell, UiSlot::CenterTabs), "create");
            assert!(action(shell, UiSlot::BottomPanels).is_null());
            let tree = shell
                .project_destinations(UiSlot::ProjectTreeActions)
                .remove(0);
            shell.set_project_destination(tree, window, cx);
            assert_eq!(action(shell, UiSlot::EditorTabs), "tree");
            assert!(action(shell, UiSlot::CenterTabs).is_null());
            assert!(shell.plugin_ui.inspector.is_none());
            assert!(shell.desktop_inspector_open());

            // A normal reopen of the same contribution cannot replay the menu action.
            let slot = UiSlot::EditorTabs;
            let editor = shell.plugin_ui.surface(slot).unwrap().clone();
            shell.plugin_ui.close_dock(slot);
            shell.show_plugin_panel(editor, window, cx);
            shell.sync_plugin_panel(slot, true, true, cx);
            assert!(action(shell, slot).is_null());
            shell.set_project_destination(create.clone(), window, cx);
            assert_eq!(action(shell, UiSlot::CenterTabs), "create");
            shell.desktop_plugins.set_archives(Store::default());
            assert!(action(shell, UiSlot::CenterTabs).is_null());
            shell.reconcile_plugin_surfaces();
            shell.set_project_destination(create, window, cx);
            assert!(!shell.plugin_ui.dock_open(UiSlot::CenterTabs));
        });
    });
}
