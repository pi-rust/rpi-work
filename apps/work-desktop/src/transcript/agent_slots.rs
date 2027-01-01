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
        "tool/../local",
        "question/https://example.invalid",
        "tool/{\"command\":\"private\"}",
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

fn execution_window(
    cx: &mut gpui::TestAppContext,
    slots: impl IntoIterator<Item = (&'static str, UiSlot)>,
    update: SessionFrame,
    expanded: bool,
    check: impl FnOnce(&mut gpui::VisualTestContext, gpui::Entity<Shell>),
) {
    let root = tempfile::tempdir().unwrap();
    let (_, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| Shell::new(Snapshot::fixture(), None, window.appearance(), cx));
        crate::prepare_node_view(&view, window, cx, false);
        crate::Workbench::root(view, window, cx)
    });
    cx.simulate_resize(gpui::size(px(1200.), px(1500.)));
    let view = cx.update(|window, cx| {
        let view = crate::Workbench::from_window(window, cx)
            .unwrap()
            .read(cx)
            .active();
        view.update(cx, |shell, cx| {
            shell.node = Some(crate::data::Node::share_test_node(root.path()));
            shell.desktop_plugins.set_archives(slot_plugin(slots));
            shell.preferences.compact = true;
            shell.preferences.minimal_activity = false;
            shell.preferences.expand_tool_activity = expanded;
            shell.apply_frame(shell.session.unwrap(), update, cx);
            cx.notify();
        });
        view
    });
    cx.run_until_parked();
    check(cx, view);
}

fn open_execution_panel(
    cx: &mut gpui::VisualTestContext,
    view: &gpui::Entity<Shell>,
    selector: &'static str,
) {
    let button = cx.debug_bounds(selector).expect(selector);
    cx.simulate_click(button.center(), Default::default());
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert_eq!(
            view.read(cx).desktop_plugin_panels()["panels"][0]["selected"],
            true
        );
    });
}

#[gpui::test]
fn execution_slots_follow_completed_calls_turns_and_canonical_replies(
    cx: &mut gpui::TestAppContext,
) {
    use UiSlot::*;
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::updates::Updates::initialize(vec![], cx);
    });
    let slots = [
        ("agent", ConversationAgentHeader),
        ("manage", ConversationAgentActions),
        ("error", ConversationToolError),
        ("start", ConversationTurnHeader),
        ("changes", ConversationTurnChanges),
        ("save", ConversationCheckpointActions),
        ("pass", ConversationHandoffActions),
        ("rate", ConversationResponseRating),
    ];
    let mut update = frame();
    let mut history = vec![json!({"role":"user","entryId":"first","content":"First"})];
    for (id, name, action, failed) in [
        ("worker", "functions.delegate_task", "run", false),
        ("save", "functions.durable", "checkpoint", false),
        ("peek", "durable", "status", false),
        ("unsaved", "durable", "checkpoint", true),
        ("preview", "agent_flow", "plan", false),
        ("write", "edit", "edit", false),
    ] {
        history.extend([
            json!({"role":"assistant", "entryId":format!("call-{id}"), "content":[
                {"type":"toolCall", "id":id,"name":name,"arguments":{"action":action,"path":"file.rs"}}]}),
            json!({"role":"toolResult","entryId":format!("result-{id}"),"toolCallId":id,"toolName":name,"isError":failed,"content":"ok"}),
        ]);
    }
    history.extend([
        json!({"role":"assistant","entryId":"reply","content":[{"type":"text","text":"One"},{"type":"text","text":"Two"}]}),
        json!({"role":"user","entryId":"second","content":"Second"}),
        json!({"role":"assistant","entryId":"bad-calls","content":[
            {"type":"toolCall","id":"bad","name":"subagent","arguments":{}},
            {"type":"toolCall","id":"failed-edit","name":"edit","arguments":{"path":"file.rs"}}]}),
        json!({"role":"toolResult","entryId":"bad-result","toolCallId":"bad","toolName":"subagent","isError":true,"content":"private diagnostic"}),
        json!({"role":"toolResult","entryId":"failed-result","toolCallId":"failed-edit","toolName":"edit","isError":true,"content":"error"}),
    ]);
    update.history = Arc::new(history);
    execution_window(cx, slots, update, false, |cx, view| {
        for selector in [
            "plugin-conversation/conversation.agent.header/tool/worker",
            "plugin-conversation/conversation.agent.actions/tool/worker",
            "plugin-conversation/conversation.tool.error/tool/bad",
            "plugin-conversation/conversation.turn.header/user/first",
            "plugin-conversation/conversation.turn.header/user/second",
            "plugin-conversation/conversation.turn.changes/user/first",
            "plugin-conversation/conversation.checkpoint.actions/tool/save",
            "plugin-conversation/conversation.handoff.actions/tool/worker",
            "plugin-conversation/conversation.response.rating/text/reply-text-1",
        ] {
            assert!(cx.debug_bounds(selector).is_some(), "{selector}");
        }
        for selector in [
            "plugin-conversation/conversation.agent.header/tool/write",
            "plugin-conversation/conversation.tool.error/tool/worker",
            "plugin-conversation/conversation.turn.changes/user/second",
            "plugin-conversation/conversation.checkpoint.actions/tool/peek",
            "plugin-conversation/conversation.checkpoint.actions/tool/unsaved",
            "plugin-conversation/conversation.agent.actions/tool/preview",
            "plugin-conversation/conversation.handoff.actions/tool/preview",
            "plugin-conversation/conversation.handoff.actions/tool/bad",
            "plugin-conversation/conversation.response.rating/text/reply-text-0",
        ] {
            assert!(cx.debug_bounds(selector).is_none(), "{selector}");
        }
        open_execution_panel(
            cx,
            &view,
            "plugin-action/conversation.checkpoint.actions/test.agent-slots/save",
        );
    });
}

