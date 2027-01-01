//! Exercise the real workbench, including the independent GPUI window.
use super::{Shell, UiSlot};
use crate::shell::{
    desktop_plugins::{HOST_VERSION, Store},
    workbench::Workbench,
};
use gpui::{AppContext as _, Entity, VisualTestContext, px, size};
use serde_json::json;

fn fixture(cx: &mut gpui::TestAppContext) -> (&mut VisualTestContext, Entity<Shell>) {
    install_contributions(super::super::plugin_tabs_fixture(cx, false, false))
}

// Activation in prepare_node_view starts a disk registry refresh. Menu tests
// exercise the real Workbench root with only the in-memory catalog instead.
fn menu_fixture(cx: &mut gpui::TestAppContext) -> (&mut VisualTestContext, Entity<Shell>) {
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::updates::Updates::initialize(vec![], cx);
        crate::window_menu::install(cx);
    });
    let (_, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| {
            Shell::new(
                crate::data::Snapshot::fixture(),
                None,
                window.appearance(),
                cx,
            )
        });
        Workbench::root(view, window, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    assert!(cx.cx.read(|cx| crate::window_menu::snapshot(cx).is_none()));
    install_contributions(cx)
}

fn install_contributions(cx: &mut VisualTestContext) -> (&mut VisualTestContext, Entity<Shell>) {
    assert!(cx.debug_bounds("workspace.window").is_none());
    let mut contributions = vec![
        json!({"type":"ui", "slot":"workspace.center.tabs", "id":"overview", "title":"Overview"}),
    ];
    for (index, slot) in [
        UiSlot::WorkspaceTitlebarActions,
        UiSlot::WorkspaceWindow,
        UiSlot::WorkspaceModal,
        UiSlot::WorkspaceDrawer,
        UiSlot::WorkspaceSplitActions,
        UiSlot::WorkspaceLayoutPresets,
        UiSlot::WorkspaceDashboardCards,
        UiSlot::WorkspaceWelcomeSections,
        UiSlot::WorkspaceQuickpickProviders,
        UiSlot::WorkspaceSearchResultActions,
        UiSlot::WorkspaceActivitybarItems,
        UiSlot::WorkspaceNotificationItems,
    ]
    .into_iter()
    .enumerate()
    {
        contributions.push(
            json!({"type":"ui", "slot":slot, "id":format!("entry-{index}"), "title":"Show",
            "action":{"type":"openPanel", "target":"overview"}}),
        );
    }
    let store = Store(serde_json::from_value(json!({"revision":2,"records":[{
        "manifest":{"schemaVersion":2,"id":"workspace-native","name":"Workspace","version":"1.0.0",
            "engines":{"work":HOST_VERSION},"contributions":contributions},
        "enabled":true,"sha256":"a".repeat(64)
    }]})).unwrap());
    store.records()[0].manifest.validate(HOST_VERSION).unwrap();
    let view = cx.update(|window, cx| {
        let view = Workbench::from_window(window, cx)
            .unwrap()
            .read(cx)
            .active();
        view.update(cx, |shell, cx| {
            shell.desktop_plugins.set_archives(store);
            cx.notify();
        });
        view
    });
    cx.run_until_parked();
    (cx, view)
}

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("missing {selector}"));
    cx.simulate_click(bounds.center(), Default::default());
    cx.run_until_parked();
}

