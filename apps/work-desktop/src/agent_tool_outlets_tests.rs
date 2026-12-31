//! Real settings and session windows with an isolated node and injected readback.
use super::*;
use crate::{
    data::Node,
    shell::{
        desktop_plugins::{HOST_VERSION, Store},
        node_actions::outlet_tests::window,
    },
};
use serde_json::json;
use work_plugin_api::TAKE_UI_ACTION;

const AGENT: [UiSlot; 5] = [
    UiSlot::AgentListActions,
    UiSlot::AgentRowBadges,
    UiSlot::AgentDetailsSections,
    UiSlot::AgentTemplateProviders,
    UiSlot::AgentRuntimeItems,
];

fn catalog(revision: u64, enabled: bool, grant: bool) -> Store {
    let mut contributions = Vec::new();
    for scope in ["device", "session"] {
        contributions.push(json!({"type":"ui","id":format!("panel-{scope}"),"scope":scope,"slot":"inspector.tabs","title":"Panel"}));
    }
    for slot in AGENT
        .into_iter()
        .chain([UiSlot::AgentHistoryActions])
        .chain(SLOTS)
    {
        let scope = if AGENT.contains(&slot) {
            "device"
        } else {
            "session"
        };
        let action = if slot == UiSlot::ToolTestActions {
            "runAction"
        } else {
            "openPanel"
        };
        let mut entry = json!({"type":"ui","id":slot.wire_name().replace('.', "-"),"title":"Show", "scope":scope,"slot":slot,
            "action":{"type":action,"target":format!("panel-{scope}")}});
        if slot.supports_component() {
            entry["component"] = json!({"kind":"metric","label":"Count","value":"1"});
        }
        contributions.push(entry);
    }
    let grants = if grant { vec![TAKE_UI_ACTION] } else { vec![] };
    let store = Store(serde_json::from_value(json!({"revision":revision,"records":[{
        "manifest":{"schemaVersion":2,"id":"agent-kit","name":"Agent Kit","version":"1.0.0","engines":{"work":"*"},"contributions":contributions},
        "enabled":enabled,"sha256":"b".repeat(64),"inspector_grants":grants
    }]})).unwrap());
    store.records()[0].manifest.validate(HOST_VERSION).unwrap();
    store
}

fn selector(slot: UiSlot) -> &'static str {
    let wire = slot.wire_name();
    format!("plugin-action/{wire}/agent-kit/{}", wire.replace('.', "-")).leak()
}

fn click(cx: &mut gpui::VisualTestContext, slot: UiSlot) {
    let bounds = cx
        .debug_bounds(selector(slot))
        .unwrap_or_else(|| panic!("missing {slot:?}"));
    cx.simulate_click(bounds.center(), Default::default());
    cx.run_until_parked();
}

fn selected(shell: &Shell, panel: &str) -> bool {
    shell.desktop_plugin_panels()["panels"]
        .as_array()
        .unwrap()
        .iter()
        .any(|p| p["panel"] == panel && p["selected"] == true)
}

fn online(shell: &mut Shell) {
    let local = shell.node.clone();
    shell.set_test_goal_frame(work_core::RunPhase::Ready);
    shell.node = local;
    assert!(shell.current_agent_session().is_some());
}