#[gpui::test]
fn execution_slots_follow_live_calls_and_the_arguments_tab(cx: &mut gpui::TestAppContext) {
    use work_core::{MessageBlock, ToolStatus};
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::updates::Updates::initialize(vec![], cx);
    });
    let slots = [
        ("args", UiSlot::ConversationToolArguments),
        ("active", UiSlot::ConversationToolRunning),
        ("error", UiSlot::ConversationToolError),
        ("rate", UiSlot::ConversationResponseRating),
    ];
    for expanded in [false, true] {
        let mut update = frame();
        update.history = Arc::new(vec![
            json!({"role":"user","entryId":"prompt","content":"Go"}),
        ]);
        update.event = "tool_execution_start".into();
        update.projection.phase = RunPhase::Tool;
        update.projection.blocks = vec![
            MessageBlock::Text {
                id: "partial".into(),
                text: "Pending".into(),
            },
            MessageBlock::ToolCall {
                id: "active".into(),
                name: "bash".into(),
                arguments: json!({"command":"private input"}).to_string(),
                output: String::new(),
                status: ToolStatus::Running,
            },
        ];
        execution_window(cx, slots, update, expanded, |cx, view| {
            let args = "plugin-conversation/conversation.tool.arguments/tool/active";
            assert!(cx.debug_bounds(args).is_none());
            assert!(
                cx.debug_bounds("plugin-conversation/conversation.tool.running/tool/active")
                    .is_some()
            );
            assert!(
                cx.debug_bounds("plugin-action/conversation.response.rating/test.agent-slots/rate")
                    .is_none()
            );
            assert!(
                cx.debug_bounds("plugin-action/conversation.tool.error/test.agent-slots/error")
                    .is_none()
            );
            if expanded {
                let tabs = cx
                    .debug_bounds("tool-tabs/expanded/tool/tool/active")
                    .unwrap();
                let tab = cx.debug_bounds("tool-tab/arguments").unwrap();
                assert!(tabs.contains(&tab.center()));
                cx.simulate_click(tab.center(), Default::default());
                cx.run_until_parked();
                assert!(cx.debug_bounds(args).is_some());
                open_execution_panel(
                    cx,
                    &view,
                    "plugin-action/conversation.tool.arguments/test.agent-slots/args",
                );
            } else {
                // The initial fixture also has a tool card. GPUI retains bounds for
                // retired rows, so check the tab bar of this live call specifically.
                assert!(cx.debug_bounds("tool-tabs/tool/active").is_none());
                assert!(
                    cx.debug_bounds("tool-tabs/expanded/tool/tool/active")
                        .is_none()
                );
                open_execution_panel(
                    cx,
                    &view,
                    "plugin-action/conversation.tool.running/test.agent-slots/active",
                );
                cx.update(|_, cx| view.update(cx, check_settled_call));
            }
        });
    }
}

