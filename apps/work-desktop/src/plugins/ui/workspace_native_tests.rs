//! Exercise the real workbench, including the independent GPUI window.
use super::{Shell, UiSlot};
use crate::shell::{
    desktop_plugins::{HOST_VERSION, Store},
    workbench::Workbench,
};
use gpui::{Entity, VisualTestContext, px, size};
use serde_json::json;

fn fixture(cx: &mut gpui::TestAppContext) -> (&mut VisualTestContext, Entity<Shell>) {
    let cx = super::super::plugin_tabs_fixture(cx, false, false);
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