#[gpui::test]
fn agent_controls_follow_expansion_installation_and_click(cx: &mut gpui::TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let (view, cx) = window(cx, root.path());
    cx.update(|_, cx| {
        view.update(cx, |s, cx| {
            s.show_test_agent_table(false);
            assert!(!s.has_plugin_slot(UiSlot::AgentListActions));
            s.desktop_plugins.set_archives(catalog(2, true, false));
            assert!(!s.agent_tool_outlet_current(UiSlot::AgentDetailsSections, Some("rpi")));
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert!(
        cx.debug_bounds(selector(UiSlot::AgentRuntimeItems))
            .is_none()
    );
    cx.update(|_, cx| {
        view.update(cx, |s, cx| {
            s.show_test_agent_table(true);
            assert!(s.agent_tool_outlet_current(UiSlot::AgentDetailsSections, Some("rpi")));
            assert!(!s.agent_tool_outlet_current(UiSlot::AgentDetailsSections, Some("foreign")));
            assert!(!selected(s, "panel-device"));
            cx.notify();
        })
    });
    cx.run_until_parked();
    for slot in AGENT {
        assert!(cx.debug_bounds(selector(slot)).is_some(), "{slot:?}");
    }
    cx.update(|_, cx| {
        view.update(cx, |s, cx| {
            s.desktop_plugins.set_archives(catalog(3, false, false));
            cx.notify();
        })
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        view.update(cx, |shell, cx| {
            for slot in AGENT {
                assert!(!shell.has_plugin_slot(slot));
                assert!(shell.plugin_outlet(slot, None, cx).is_none());
            }
        })
    });
    click(cx, UiSlot::AgentListActions);
    cx.update(|_, cx| assert!(!selected(view.read(cx), "panel-device")));
    cx.update(|_, cx| {
        view.update(cx, |s, cx| {
            s.show_test_agent_table(false);
            s.desktop_plugins.set_archives(catalog(4, true, false));
            cx.notify();
        })
    });
    cx.run_until_parked();
    click(cx, UiSlot::AgentListActions);
    cx.update(|_, cx| {
        let s = view.read(cx);
        assert!(!s.settings.open);
        assert!(selected(s, "panel-device"));
    });
}

#[gpui::test]
fn history_follows_the_current_online_session(cx: &mut gpui::TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let (view, cx) = window(cx, root.path());
    cx.update(|_, cx| {
        view.update(cx, |s, cx| {
            online(s);
            s.desktop_plugins.set_archives(catalog(2, true, false));
            s.session_context.open = true;
            let slot = UiSlot::AgentHistoryActions;
            assert!(s.agent_tool_outlet_current(slot, None));
            assert!(!s.agent_tool_outlet_current(slot, Some("session-id")));
            s.session = Some(1);
            assert!(!s.agent_tool_outlet_current(slot, None));
            s.session = Some(0);
            cx.notify();
        })
    });
    cx.run_until_parked();
    click(cx, UiSlot::AgentHistoryActions);
    cx.update(|_, cx| {
        let s = view.read(cx);
        assert!(selected(s, "panel-session"));
        assert!(!s.session_context.open);
    });
}

fn attach_report(s: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) {
    online(s);
    s.open_project_resource_settings(window, cx);
    let session = s.current_agent_session().unwrap().to_owned();
    let project = s.snapshot.projects[s.project.unwrap()].id.clone();
    let target = ProjectTarget {
        node: s.navigation_node_key(),
        project,
    };
    let state = serde_json::from_value(json!({"readiness":"verified","operations":[],"generation":"host","actual":{"modelEffectiveTools":["read",{"name":"write"}],"liveToolReview":true}})).unwrap();
    let capabilities = Overview {
        visible: true,
        details: true,
        observation: Some((s.node.clone().unwrap(), uuid::Uuid::new_v4())),
        access: Some(LiveAccessState {
            host_id: "host".into(),
            session_id: session.clone(),
            revision: 1,
            requests: vec![],
        }),
        ..Default::default()
    };
    s.resource_settings.editor = Some(Editor::Session(Box::new(Form {
        capabilities,
        target,
        session,
        name: "Test".into(),
        back: cx.focus_handle(),
        kind: NativeKind::Package,
        pending: None,
        baseline: Some(state),
        readback_failed: false,
        draft: empty_selection(),
        notice: None,
        import_status: None,
    })));
    s.enable_quick_resources();
    cx.notify();
}

#[gpui::test]
fn tool_controls_recheck_grants_connection_and_readback_before_navigation(
    cx: &mut gpui::TestAppContext,
) {
    let root = tempfile::tempdir().unwrap();
    let (view, cx) = window(cx, root.path());
    cx.update(|w, cx| {
        view.update(cx, |s, cx| {
            attach_report(s, w, cx);
            let form = s
                .resource_settings
                .editor
                .as_ref()
                .unwrap()
                .session()
                .unwrap();
            assert!(s.tool_extensions(form, cx).rows.is_none());
            let tools = s.observed_tools(form).unwrap();
            let key = tools.key.clone();
            let slot = UiSlot::ToolRegistryActions;
            assert!(s.agent_tool_outlet_current(slot, Some(&key)));
            assert!(!s.agent_tool_outlet_current(slot, None));
            s.session = Some(1);
            assert!(!s.agent_tool_outlet_current(slot, Some(&key)));
            s.session = Some(0);
            let original = s
                .node
                .replace(Node::share_test_node(&root.path().join("replacement")));
            assert!(!s.agent_tool_outlet_current(slot, Some(&key)));
            s.node = original;
            let form = s
                .resource_settings
                .editor
                .as_mut()
                .unwrap()
                .session_mut()
                .unwrap();
            // Legacy and failed readbacks cannot inherit a previous live observation.
            let generation = form.baseline.as_mut().unwrap().generation.take();
            assert!(!s.agent_tool_outlet_current(slot, Some(&key)));
            let form = s
                .resource_settings
                .editor
                .as_mut()
                .unwrap()
                .session_mut()
                .unwrap();
            form.baseline.as_mut().unwrap().generation = generation;
            form.readback_failed = true;
            assert!(!s.agent_tool_outlet_current(slot, Some(&key)));
            let form = s
                .resource_settings
                .editor
                .as_mut()
                .unwrap()
                .session_mut()
                .unwrap();
            form.readback_failed = false;
            form.capabilities.observation = Some((s.node.clone().unwrap(), uuid::Uuid::new_v4()));
            assert!(!s.agent_tool_outlet_current(slot, Some(&key)));
            s.desktop_plugins.set_archives(catalog(2, true, true));
            assert!(!selected(s, "panel-session"));
            cx.notify();
        })
    });
    cx.run_until_parked();
    for slot in SLOTS {
        assert!(cx.debug_bounds(selector(slot)).is_some(), "{slot:?}");
    }
    assert!(
        cx.debug_bounds("plugin-component/agent-kit/tool-schema-providers")
            .is_some()
    );
    cx.update(|_, cx| {
        view.update(cx, |s, cx| {
            s.desktop_plugins.set_archives(catalog(3, true, false));
            assert!(!selected(s, "panel-session"));
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds(selector(UiSlot::ToolTestActions)).is_none());
    click(cx, UiSlot::ToolRegistryActions);
    cx.update(|_, cx| {
        let s = view.read(cx);
        assert!(!s.settings.open);
        assert!(selected(s, "panel-session"));
    });
}