// A persisted result supersedes the retained running projection. GPUI keeps
// old bounds, so inspect the current model and the newly rendered outlets.
fn check_settled_call(shell: &mut Shell, cx: &mut gpui::Context<Shell>) {
    use work_viewmodel::conversation::transcript_view::ActivityItem;
    let mut settled = frame();
    let active = shell.runtime.frame.as_ref().unwrap();
    settled.history = Arc::clone(&active.history);
    settled.projection.blocks = active.projection.display_snapshot().blocks;
    Arc::make_mut(&mut settled.history).extend([
        json!({"role":"assistant","entryId":"call","content":[{"type":"toolCall","id":"active","name":"bash","arguments":{"command":"private input"}}]}),
        json!({"role":"toolResult","entryId":"result","toolCallId":"active","toolName":"bash","isError":false,"content":"ok"}),
    ]);
    shell.apply_frame(shell.session.unwrap(), settled, cx);
    let mut calls = shell
        .transcript
        .rows
        .iter()
        .flat_map(|row| match row {
            crate::shell::Row::Activity { items, .. } => items.as_slice(),
            _ => &[],
        })
        .filter_map(|item| match item {
            ActivityItem::Tool { block, .. } => Some(block),
            _ => None,
        });
    let call = calls.next().unwrap();
    assert_eq!(call.id, "active");
    assert_eq!(call.status, "completed");
    assert!(calls.next().is_none());
    assert!(
        shell
            .tool_call_outlets(call, &shell.transcript.history, cx)
            .is_none()
    );
}

#[gpui::test]
fn execution_slots_follow_pending_questions_and_the_side_panel(cx: &mut gpui::TestAppContext) {
    use work_core::{AgentDescriptor, CapabilitySet, TransportIdentity};
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::updates::Updates::initialize(vec![], cx);
    });
    let slots = [
        ("ask", UiSlot::ConversationQuestionActions),
        ("side", UiSlot::ConversationBtwActions),
    ];
    for modal in [false, true] {
        let mut update = frame();
        update.history = Arc::new(vec![
            json!({"role":"user","entryId":"start","content":"Go"}),
        ]);
        update.projection.phase = RunPhase::AwaitingInput;
        update.event = "dialog".into();
        update.access = Some(work_client::SessionAccess {
            descriptor: AgentDescriptor {
                identity: TransportIdentity::new("rpi", None, "rpc"),
                capabilities: CapabilitySet::http_default(),
            },
            supported_commands: vec![],
            snapshot_limit: true,
            dialog_reply: true,
            prompt_content: None,
        });
        let ui = if modal {
            json!({"kind":"input","question":"Private question"})
        } else {
            json!({"purpose":"question","kind":"selector","question":"Choose","options":[{"title":"A"},{"title":"B"}]})
        };
        update
            .dialogs
            .push(serde_json::from_value(json!({"requestId":"request-1", "ui":ui})).unwrap());
        execution_window(cx, slots, update, false, |cx, view| {
            assert!(
                cx.debug_bounds(
                    "plugin-conversation/conversation.question.actions/question/request-1"
                )
                .is_some()
            );
            let side = "plugin-conversation/conversation.btw.actions/btw";
            assert!(cx.debug_bounds(side).is_none());
            cx.update(|_, cx| {
                let shell = view.read(cx);
                assert_eq!(shell.question.is_some(), modal);
                assert!(shell.uses_transcript_cache());
            });
            if modal {
                open_execution_panel(
                    cx,
                    &view,
                    "plugin-action/conversation.question.actions/test.agent-slots/ask",
                );
            } else {
                // No execute_command capability. The local error panel is still a real side panel.
                cx.update(|_, cx| {
                    view.update(cx, |shell, cx| {
                        shell.submit_btw_draft("private question".into(), cx)
                    })
                });
                cx.run_until_parked();
                assert!(cx.debug_bounds(side).is_some());
                open_execution_panel(
                    cx,
                    &view,
                    "plugin-action/conversation.btw.actions/test.agent-slots/side",
                );
            }
            cx.update(|_, cx| {
                let shell = view.read(cx);
                assert_eq!(shell.runtime.frame.as_ref().unwrap().dialogs.len(), 1);
                assert!(!shell.btw_command_pending());
            });
        });
    }
}

