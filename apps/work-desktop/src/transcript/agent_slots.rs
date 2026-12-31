//! Exercise the real transcript with a session-scoped, in-memory plugin.
use super::{Shell, UiSlot};
use crate::{
    data::{SessionFrame, Snapshot},
    shell::desktop_plugins::Store,
};
use gpui::{AppContext, px};
use serde_json::json;
use std::{sync::Arc, time::Instant};
use work_core::{RunPhase, RunProjection, SettlementOutcome};

fn plugin() -> Store {
    let mut contributions = vec![json!({"type":"ui", "slot":UiSlot::FloatingPanel,
        "scope":"session", "id":"panel", "title":"Inspect"})];
    for (id, slot) in [
        ("tree", UiSlot::ConversationSubagentTree),
        ("plan", UiSlot::ConversationPlanActions),
        ("goal", UiSlot::ConversationGoalStatus),
        ("tasks", UiSlot::ConversationTodoActions),
        ("artifacts", UiSlot::ConversationArtifactActions),
    ] {
        contributions.push(json!({"type":"ui", "slot":slot, "scope":"session", "id":id,
            "title":id, "action":{"type":"openPanel", "target":"panel"}}));
    }
    Store(
        serde_json::from_value(json!({"revision":1, "records":[{
            "enabled":true, "sha256":"b".repeat(64), "manifest":{
                "schemaVersion":2, "id":"test.agent-slots", "name":"Test", "version":"1.0.0",
                "engines":{"work":"*"}, "contributions":contributions
            }
        }]}))
        .unwrap(),
    )
}

fn frame() -> SessionFrame {
    let mut projection = RunProjection::new("dark");
    projection.phase = RunPhase::Settled(SettlementOutcome::Completed);
    let mut history = vec![
        json!({"entryId":"start", "role":"custom", "content":"Instructions",
        "data":{"customType":"goal", "display":true, "details":{"iteration":1, "title":"Test"}}}),
    ];
    for (id, name) in [
        ("child", "functions.delegate_task"),
        ("steps", "plan_mode_complete"),
        ("first", "todo"),
        ("latest", "functions.todo"),
        ("change", "edit"),
    ] {
        history.extend([
            json!({"entryId":format!("call-{id}"), "role":"assistant", "content":[
                {"type":"toolCall", "id":id, "name":name, "arguments":{"path":"test.rs"}}]}),
            json!({"entryId":format!("result-{id}"), "role":"toolResult", "toolCallId":id,
                "toolName":name, "isError":false, "content":"ok",
                "details":{"todos":[{"id":0, "text":"check", "status":"completed"}]}}),
        ]);
    }
    history.push(json!({"entryId":"answer", "role":"assistant", "content":[
        {"type":"text", "text":"Done"},
        {"type":"file", "name":"result.txt", "mimeType":"text/plain", "data":"b2s="}]}));
    SessionFrame {
        session_id: "dark".into(),
        history: Arc::new(history),
        message_page: Default::default(),
        projection,
        settlement: None,
        access: None,
        dialogs: vec![],
        pending_resume: false,
        event: "agent_settled".into(),
        tool_call_id: None,
        thinking_boundary: None,
        compaction_active: None,
        output_tokens: None,
        observed_at: Instant::now(),
    }
}

#[gpui::test]
fn agent_slots_follow_activity_folds_and_plugin_removal(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::updates::Updates::initialize(vec![], cx);
    });
    // GPUI debug bounds survive frame reuse, so each display mode needs a fresh window.
    for minimal in [false, true] {
        let root = tempfile::tempdir().unwrap();
        let (_, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| Shell::new(Snapshot::fixture(), None, window.appearance(), cx));
            crate::prepare_node_view(&view, window, cx, false);
            crate::Workbench::root(view, window, cx)
        });
        cx.simulate_resize(gpui::size(px(1200.), px(1200.)));
        let view = cx.update(|window, cx| {
            let view = crate::Workbench::from_window(window, cx)
                .unwrap()
                .read(cx)
                .active();
            view.update(cx, |shell, cx| {
                assert!(shell.uses_transcript_cache());
                shell.node = Some(crate::data::Node::share_test_node(root.path()));
                shell.desktop_plugins.set_archives(plugin());
                assert!(!shell.uses_transcript_cache());
                shell.preferences.minimal_activity = minimal;
                shell.preferences.compact = minimal;
                shell.preferences.expand_tool_activity = false;
                shell.apply_frame(shell.session.unwrap(), frame(), cx);
                cx.notify();
            });
            view
        });
        let check = |cx: &mut gpui::VisualTestContext, enabled: bool, folded: bool| {
            cx.run_until_parked();
            for selector in [
                "plugin-goal-status",
                "plugin-message-artifacts",
                "plugin-turn-artifacts",
            ] {
                assert_eq!(cx.debug_bounds(selector).is_some(), enabled, "{selector}");
            }
            for selector in [
                "plugin-agent-call-child",
                "plugin-agent-call-steps",
                "plugin-agent-call-latest",
            ] {
                assert_eq!(
                    cx.debug_bounds(selector).is_some(),
                    enabled && !folded,
                    "{selector}"
                );
            }
            assert!(cx.debug_bounds("plugin-agent-call-change").is_none());
            assert!(cx.debug_bounds("plugin-agent-call-first").is_none());
        };
        check(cx, true, minimal);
        if minimal {
            let button = cx.debug_bounds("process-summary").unwrap();
            cx.simulate_click(button.center(), Default::default());
            check(cx, true, false);
        }
        let controls = [
            "plugin-action/conversation.goal.status/test.agent-slots/goal",
            "plugin-action/conversation.subagent.tree/test.agent-slots/tree",
            "plugin-action/conversation.plan.actions/test.agent-slots/plan",
            "plugin-action/conversation.todo.actions/test.agent-slots/tasks",
            "plugin-action/conversation.artifact.actions/test.agent-slots/artifacts",
        ]
        .map(|selector| cx.debug_bounds(selector).expect(selector).center());
        cx.update(|_, cx| {
            view.update(cx, |shell, cx| {
                shell.desktop_plugins.set_archives(Store::default());
                assert!(shell.uses_transcript_cache());
                shell.repaint_transcript(cx);
                cx.notify();
            })
        });
        // GPUI 0.2 keeps debug bounds from previous frames. Check the actual
        // outlets after removal, then try every old on-screen hit target.
        cx.run_until_parked();
        cx.update(|_, cx| {
            let shell = view.read(cx);
            for slot in [
                UiSlot::ConversationSubagentTree,
                UiSlot::ConversationPlanActions,
                UiSlot::ConversationGoalStatus,
                UiSlot::ConversationTodoActions,
                UiSlot::ConversationArtifactActions,
            ] {
                assert!(!shell.has_plugin_slot(slot));
            }
        });
        for point in controls {
            cx.simulate_click(point, Default::default());
            cx.run_until_parked();
            cx.update(|_, cx| {
                assert!(
                    view.read(cx).desktop_plugin_panels()["panels"]
                        .as_array()
                        .unwrap()
                        .is_empty()
                )
            });
        }
    }
}
