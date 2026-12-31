//! Offline coverage through the real workbench and host callbacks.
use super::{Shell, Workbench};
use crate::shell::desktop_plugins::{HOST_VERSION, Store};
use gpui::{AppContext as _, Entity, VisualTestContext, px, size};
use serde_json::json;
use work_plugin_api::UiSlot;

fn fixture(cx: &mut gpui::TestAppContext) -> (&mut VisualTestContext, Entity<Shell>) {
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::updates::Updates::initialize(vec![], cx);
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
        crate::prepare_node_view(&view, window, cx, false);
        Workbench::root(view, window, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("tray.menu").is_none());
    assert!(cx.debug_bounds("dismiss-startup-notices").is_none());
    let mut contributions = vec![
        json!({"type":"ui","id":"overview","title":"Overview","slot":"workspace.center.tabs","scope":"device"}),
    ];
    for (id, slot) in [
        ("menu", UiSlot::TrayMenu),
        ("status", UiSlot::TrayStatusItems),
        ("notice", UiSlot::NotificationActions),
        ("startup", UiSlot::WorkspaceStartupItems),
        ("review", UiSlot::WorkspaceShutdownReview),
        ("recover", UiSlot::WorkspaceRecoveryActions),
        ("keys", UiSlot::WorkspaceShortcutGroups),
        ("recent", UiSlot::WorkspaceRecentItems),
        ("global", UiSlot::WorkspaceGlobalStatus),
        ("search", UiSlot::SettingsSearchProviders),
    ] {
        contributions.push(json!({"type":"ui","slot":slot,"id":id,"title":"Show","scope":"device","action":{"type":"openPanel","target":"overview"}}));
    }
    let store = Store(
        serde_json::from_value(json!({"revision":2,"records":[{
            "manifest":{"schemaVersion":2,"id":"system-demo","name":"System demo","version":"1.0.0",
            "engines":{"work":HOST_VERSION},"contributions":contributions},
            "enabled":true,"sha256":"a".repeat(64)
        }]}))
        .unwrap(),
    );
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

pub(super) fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("missing {selector}"));
    cx.simulate_click(bounds.center(), Default::default());
    cx.run_until_parked();
}

pub(super) fn expect_navigation(cx: &mut VisualTestContext, view: &Entity<Shell>) {
    cx.update(|_, cx| {
        view.update(cx, |shell, cx| {
            assert!(shell.plugin_ui.dock_open(UiSlot::CenterTabs));
            assert!(!shell.settings_plugin_open());
            assert!(shell.workbench_search.native.is_none());
            shell.plugin_ui.close_dock(UiSlot::CenterTabs);
            cx.notify();
        })
    });
    cx.run_until_parked();
}

#[gpui::test]
fn system_callbacks_require_a_second_gesture_and_expire_on_removal(cx: &mut gpui::TestAppContext) {
    let (cx, view) = fixture(cx);
    cx.update(|_, cx| view.update(cx, |_, cx| cx.defer(Workbench::open_tray_actions)));
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert!(view.read(cx).workbench_search.native.is_some());
        assert!(!view.read(cx).plugin_ui.dock_open(UiSlot::CenterTabs));
    });
    click(cx, "plugin-action/tray.menu/system-demo/menu");
    expect_navigation(cx, &view);
    click(cx, "tray.menu");
    click(cx, "plugin-action/tray.status.items/system-demo/status");
    expect_navigation(cx, &view);
    cx.update(|_, cx| view.update(cx, |_, cx| cx.defer(Workbench::open_notification_actions)));
    cx.run_until_parked();
    click(cx, "plugin-action/notification.actions/system-demo/notice");
    expect_navigation(cx, &view);
    click(cx, "tray.menu");
    cx.update(|_, cx| {
        view.update(cx, |shell, cx| {
            shell.desktop_plugins.set_archives(Store::default());
            cx.notify();
        })
    });
    cx.run_until_parked();
    cx.update(|_, cx| view.update(cx, |_, cx| cx.defer(Workbench::open_tray_actions)));
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert!(view.read(cx).workbench_search.native.is_none());
        assert!(!view.read(cx).plugin_ui.dock_open(UiSlot::CenterTabs));
    });
}

#[gpui::test]
fn startup_status_recent_recovery_and_optional_review_are_reachable(cx: &mut gpui::TestAppContext) {
    let (cx, view) = fixture(cx);
    cx.simulate_resize(size(px(540.), px(650.)));
    cx.run_until_parked();
    click(
        cx,
        "plugin-action/workspace.startup.items/system-demo/startup",
    );
    expect_navigation(cx, &view);
    click(cx, "dismiss-startup-notices");
    cx.update(|_, cx| {
        view.update(cx, |shell, cx| {
            assert!(
                shell
                    .workspace_strip(UiSlot::WorkspaceStartupItems, cx)
                    .is_none()
            );
        })
    });
    click(
        cx,
        "plugin-action/workspace.global.status/system-demo/global",
    );
    expect_navigation(cx, &view);
    for selector in [
        "plugin-action/workspace.recent.items/system-demo/recent",
        "plugin-action/workspace.recovery.actions/system-demo/recover",
    ] {
        click(cx, "workspace.recent.items");
        click(cx, selector);
        expect_navigation(cx, &view);
    }
    click(cx, "workspace.shutdown.review");
    assert!(cx.debug_bounds("review-quit").is_some());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.update(|_, cx| assert!(view.read(cx).navigation_keyboard_enabled()));
    click(cx, "workspace.shutdown.review");
    click(
        cx,
        "plugin-action/workspace.shutdown.review/system-demo/review",
    );
    expect_navigation(cx, &view);
    assert_eq!(cx.windows().len(), 1);
}

#[gpui::test]
fn settings_actions_coexist_with_search_and_block_tray_focus_theft(cx: &mut gpui::TestAppContext) {
    let (cx, view) = fixture(cx);
    cx.update(|window, cx| {
        view.update(cx, |shell, cx| {
            shell
                .desktop_settings_section("settings-shortcuts", window, cx)
                .unwrap();
        })
    });
    cx.run_until_parked();
    cx.update(|_, cx| view.update(cx, |_, cx| cx.defer(Workbench::open_tray_actions)));
    cx.run_until_parked();
    cx.update(|_, cx| assert!(view.read(cx).workbench_search.native.is_none()));
    click(
        cx,
        "plugin-action/workspace.shortcut.groups/system-demo/keys",
    );
    expect_navigation(cx, &view);
    assert!(
        cx.debug_bounds("plugin-action/settings.search.providers/system-demo/search")
            .is_none()
    );
    cx.update(|window, cx| {
        view.update(cx, |shell, cx| {
            shell.open_settings(window, cx);
            shell.search.buffer.replace(None, "unmatched-setting-demo");
            cx.notify();
        })
    });
    cx.run_until_parked();
    click(
        cx,
        "plugin-action/settings.search.providers/system-demo/search",
    );
    expect_navigation(cx, &view);
}