fn message_cards(revision: u64, digest: &str) -> Store {
    let mut manifest: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../examples/work-plugin-message-cards/plugin.json"
    ))
    .unwrap();
    manifest["engines"]["work"] = json!(crate::shell::desktop_plugins::HOST_VERSION);
    Store(
        serde_json::from_value(json!({"revision":revision,"records":[{
            "enabled":true,"sha256":digest.repeat(64),"manifest":manifest
        }]}))
        .unwrap(),
    )
}

fn install_cards(cx: &mut gpui::VisualTestContext, view: &gpui::Entity<Shell>, store: Store) {
    cx.update(|_, cx| {
        view.update(cx, |shell, cx| {
            shell.desktop_plugins.set_archives(store);
            shell.repaint_transcript(cx);
            cx.notify();
        })
    });
    cx.run_until_parked();
}

#[gpui::test]
fn message_cards_mount_sort_fold_and_release_with_the_session(cx: &mut gpui::TestAppContext) {
    use crate::frame_probe::painted;
    const TASKS: &str = "message-card/example.message-cards/tasks/user/first";
    const CHECKS: &str = "message-card/example.message-cards/checks/text/reply-text-0";
    const TREND: &str = "message-card/example.message-cards/trend/text/reply-text-0";
    fn click(cx: &mut gpui::VisualTestContext, id: &'static str) {
        let bounds = crate::frame_probe::bounds(cx, id).expect(id);
        cx.simulate_click(bounds.center(), Default::default());
        cx.run_until_parked();
    }
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::updates::Updates::initialize(vec![], cx);
    });
    let mut update = frame();
    update.history = Arc::new(vec![
        json!({"role":"user","entryId":"first","content":"Test"}),
        json!({"role":"assistant","entryId":"reply","content":[{"type":"text","text":"Plain response"}]}),
    ]);
    execution_window(cx, [], update, false, |cx, view| {
        assert!(!painted(cx, TASKS));
        let draft = |shell: &Shell| {
            shell
                .drafts
                .get(&shell.draft_key())
                .map(|d| (d.input.text.clone(), d.input.revision))
        };
        let before = cx.update(|_, cx| draft(view.read(cx)));
        install_cards(cx, &view, message_cards(2, "a"));
        assert!(painted(cx, TASKS));
        assert!(painted(cx, CHECKS));
        assert!(!painted(
            cx,
            "message-card/example.message-cards/tasks/text/reply-text-0"
        ));
        assert!(!painted(cx, "plugin-grid-row-0"));
        click(cx, "message-card/example.message-cards/summary/user/first");
        assert!(painted(cx, "pivot-count-0-5"));
        click(cx, "pivot-group-0");
        click(cx, "pivot-next");
        assert!(painted(cx, "pivot-row-4"));
        click(cx, CHECKS);
        assert!(!painted(cx, "pivot-row-4"));
        assert!(painted(cx, "plugin-grid-row-0"));
        let top = |cx: &mut gpui::VisualTestContext, id: &'static str| {
            crate::frame_probe::bounds(cx, id).expect(id).top()
        };
        assert!(top(cx, "plugin-grid-row-0") < top(cx, "plugin-grid-row-2"));
        click(cx, "message-sort-0");
        click(cx, "message-sort-0");
        assert!(top(cx, "plugin-grid-row-2") < top(cx, "plugin-grid-row-0"));
        click(cx, "message-sort-0");
        assert!(top(cx, "plugin-grid-row-0") < top(cx, "plugin-grid-row-2"));
        click(cx, TREND);
        assert!(!painted(cx, "plugin-grid-row-0"));
        assert!(
            cx.debug_bounds("plugin-component/example.message-cards/trend")
                .is_some()
        );
        click(cx, TASKS);
        assert!(painted(cx, "plugin-tree-1"));
        click(cx, "plugin-tree-0");
        assert!(!painted(cx, "plugin-tree-1"));
        click(cx, TASKS);
        assert!(!painted(cx, "plugin-tree-0"));
        click(cx, TASKS);
        assert!(painted(cx, "plugin-tree-1"));
        // A replacement can have the same registry revision in a refreshed snapshot.
        install_cards(cx, &view, message_cards(2, "b"));
        assert!(!painted(cx, "plugin-tree-0"));
        click(cx, TASKS);
        install_cards(cx, &view, message_cards(3, "b"));
        assert!(!painted(cx, "plugin-tree-0"));
        let old = crate::frame_probe::bounds(cx, TASKS).unwrap().center();
        install_cards(cx, &view, Store::default());
        assert!(!painted(cx, TASKS));
        cx.simulate_click(old, Default::default());
        cx.run_until_parked();
        cx.update(|_, cx| {
            let shell = view.read(cx);
            assert!(shell.uses_transcript_cache());
            assert!(!shell.message_card_expanded(0));
            assert_eq!(before, draft(shell));
            assert_eq!(shell.transcript.rows.len(), 2);
        });
        install_cards(cx, &view, message_cards(4, "c"));
        click(cx, TASKS);
        assert!(painted(cx, "plugin-tree-0"));
        cx.update(|_, cx| {
            view.update(cx, |shell, cx| {
                shell.change_session(None, cx);
                assert!(!shell.message_card_expanded(0));
            })
        });
        cx.run_until_parked();
        assert!(!painted(cx, TASKS));
    });
}

