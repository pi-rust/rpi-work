use super::*;

#[gpui::test]
fn worker_scope_rejects_replacement_connections_and_old_navigation(cx: &mut gpui::TestAppContext) {
    use crate::shell::workbench::Workbench;
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    let cx = super::super::super::plugin_tabs_fixture(cx, false, false);
    cx.update(|window, cx| {
        let view = Workbench::from_window(window, cx)
            .unwrap()
            .read(cx)
            .active();
        view.update(cx, |shell, cx| {
            let node = Node::share_test_node(first.path());
            shell.node = Some(node.clone());
            shell.project = Some(0);
            let project = &shell.snapshot.projects[0];
            let owner = ProjectPanel {
                plugin: "example.worker".into(),
                digest: "a".repeat(64),
                revision: shell.desktop_plugins.archives.revision,
                project: project.id.clone(),
                root: project.path.clone(),
            };
            let navigation = shell.navigation_revision;
            assert!(current(shell, &owner, &node, navigation));
            assert!(!shell.worker_action_available(&owner.plugin));
            shell.dispatch_worker_action(
                &owner.plugin,
                "refresh",
                UiSlot::WorkspaceTitlebarActions,
                None,
                cx,
            );
            assert!(shell.plugin_ui.workers.is_empty());
            shell.node = Some(Node::share_test_node(second.path()));
            assert!(!current(shell, &owner, &node, navigation));
            shell.node = Some(node.clone());
            shell.navigation_revision = navigation.wrapping_add(1);
            assert!(!current(shell, &owner, &node, navigation));
        });
    });
}

