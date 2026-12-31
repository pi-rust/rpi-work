use super::*;
#[gpui::test]
#[ignore = "run via tests/e2e/plugin-project-worker.py with an isolated desktop and runtime"]
fn live_project_worker(cx: &mut gpui::TestAppContext) {
    use crate::shell::{desktop_plugins, workbench::Workbench};
    use gpui::prelude::*;
    use std::time::{Duration, Instant};
    let id = "example.readme-watch";
    let (snapshot, node) = Node::project_worker_fixture();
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
        4
    } else {
        3
    };
    for round in 0..2 {
        begin(cx);
        cx.simulate_prompt_answer("启动");
        let start = Instant::now();
        let mut approvals = 0;
        loop {
            cx.run_until_parked();
            if cx.has_pending_prompt() {
                approvals += 1;
                assert!(approvals <= expected);
                cx.simulate_prompt_answer("允许一次");
            }
            if cx.update(|_, cx| {
                view.read(cx).plugin_ui.workers.get(id).is_some_and(|run| {
                    run.logs
                        .borrow()
                        .iter()
                        .any(|line| line == "worker verified")
                })
            }) {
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
        assert_eq!(approvals, expected);
        assert!(has_update(cx));
        if round == 0 {
            cx.update(|_, cx| {
                view.update(cx, |shell, _| {
                    shell.plugin_ui.suspend_scoped_inspector(false)
                })
            });
        } else {
            Store::revoke_inspector_grants(&record).unwrap();
            assert!(Store::admit_project_call(&record, work_plugin_api::SET_UI_ITEMS).is_err());
            assert!(Store::admit_project_call(&record, "desktop.state.get").is_err());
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