#[gpui::test]
fn independent_window_is_unique_and_expires_with_the_binding(cx: &mut gpui::TestAppContext) {
    let (cx, view) = fixture(cx);
    let parent = cx.update(|window, _| window.window_handle());
    click(cx, "workspace.window");
    let child = cx
        .windows()
        .into_iter()
        .find(|handle| *handle != parent)
        .unwrap();
    let mut panel = VisualTestContext::from_window(child, &cx.cx);
    assert!(panel.debug_bounds("workspace-native-window").is_some());
    panel.update(|window, cx| assert!(Workbench::from_window(window, cx).is_none()));
    click(cx, "workspace.window");
    assert_eq!(cx.windows().len(), 2);
    panel.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), 1);
    click(cx, "workspace.window");
    cx.update(|_, cx| {
        view.update(cx, |shell, cx| {
            shell.navigation_revision += 1;
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), 1);
    assert!(cx.windows().contains(&parent));
}

#[gpui::test]
fn native_dialog_drawer_and_notifications_block_background_and_close(
    cx: &mut gpui::TestAppContext,
) {
    let (cx, view) = fixture(cx);
    for (width, slot) in [
        (1440., "workspace.modal"),
        (540., "workspace.drawer"),
        (540., "workspace.notification.items"),
    ] {
        cx.simulate_resize(size(px(width), px(650.)));
        cx.run_until_parked();
        click(cx, slot);
        let bounds = cx.debug_bounds("workspace-native-panel").unwrap();
        assert!(bounds.left() >= px(0.) && bounds.right() <= px(width));
        cx.update(|_, cx| {
            assert!(!view.read(cx).native_surface_unobscured());
            assert!(!view.read(cx).search_input_open());
        });
        if slot == "workspace.modal" {
            assert!(bounds.right() < px(width));
            cx.simulate_keystrokes("escape");
        } else {
            assert_eq!(bounds.right(), px(width));
            click(cx, "workspace-native-close");
        }
        cx.run_until_parked();
        cx.update(|window, cx| {
            view.update(cx, |shell, cx| {
                assert!(shell.workspace_native_panel(window, cx).is_none())
            })
        });
        cx.update(|_, cx| assert!(view.read(cx).navigation_keyboard_enabled()));
    }
    click(cx, "workspace.drawer");
    cx.update(|_, cx| {
        view.update(cx, |shell, cx| {
            shell.desktop_plugins.set_archives(Store::default());
            cx.notify();
        })
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        view.update(cx, |shell, cx| {
            assert!(shell.workspace_native_panel(window, cx).is_none());
            assert!(!shell.has_plugin_slot(UiSlot::WorkspaceDrawer));
        })
    });
}

#[gpui::test]
fn workspace_controls_follow_search_visibility(cx: &mut gpui::TestAppContext) {
    let (cx, view) = fixture(cx);
    assert!(cx.debug_bounds("workspace-title-actions").is_some());
    assert!(cx.debug_bounds("workspace-activity-items").is_some());
    assert!(cx.debug_bounds("workspace-quickpick").is_none());
    cx.update(|window, cx| view.update(cx, |shell, cx| shell.open_workbench_search(window, cx)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("workspace-quickpick").is_some());
    assert!(cx.debug_bounds("workspace-result-row-0").is_some());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("workspace-quickpick").is_none());
}

#[gpui::test]
fn window_menu_routes_grouped_host_commands_and_localizes(cx: &mut gpui::TestAppContext) {
    use crate::{shell::settings::Locale, window_menu};
    use gpui::MenuItem;
    let (cx, view) = menu_fixture(cx);
    for (locale, title, views, activity) in [
        (Locale::EnUs, "Window", "Plugin views", "Workspace activity"),
        (Locale::ZhCn, "窗口", "插件视图", "工作区活动"),
    ] {
        cx.update(|_, cx| {
            view.update(cx, |shell, cx| {
                shell.preferences.locale = locale;
                cx.notify();
            })
        });
        cx.run_until_parked();
        cx.cx.update(|cx| {
            let (menu, _) = window_menu::snapshot(cx).unwrap();
            let native = menu.native();
            assert_eq!(native.name.as_ref(), title);
            let [MenuItem::Submenu(first), MenuItem::Submenu(second)] = native.items.as_slice()
            else {
                panic!("missing native menu groups")
            };
            assert_eq!(first.name.as_ref(), views);
            assert_eq!(second.name.as_ref(), activity);
            assert_eq!(first.items.len(), 3);
            assert_eq!(second.items.len(), 1);
            let MenuItem::Action { action, name, .. } = &first.items[1] else {
                panic!("missing dialog action")
            };
            assert_ne!(name.as_ref(), "Show");
            assert!(cx.is_action_available(action.as_ref()));
            cx.dispatch_action(action.as_ref());
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("workspace-native-panel").is_some());
        cx.update(|_, cx| assert!(!view.read(cx).plugin_ui.dock_open(UiSlot::CenterTabs)));
        click(cx, "plugin-action/workspace.modal/workspace-native/entry-2");
        cx.update(|_, cx| {
            view.update(cx, |shell, cx| {
                assert!(shell.plugin_ui.dock_open(UiSlot::CenterTabs));
                shell.plugin_ui.close_dock(UiSlot::CenterTabs);
                cx.notify();
            })
        });
        cx.run_until_parked();
    }
}

#[gpui::test]
fn window_menu_rejects_unknown_removed_and_retired_targets(cx: &mut gpui::TestAppContext) {
    use crate::window_menu::{dispatch, snapshot};
    let (cx, view) = menu_fixture(cx);
    let original = cx.cx.read(|cx| snapshot(cx).unwrap().1);
    cx.cx.update(|cx| {
        dispatch(original, UiSlot::WorkspaceTitlebarActions, cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("workspace-native-panel").is_none());
    cx.cx.update(|cx| {
        dispatch(original, UiSlot::WorkspaceWindow, cx);
        view.update(cx, |shell, cx| {
            shell.navigation_revision += 1;
            cx.notify();
        });
    });
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), 1);
    let (retired, mut store) = cx.cx.read(|cx| {
        (
            snapshot(cx).unwrap().1,
            view.read(cx).desktop_plugins.archives.clone(),
        )
    });
    assert_ne!(retired, original);
    cx.update(|_, cx| {
        view.update(cx, |shell, cx| {
            shell.desktop_plugins.set_archives(Store::default());
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert!(cx.cx.read(|cx| snapshot(cx).is_none()));
    cx.cx
        .update(|cx| dispatch(retired, UiSlot::WorkspaceWindow, cx));
    store.0.revision += 1;
    cx.update(|_, cx| {
        view.update(cx, |shell, cx| {
            shell.desktop_plugins.set_archives(store);
            cx.notify();
        })
    });
    cx.run_until_parked();
    cx.cx
        .update(|cx| dispatch(retired, UiSlot::WorkspaceWindow, cx));
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), 1);
    cx.cx
        .update(|cx| dispatch(snapshot(cx).unwrap().1, UiSlot::WorkspaceWindow, cx));
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), 2);
}

#[gpui::test]
fn window_toolbar_routes_to_owner_and_respects_obscured_workbench(cx: &mut gpui::TestAppContext) {
    let (cx, view) = menu_fixture(cx);
    let parent = cx.update(|window, _| window.window_handle());
    click(cx, "workspace.window");
    let child = cx.windows().into_iter().find(|w| *w != parent).unwrap();
    let mut panel = VisualTestContext::from_window(child, &cx.cx);
    panel.simulate_resize(size(px(340.), px(320.)));
    panel.run_until_parked();
    let toolbar = panel.debug_bounds("workspace-window-toolbar").unwrap();
    let close = panel.debug_bounds("workspace-window-close").unwrap();
    assert!(close.right() <= toolbar.right() && toolbar.right() <= px(340.));
    const ACTION: &str = "plugin-action/workspace.window/workspace-native/entry-1";
    click(cx, "workspace.modal");
    click(&mut panel, ACTION);
    cx.update(|_, cx| {
        assert!(!view.read(cx).plugin_ui.dock_open(UiSlot::CenterTabs));
        assert!(view.read(cx).workbench_search.native.is_some());
    });
    click(cx, "workspace-native-close");
    click(&mut panel, ACTION);
    cx.update(|_, cx| assert!(view.read(cx).plugin_ui.dock_open(UiSlot::CenterTabs)));
    panel.update(|window, _| window.activate_window());
    panel.run_until_parked();
    click(&mut panel, "workspace-window-owner");
    assert_eq!(
        cx.cx.read(|cx| cx.active_window().map(|w| w.window_id())),
        Some(parent.window_id())
    );
    click(&mut panel, "workspace-window-close");
    assert_eq!(cx.windows().len(), 1);
    assert!(cx.windows().contains(&parent));
}