#[gpui::test]
fn message_cards_only_mount_visible_rows_and_preserve_legacy_templates(
    cx: &mut gpui::TestAppContext,
) {
    use crate::frame_probe::painted;
    const FIRST: &str = "message-card/example.message-cards/tasks/user/u0";
    const LAST: &str = "message-card/example.message-cards/tasks/user/u99";
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::updates::Updates::initialize(vec![], cx);
    });
    let mut update = frame();
    update.history = Arc::new((0..100).map(|i| json!({"role":"user","entryId":format!("u{i}"),"content":format!("Message {i}")})).collect());
    execution_window(cx, [], update, false, |cx, view| {
        install_cards(cx, &view, message_cards(2, "a"));
        cx.update(|_, cx| {
            view.update(cx, |shell, cx| {
                shell.show_latest_messages();
                shell.repaint_transcript(cx);
                cx.notify();
            })
        });
        cx.run_until_parked();
        assert!(!painted(cx, FIRST));
        assert!(painted(cx, LAST));
        cx.update(|_, cx| {
            view.update(cx, |shell, cx| {
                let t = &shell.transcript;
                t.reading.jump_to_row(&t.scroll, t.rows[0].key().to_owned());
                shell.repaint_transcript(cx);
                cx.notify();
            })
        });
        cx.run_until_parked();
        assert!(painted(cx, FIRST));
        assert!(!painted(cx, LAST));
    });
    let mut old = frame();
    old.history = Arc::new(vec![
        json!({"role":"user","entryId":"one","content":"Legacy"}),
    ]);
    execution_window(cx, [], old, false, |cx, view| {
        let store = Store(serde_json::from_value(json!({"revision":2,"records":[{
            "enabled":true,"sha256":"a".repeat(64),"manifest":{
                "schemaVersion":2,"id":"test.template","name":"Template","version":"1.0.0","engines":{"work":"*"},"contributions":[
                    {"type":"ui","id":"panel","slot":"workspace.floating.panel","scope":"session","title":"Detail"},
                    {"type":"ui","id":"legacy","slot":"conversation.message.renderer","scope":"session","tool":"user","title":"Legacy","text":"{{text}}","action":{"type":"openPanel","target":"panel"}}
                ]}
        }]})).unwrap());
        install_cards(cx, &view, store);
        open_execution_panel(cx, &view, "card/test.template/legacy/user/one");
    });
}
