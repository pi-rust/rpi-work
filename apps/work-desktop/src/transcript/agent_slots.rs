//! Exercise the real transcript with a session-scoped, in-memory plugin.
use super::{Shell, UiSlot, conversation_row_key};
use crate::{
    data::{SessionFrame, Snapshot},
    shell::desktop_plugins::Store,
};
use gpui::{AppContext, px};
use serde_json::json;
use std::{sync::Arc, time::Instant};
use work_core::{RunPhase, RunProjection, SettlementOutcome};

fn plugin() -> Store {
    slot_plugin([
        ("tree", UiSlot::ConversationSubagentTree),
        ("plan", UiSlot::ConversationPlanActions),
        ("goal", UiSlot::ConversationGoalStatus),
        ("tasks", UiSlot::ConversationTodoActions),
        ("artifacts", UiSlot::ConversationArtifactActions),
    ])
}

fn slot_plugin(slots: impl IntoIterator<Item = (&'static str, UiSlot)>) -> Store {
    let mut contributions = vec![json!({"type":"ui", "slot":UiSlot::FloatingPanel,
        "scope":"session", "id":"panel", "title":"Inspect"})];
    for (id, slot) in slots {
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

#[test]
fn conversation_keys_keep_row_identity_without_forwarding_paths_or_urls() {
    for key in [
        "user/prompt",
        "text/reply-text-0",
        "compaction/row/3",
        "failure/settlement",
    ] {
        assert_eq!(conversation_row_key(key), Some(key));
    }
    for key in [
        "user/",
        "user//private/example",
        "text/https://example.invalid",
        "failure/raw detail",
    ] {
        assert_eq!(conversation_row_key(key), None);
    }
}

#[gpui::test]
fn conversation_slots_follow_search_and_real_run_state(cx: &mut gpui::TestAppContext) {
    use crate::shell::transcript::RowChange;
    use work_core::MessageBlock;

    let slots = [
        ("find", UiSlot::ConversationSearchActions),
        ("sources", UiSlot::ConversationSearchProviders),
        ("save", UiSlot::ConversationBookmarks),
        ("note", UiSlot::ConversationAnnotations),
        ("refs", UiSlot::ConversationReferences),
        ("cite", UiSlot::ConversationCitations),
        ("translate", UiSlot::ConversationTranslation),
        ("compact", UiSlot::ConversationCompactionAfter),
        ("recover", UiSlot::ConversationErrorActions),
        ("stream", UiSlot::ConversationStreamingStatus),
    ];
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::updates::Updates::initialize(vec![], cx);
    });
    // Use fresh debug bounds for each phase. Both frames have assistant text.
    for failed in [false, true] {
        let root = tempfile::tempdir().unwrap();
        let (_, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| Shell::new(Snapshot::fixture(), None, window.appearance(), cx));
            crate::prepare_node_view(&view, window, cx, false);
            crate::Workbench::root(view, window, cx)
        });
        cx.simulate_resize(gpui::size(px(1200.), px(1000.)));
        let view = cx.update(|window, cx| {
            let view = crate::Workbench::from_window(window, cx)
                .unwrap()
                .read(cx)
                .active();
            view.update(cx, |shell, cx| {
                shell.node = Some(crate::data::Node::share_test_node(root.path()));
                shell.desktop_plugins.set_archives(slot_plugin(slots));
                assert!(!shell.uses_transcript_cache());
                let mut update = frame();
                update.history = Arc::new(vec![
                    json!({"role":"compactionSummary", "entryId":"record", "summary":"Summary"}),
                    json!({"role":"user", "entryId":"question", "content":"private needle"}),
                ]);
                update.projection.blocks.push(MessageBlock::Text {
                    id: "reply".into(),
                    text: "partial reply".into(),
                });
                if failed {
                    update.projection.phase = RunPhase::Settled(SettlementOutcome::Failed);
                    update.projection.settlement_error = Some("private diagnostic".into());
                } else {
                    update.event = "message_update".into();
                    update.projection.phase = RunPhase::Text;
                }
                shell.apply_frame(shell.session.unwrap(), update, cx);
                cx.notify();
            });
            view
        });
        cx.run_until_parked();
        let selector = |slot: UiSlot, key: &str| {
            format!("plugin-conversation/{}/{key}", slot.wire_name()).leak() as &'static str
        };
        for (id, slot) in slots {
            let (key, expected) = match slot {
                UiSlot::ConversationSearchActions | UiSlot::ConversationSearchProviders => {
                    ("", false)
                }
                UiSlot::ConversationErrorActions => ("failure/settlement", failed),
                UiSlot::ConversationStreamingStatus => ("text/reply", !failed),
                UiSlot::ConversationCompactionAfter => ("compaction/record", true),
                _ => {
                    assert!(
                        cx.debug_bounds(selector(slot, "user/question")).is_some(),
                        "{id}"
                    );
                    ("text/reply", true)
                }
            };
            assert_eq!(
                cx.debug_bounds(selector(slot, key)).is_some(),
                expected,
                "{id}"
            );
        }
        cx.update(|window, cx| {
            view.update(cx, |shell, cx| {
                shell.open_transcript_search(window, cx);
                shell.transcript.search.input.buffer.replace(None, "needle");
                shell.refresh_transcript_search(RowChange::None);
                assert!(shell.transcript.search.active_row().is_some());
            })
        });
        cx.run_until_parked();
        let find = cx
            .debug_bounds(selector(UiSlot::ConversationSearchActions, ""))
            .unwrap();
        let sources = cx
            .debug_bounds(selector(UiSlot::ConversationSearchProviders, ""))
            .unwrap();
        cx.simulate_click(
            if failed { find } else { sources }.center(),
            Default::default(),
        );
        cx.run_until_parked();
        cx.update(|_, cx| {
            view.update(cx, |shell, cx| {
                assert_eq!(shell.desktop_plugin_panels()["panels"][0]["selected"], true);
                shell.desktop_plugins.set_archives(Store::default());
                assert!(shell.uses_transcript_cache());
                for row in &shell.transcript.rows {
                    assert!(shell.conversation_row_outlets(row, cx).is_none());
                }
            })
        });
    }
}
