use super::*;
use crate::shell::{
    desktop_plugins::Store,
    resource_settings::outlet_tests::{fixture, plugin},
    workbench::Workbench,
};
use gpui::{AppContext, Window};

fn open(shell: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) {
    shell.desktop_plugins.set_archives(plugin(&[
        UiSlot::WorkspaceSearchResultActions,
        UiSlot::CommandPalette,
    ]));
    shell.open_workbench_search(window, cx);
    let results = shell.workbench_search_results(window, cx);
    shell.refresh_plugin_search_targets(&results, cx);
}

fn key(shell: &Shell, matches: impl Fn(&Item) -> bool) -> String {
    shell
        .workbench_search
        .targets
        .as_ref()
        .unwrap()
        .rows
        .iter()
        .find(|(_, item)| matches(item))
        .unwrap()
        .0
        .clone()
}

#[gpui::test]
fn search_actions_expose_only_kind_and_retain_only_the_clicked_row(cx: &mut gpui::TestAppContext) {
    let (view, cx) = fixture(cx);
    cx.update(|window, cx| view.update(cx, |shell, cx| open(shell, window, cx)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("workspace-result-row-0").is_some());
    cx.update(|window, cx| {
        view.update(cx, |shell, cx| {
            let before = (shell.project, shell.session, shell.navigation_revision);
            let session = key(shell, |item| matches!(item, Item::Session(..)));
            let project = key(shell, |item| matches!(item, Item::Project(..)));
            let command = key(shell, |item| matches!(item, Item::Command(_)));
            let plugin = key(shell, |item| matches!(item, Item::Plugin(_)));
            for (reference, kind) in [
                (&session, "session"),
                (&project, "project"),
                (&command, "command"),
                (&plugin, "plugin"),
            ] {
                assert!(uuid::Uuid::parse_str(reference).is_ok());
                assert_eq!(
                    shell.plugin_search_target(reference, cx),
                    Some(json!({"kind":kind}))
                );
            }
            assert!(!shell.retain_plugin_search_target("workbench.settings.open", cx));
            assert!(shell.retain_plugin_search_target(&plugin, cx));
            assert!(!shell.retain_plugin_search_target(&session, cx));
            shell.close_workbench_search(window, cx);
            assert_eq!(
                shell.plugin_search_target(&plugin, cx),
                Some(json!({"kind":"plugin"}))
            );
            assert!(shell.plugin_search_target(&session, cx).is_none());
            assert!(!shell.retain_plugin_search_target(&plugin, cx));
            assert_eq!(
                before,
                (shell.project, shell.session, shell.navigation_revision)
            );
            open(shell, window, cx);
            assert!(shell.plugin_search_target(&plugin, cx).is_none());
            let current = key(shell, |item| matches!(item, Item::Project(..)));
            shell.close_workbench_search(window, cx);
            assert!(shell.plugin_search_target(&current, cx).is_none());
        })
    });
}

#[gpui::test]
fn stale_query_selection_connection_grant_and_timeout_fail_closed(cx: &mut gpui::TestAppContext) {
    let (view, cx) = fixture(cx);
    cx.update(|window, cx| {
        view.update(cx, |shell, cx| {
            shell.node = Some(Node::column_test_node());
            shell.observe_remote_health(true, shell.remote_health_revision(), cx);
            open(shell, window, cx);
            let old = key(shell, |item| matches!(item, Item::Project(..)));
            shell.search.set_value("rpi-work");
            assert!(!shell.retain_plugin_search_target(&old, cx));
            let results = shell.workbench_search_results(window, cx);
            shell.refresh_plugin_search_targets(&results, cx);
            let project = key(shell, |item| matches!(item, Item::Project(..)));
            assert_ne!(project, old);
            shell.search.set_value("pi-rust"); // set_value resets the input revision
            assert!(shell.plugin_search_target(&project, cx).is_none());
            shell.close_workbench_search(window, cx);
            for change in ["navigation", "reconnect", "revoked", "timeout"] {
                open(shell, window, cx);
                let id = key(shell, |item| matches!(item, Item::Command(_)));
                assert!(shell.retain_plugin_search_target(&id, cx));
                shell.close_workbench_search(window, cx);
                assert_eq!(
                    shell.plugin_search_target(&id, cx),
                    Some(json!({"kind":"command"}))
                );
                match change {
                    "navigation" => shell.navigation_revision += 1,
                    "reconnect" => shell.node = Some(Node::column_test_node()),
                    "revoked" => shell.desktop_plugins.set_archives(Store::default()),
                    "timeout" => {
                        shell.workbench_search.targets.as_mut().unwrap().phase =
                            Phase::Closed(Instant::now())
                    }
                    _ => unreachable!(),
                }
                assert!(shell.plugin_search_target(&id, cx).is_none(), "{change}");
            }
            shell.node = None;
        })
    });
}

#[gpui::test]
fn remote_result_is_bound_to_its_original_owner_and_record(cx: &mut gpui::TestAppContext) {
    let (view, cx) = fixture(cx);
    cx.update(|window, cx| {
        let bench = Workbench::from_window(window, cx).unwrap();
        let remote = cx.new(|cx| {
            Shell::new(
                crate::data::Snapshot::fixture(),
                None,
                window.appearance(),
                cx,
            )
        });
        bench.update(cx, |bench, cx| bench.add(remote.clone(), cx));
        let remote_id = remote.entity_id();
        for reconnect in [false, true] {
            remote.update(cx, |shell, cx| {
                shell.node = Some(Node::column_test_node());
                shell.observe_remote_health(true, shell.remote_health_revision(), cx);
            });
            let reference = view.update(cx, |shell, cx| {
                open(shell, window, cx);
                let id = key(
                    shell,
                    |item| matches!(item, Item::Session(owner, 0, ..) if *owner == remote_id),
                );
                assert!(shell.retain_plugin_search_target(&id, cx));
                shell.close_workbench_search(window, cx);
                assert_eq!(
                    shell.plugin_search_target(&id, cx),
                    Some(json!({"kind":"session"}))
                );
                id
            });
            remote.update(cx, |shell, _| {
                if reconnect {
                    shell.node = Some(Node::column_test_node());
                } else {
                    shell.snapshot.sessions[0].id = "replacement".into();
                }
            });
            assert!(view.read(cx).plugin_search_target(&reference, cx).is_none());
            assert_eq!(bench.read(cx).active().entity_id(), view.entity_id());
        }
        remote.update(cx, |shell, _| shell.node = None);
    });
}

#[gpui::test]
fn locating_commands_and_plugins_only_focuses_the_exact_row(cx: &mut gpui::TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let (view, cx) = fixture(cx);
    cx.update(|window, cx| {
        view.update(cx, |shell, _| {
            shell.node = Some(Node::share_test_node(root.path()));
        });
        for command in [true, false] {
            let location = view.update(cx, |shell, cx| {
                open(shell, window, cx);
                let reference = key(shell, |item| {
                    if command {
                        matches!(item, Item::Command("workbench.settings.open"))
                    } else {
                        matches!(item, Item::Plugin(_))
                    }
                });
                assert!(shell.search_location(&reference, window, cx).is_none());
                assert!(shell.retain_plugin_search_target(&reference, cx));
                shell.close_workbench_search(window, cx);
                shell.search_location(&reference, window, cx).unwrap()
            });
            location.show(window, cx);
            view.update(cx, |shell, cx| {
                assert!(shell.workbench_search.open);
                assert!(shell.search.buffer.text.is_empty());
                assert!(!shell.settings.open);
                assert!(!shell.plugin_ui.dock_open(UiSlot::FloatingPanel));
                let rows = shell.workbench_search_results(window, cx);
                let index = rows.iter().position(|row| {
                    if command {
                        matches!(row.target, Target::Command(cmd) if cmd.id == "workbench.settings.open")
                    } else {
                        matches!(row.target, Target::Plugin(_))
                    }
                }).unwrap();
                assert!(shell.workbench_search.result_focus[index].is_focused(window));
                shell.close_workbench_search(window, cx);
            });
        }
    });
}

#[gpui::test]
fn location_rejects_missing_remote_identity_offline_and_replaced_owner(
    cx: &mut gpui::TestAppContext,
) {
    let root = tempfile::tempdir().unwrap();
    let (view, cx) = fixture(cx);
    cx.update(|window, cx| {
        view.update(cx, |shell, _| {
            shell.node = Some(Node::share_test_node(root.path()))
        });
        let remote = cx.new(|cx| {
            Shell::new(
                crate::data::Snapshot::fixture(),
                None,
                window.appearance(),
                cx,
            )
        });
        Workbench::from_window(window, cx)
            .unwrap()
            .update(cx, |bench, cx| bench.add(remote.clone(), cx));
        remote.update(cx, |shell, cx| {
            shell.node = Some(Node::column_test_node());
            shell.observe_remote_health(true, shell.remote_health_revision(), cx);
        });
        let retain = |shell: &mut Shell, window: &mut Window, cx: &mut Context<Shell>| {
            open(shell, window, cx);
            let reference = key(
                shell,
                |item| matches!(item,Item::Project(owner,0,..) if *owner==remote.entity_id()),
            );
            assert!(shell.retain_plugin_search_target(&reference, cx));
            shell.close_workbench_search(window, cx);
            reference
        };
        let reference = view.update(cx, |shell, cx| retain(shell, window, cx));
        assert!(
            view.read(cx)
                .search_location(&reference, window, cx)
                .is_none()
        );
        remote.update(cx, |shell, _| {
            shell.snapshot.node_id = Some("remote-owner".into())
        });
        let reference = view.update(cx, |shell, cx| retain(shell, window, cx));
        let location = view
            .read(cx)
            .search_location(&reference, window, cx)
            .unwrap();
        assert_eq!(location.remotes.len(), 1);
        assert_eq!(location.remotes[0].1, "remote-owner");
        remote.update(cx, |shell, cx| {
            shell.observe_remote_health(false, shell.remote_health_revision(), cx)
        });
        assert!(
            view.read(cx)
                .search_location(&reference, window, cx)
                .is_none()
        );
        remote.update(cx, |shell, cx| {
            shell.observe_remote_health(true, shell.remote_health_revision(), cx);
            shell.node = Some(Node::column_test_node());
        });
        assert!(
            view.read(cx)
                .search_location(&reference, window, cx)
                .is_none()
        );
        remote.update(cx, |shell, _| shell.node = None);
    });
}

fn check_workspace_entry(cx: &mut gpui::TestAppContext, slot: UiSlot, selector: &'static str) {
    let (view, cx) = fixture(cx);
    cx.simulate_resize(gpui::size(gpui::px(1440.), gpui::px(1150.)));
    cx.run_until_parked();
    assert!(cx.debug_bounds(selector).is_none());
    cx.update(|window, cx| {
        view.update(cx, |shell, cx| {
            let store = plugin(&[slot]);
            store.records()[0]
                .manifest
                .validate(crate::shell::desktop_plugins::HOST_VERSION)
                .unwrap();
            shell.desktop_plugins.set_archives(store);
            match slot {
                UiSlot::WorkspaceWelcomeSections => shell.open_project_welcome(0, window, cx),
                UiSlot::WorkspaceProfileActions => {
                    shell
                        .desktop_settings_section("settings-general", window, cx)
                        .unwrap();
                }
                UiSlot::WorkspaceCommandProviders => {
                    shell.open_workbench_search(window, cx);
                    shell.search.set_value("unmatched-private-query");
                }
                UiSlot::WorkspaceActivitybarItems => (),
                _ => unreachable!(),
            }
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds(selector).is_some(), "{slot:?}");
    cx.update(|_, cx| {
        view.update(cx, |shell, cx| {
            shell.desktop_plugins.set_archives(Store::default());
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds(selector).is_none());
    assert!(cx.debug_bounds("floating-plugin").is_none());
    cx.update(|_, cx| {
        view.update(cx, |shell, cx| {
            let mut reinstalled = plugin(&[slot]);
            reinstalled.0.revision = 2;
            shell.desktop_plugins.set_archives(reinstalled);
            cx.notify();
        })
    });
    cx.run_until_parked();
    let bounds = cx.debug_bounds(selector).unwrap();
    let mut click = bounds.center();
    if slot == UiSlot::WorkspaceActivitybarItems {
        click.x = click.x.min(
            cx.debug_bounds("workspace-activity-items")
                .unwrap()
                .center()
                .x,
        );
    }
    cx.simulate_click(click, Default::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("floating-plugin").is_some(), "{slot:?}");
    cx.update(|_, cx| {
        let shell = view.read(cx);
        assert!(!shell.workbench_search.open && !shell.settings_plugin_open());
        assert!(shell.plugin_ui.dock_open(UiSlot::FloatingPanel));
    });
}

#[gpui::test]
fn activitybar_item_opens_device_panel(cx: &mut gpui::TestAppContext) {
    check_workspace_entry(
        cx,
        UiSlot::WorkspaceActivitybarItems,
        "plugin-action/workspace.activitybar.items/test.resources/entry-0",
    );
}

#[gpui::test]
fn project_welcome_section_opens_device_panel(cx: &mut gpui::TestAppContext) {
    check_workspace_entry(
        cx,
        UiSlot::WorkspaceWelcomeSections,
        "plugin-action/workspace.welcome.sections/test.resources/entry-0",
    );
}

#[gpui::test]
fn workspace_profile_opens_panel_from_general_settings(cx: &mut gpui::TestAppContext) {
    check_workspace_entry(
        cx,
        UiSlot::WorkspaceProfileActions,
        "plugin-action/workspace.profile.actions/test.resources/entry-0",
    );
}

#[gpui::test]
fn workspace_commands_open_panel_even_without_search_matches(cx: &mut gpui::TestAppContext) {
    check_workspace_entry(
        cx,
        UiSlot::WorkspaceCommandProviders,
        "plugin-action/workspace.command.providers/test.resources/entry-0",
    );
}