#[gpui::test]
#[ignore = "run via tests/e2e/plugin-project-worker.py with an isolated desktop and runtime"]
fn live_project_worker(cx: &mut gpui::TestAppContext) {
    use crate::shell::{desktop_plugins, workbench::Workbench};
    use gpui::prelude::*;
    use std::time::{Duration, Instant};
    let id = "example.readme-watch";
    let (snapshot, node) = Node::project_worker_fixture();
    // unittest discovery rejects a project without tests. Supply an actual
    // offline assertion for the scheduled job whose receipt is observed below.
    std::fs::write(std::path::Path::new(&snapshot.projects[0].path).join("test_worker.py"),
        "import unittest\nfrom pathlib import Path\nclass Worker(unittest.TestCase):\n    def test_resource(self):\n        self.assertEqual(Path('README.md').read_text(), 'fixture')\n").unwrap();
    let store = Store::load().unwrap();
    let registry_revision = store.revision;
    let record = store
        .records()
        .iter()
        .find(|r| r.manifest.id == id)
        .unwrap()
        .clone();
    assert!(
        Store::admit_inspector_call(store.revision, id, &record.sha256, "desktop.files.read")
            .is_err()
    );
    assert!(Store::admit_project_call(&record, "desktop.files.read").is_ok());
    assert!(Store::admit_project_call(&record, "desktop.files.save").is_err());
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::updates::Updates::initialize(vec![], cx);
    });
    let executor = cx.executor();
    let (_, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| {
            let mut shell = Shell::new(snapshot, None, window.appearance(), cx);
            shell.node = Some(node);
            shell.project = Some(0);
            shell
                .desktop_plugins
                .set_archives(desktop_plugins::Store(store));
            shell
        });
        crate::prepare_node_view(&view, window, cx, false);
        Workbench::root(view, window, cx)
    });
    let view = cx.update(|window, cx| {
        Workbench::from_window(window, cx)
            .unwrap()
            .read(cx)
            .active()
    });
    let has_update = |cx: &mut gpui::VisualTestContext| {
        cx.update(|_, cx| {
            use super::super::super::Key;
            let shell = view.read(cx);
            let binding = shell
                .plugin_binding(work_plugin_api::UiScope::Project)
                .unwrap();
            let key = Key {
                plugin: id.into(),
                contribution: "watch".into(),
            };
            shell
                .live_presentation(&key, &binding)
                .and_then(|item| item.label.as_deref())
                == Some("Watching")
        })
    };
    assert!(
        Store::admit_inspector_call(
            registry_revision,
            id,
            &record.sha256,
            work_plugin_api::SET_UI_ITEMS
        )
        .is_err()
    );
    assert!(Store::admit_project_call(&record, work_plugin_api::SET_UI_ITEMS).is_ok());
    for action in [
        OBSERVE_LIFECYCLE,
        OBSERVE_CORRELATED,
        RECEIVE_UI_ACTION,
        REPORT_UI_ACTION,
    ] {
        assert!(Store::admit_project_call(&record, action).is_ok());
        assert!(
            Store::admit_inspector_call(registry_revision, id, &record.sha256, action).is_err()
        );
    }
    let mut old_grants = record.clone();
    assert!(
        old_grants
            .inspector_grants
            .remove("background.host.observeCorrelated")
    );
    assert!(
        old_grants
            .inspector_grants
            .contains("background.host.observeLifecycle")
    );
    assert!(Store::admit_project_call(&old_grants, OBSERVE_CORRELATED).is_err());
    assert!(!cx.update(|_, cx| view.read(cx).worker_action_available(id)));
    let imported = cx.update(|_, cx| {
        let project = &view.read(cx).snapshot.projects[0];
        crate::data::plugin_sessions::persistent::seed_previous(&record, &project.id, &project.path)
    });
    for confirm in [false, true] {
        cx.update(|window, cx| {
            view.update(cx, |shell, cx| {
                shell.import_plugin_data(&record, window, cx)
            })
        });
        cx.run_until_parked();
        let answer = cx.update(|_, cx| {
            if confirm {
                view.read(cx).tr("导入", "Import")
            } else {
                view.read(cx).tr("取消", "Cancel")
            }
        });
        assert!(cx.has_pending_prompt());
        cx.simulate_prompt_answer(answer);
        cx.run_until_parked();
        assert_eq!(imported.exists(), confirm);
    }
    let begin = |cx: &mut gpui::VisualTestContext| {
        cx.update(|window, cx| {
            view.update(cx, |shell, cx| {
                shell.toggle_project_worker(id, false, window, cx)
            })
        });
        cx.run_until_parked();
        assert!(cx.has_pending_prompt());
    };
    begin(cx);
    cx.simulate_prompt_answer("取消");
    cx.run_until_parked();
    assert!(!cx.update(|_, cx| view.read(cx).project_worker_active(id)));
    assert!(!has_update(cx));
    let expected = if std::env::var("SESSION_TOOLS_EXPECTED").as_deref() == Ok("1") {
        5
    } else {
        4
    };
    for round in 0..2 {
        begin(cx);
        cx.simulate_prompt_answer("启动");
        let start = Instant::now();
        let mut approvals = 0;
        let mut dispatched = false;
        let mut correlated = false;
        let mut tracked = false;
        let mut replaced = false;
        let mut cancelled = false;
        let logged = |cx: &mut gpui::VisualTestContext, expected: &str| {
            cx.update(|_, cx| {
                view.read(cx)
                    .plugin_ui
                    .workers
                    .get(id)
                    .is_some_and(|run| run.logs.borrow().iter().any(|line| line == expected))
            })
        };
        loop {
            cx.run_until_parked();
            if cx.has_pending_prompt() {
                approvals += 1;
                assert!(approvals <= expected);
                cx.simulate_prompt_answer("允许一次");
            }
            if !dispatched && logged(cx, "subscriptions ready") {
                cx.update(|window, cx| {
                    view.update(cx, |shell, cx| {
                        use super::super::super::ActionTarget;
                        let slot = UiSlot::WorkspaceTitlebarActions;
                        assert!(shell.worker_action_available(id));
                        let diagnostics = shell.desktop_plugin_slots(Some(id)).unwrap();
                        assert_eq!(diagnostics["workerAction"]["state"], "eligible");
                        let action = diagnostics["contributions"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .find(|row| row["id"] == "refresh")
                            .unwrap();
                        assert_eq!(action["granted"], true);
                        assert_eq!(action["state"], "eligible");
                        assert!(!shell.worker_action_available("example.other"));
                        let node = shell.node.take();
                        assert!(!shell.worker_action_available(id));
                        shell.record_plugin_event(Lifecycle::TurnFailed);
                        shell.dispatch_worker_action(id, "refresh", slot, None, cx);
                        shell.node = node;
                        shell.dispatch_worker_action(id, "watch", slot, None, cx);
                        assert!(shell.worker_action_available(id));
                        // Replace the subscription before the first click's admission can return.
                        shell.dispatch_worker_action(id, "refresh", slot, Some("stale"), cx);
                        assert!(!shell.worker_action_available(id));
                        shell.plugin_ui.workers.get_mut(id).unwrap().actions =
                            Some(Actions::default());
                        let mut entries = shell.context_actions(
                            slot,
                            ActionTarget::Outlet {
                                instance: Some("fixture-key".into()),
                            },
                        );
                        let (_, action, enabled) = entries.pop().unwrap();
                        assert!(enabled);
                        shell.run_context_action(action, window, cx);
                        assert!(!shell.worker_action_available(id));
                        shell.dispatch_worker_action(id, "refresh", slot, None, cx);
                        for _ in 0..65 {
                            shell.record_plugin_event(Lifecycle::FileSaved);
                        }
                    })
                });
                dispatched = true;
                executor.advance_clock(LIFECYCLE_INTERVAL);
            }
            if !tracked && logged(cx, "tracking ready") {
                cx.update(|_, cx| {
                    view.update(cx, |shell, cx| {
                        assert_eq!(shell.tracked_worker_action_count(id), Some(0));
                        shell.dispatch_worker_action(
                            id,
                            "refresh",
                            UiSlot::WorkspaceTitlebarActions,
                            Some("tracked-key"),
                            cx,
                        );
                    })
                });
                tracked = true;
            }
            if !replaced && logged(cx, "replace tracking") {
                cx.update(|_, cx| {
                    view.update(cx, |shell, cx| {
                        // Change the subscription while cancellation admission is still in flight.
                        let (old, _) = shell.pending_worker_action(id).unwrap();
                        shell.cancel_worker_action(id, &old, cx);
                        let run = shell.plugin_ui.workers.get_mut(id).unwrap();
                        run.actions = Actions::subscribe(
                            json!({"subscribe":true,"track":true}),
                            &run.binding.record,
                        )
                        .unwrap();
                        shell.dispatch_worker_action(
                            id,
                            "refresh",
                            UiSlot::WorkspaceTitlebarActions,
                            Some("tracked-key"),
                            cx,
                        );
                    })
                });
                replaced = true;
            }
            if !cancelled && logged(cx, "progress ready") {
                executor.advance_clock(ACTION_INTERVAL);
                cx.run_until_parked();
                cx.update(|_, cx| {
                    view.update(cx, |shell, cx| {
                        let (invocation, progress) = shell.pending_worker_action(id).unwrap();
                        assert_eq!(progress, Some(34));
                        let diagnostics = shell.desktop_plugin_slots(Some(id)).unwrap();
                        assert_eq!(diagnostics["workerAction"]["pending"], 1);
                        assert_eq!(diagnostics["workerAction"]["lastReceipt"], "progress");
                        assert!(!diagnostics.to_string().contains(&invocation));
                        assert!(!diagnostics.to_string().contains("tracked-key"));
                        assert!(shell.worker_action_available(id));
                        shell.dispatch_worker_action(
                            id,
                            "refresh",
                            UiSlot::WorkspaceTitlebarActions,
                            Some("tracked-key"),
                            cx,
                        );
                        assert!(shell.worker_action_available(id));
                        shell.cancel_worker_action(id, "stale", cx);
                        assert!(shell.pending_worker_action(id).is_some());
                        shell.cancel_worker_action(id, &invocation, cx);
                        shell.cancel_worker_action(id, &invocation, cx);
                        assert!(shell.pending_worker_action(id).is_none());
                    })
                });
                cancelled = true;
            }
            if !correlated && logged(cx, "correlation ready") {
                cx.update(|_, cx| {
                    view.update(cx, |shell, _| {
                        let old = shell.session;
                        let mut session = crate::data::Snapshot::fixture().sessions.remove(0);
                        session.id = "private-session".into();
                        session.project_id = shell.snapshot.projects[0].id.clone();
                        let index = shell.snapshot.sessions.len();
                        shell.snapshot.sessions.push(session);
                        shell.session = Some(index);
                        let mut foreign = super::super::lifecycle::test_frame("agent_start", None);
                        foreign.session_id = "foreign".into();
                        shell.record_plugin_frame(index, &foreign);
                        for (kind, call) in [
                            ("agent_start", None),
                            ("tool_execution_start", Some(("private-a", "read"))),
                            (
                                "tool_execution_start",
                                Some(("private-b", "functions.delegate_task")),
                            ),
                            (
                                "tool_execution_end",
                                Some(("private-b", "functions.delegate_task")),
                            ),
                            ("tool_execution_end", Some(("private-a", "read"))),
                            ("agent_settled", None),
                        ] {
                            let frame = super::super::lifecycle::test_frame(kind, call);
                            shell.record_plugin_frame(index, &frame);
                        }
                        shell.session = old;
                        shell.snapshot.sessions.pop();
                    })
                });
                correlated = true;
                executor.advance_clock(LIFECYCLE_INTERVAL);
            }
            if logged(cx, "worker verified") {
                break;
            }
            assert!(
                start.elapsed() < Duration::from_secs(14),
                "Worker round {round} failed, approvals={approvals}, state={:?}",
                cx.update(|_, cx| {
                    let shell = view.read(cx);
                    (
                        shell
                            .finish_notice
                            .as_ref()
                            .map(|(text, _)| text.to_string()),
                        shell
                            .plugin_ui
                            .workers
                            .get(id)
                            .map(|run| run.logs.borrow().clone()),
                    )
                })
            );
            std::thread::sleep(Duration::from_millis(15));
        }
        assert!(dispatched && correlated && tracked && replaced && cancelled);
        assert!(cx.update(|_, cx| {
            let shell = view.read(cx);
            let run = shell.plugin_ui.workers.get(id).unwrap();
            !shell.worker_action_available(id)
                && run.actions.is_none()
                && (run.activity.is_some() == (round == 1))
                && (run.binding.stream.borrow().is_some() == (round == 1))
        }));
        assert_eq!(approvals, expected);
        assert!(has_update(cx));
        if round == 0 {
            cx.update(|_, cx| {
                view.update(cx, |shell, _| {
                    shell.plugin_ui.suspend_scoped_inspector(false)
                })
            });
        } else {
            // Revoke after enqueue but before the correlated batch's admission check.
            cx.update(|_, cx| {
                view.update(cx, |shell, _| {
                    shell.record_plugin_event(Lifecycle::FileSaved)
                })
            });
            Store::revoke_inspector_grants(&record).unwrap();
            assert!(Store::admit_project_call(&record, OBSERVE_CORRELATED).is_err());
            executor.advance_clock(LIFECYCLE_INTERVAL);
            assert!(Store::admit_project_call(&record, work_plugin_api::SET_UI_ITEMS).is_err());
            assert!(Store::admit_project_call(&record, "desktop.state.get").is_err());
            assert!(Store::admit_project_call(&record, OBSERVE_LIFECYCLE).is_err());
            assert!(Store::admit_project_call(&record, RECEIVE_UI_ACTION).is_err());
            assert!(Store::admit_project_call(&record, REPORT_UI_ACTION).is_err());
            let deadline = Instant::now() + Duration::from_secs(4);
            while cx.update(|_, cx| view.read(cx).project_worker_active(id)) {
                assert!(Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(20));
                cx.run_until_parked();
            }
        }
        assert!(!cx.update(|_, cx| view.read(cx).project_worker_active(id)));
        assert!(!has_update(cx));
    }
}
