//! Exercise device navigation and history contributions without a network node.
use super::{Shell, UiSlot, node_instance};
use crate::{
    Workbench,
    data::{Node, Snapshot},
    shell::{desktop_plugins::Store, navigation::Preferences},
};
use gpui::{prelude::*, px};
use serde_json::json;

fn catalog() -> Store {
    let mut contributions = vec![
        json!({"type":"ui", "id":"panel", "slot":UiSlot::BottomPanels,
        "title":"Tools", "scope":"device", "text":"Tools"}),
    ];
    for (id, slot, scope) in [
        ("menu", UiSlot::ProjectGroupMenu, "device"),
        ("badge", UiSlot::ProjectGroupDecorations, "device"),
        ("node", UiSlot::NodeRowActions, "device"),
        ("status", UiSlot::NodeStatusItems, "device"),
        ("saved", UiSlot::SessionSavedRowActions, "project"),
        ("preview", UiSlot::SessionPreviewActions, "device"),
    ] {
        contributions.push(json!({"type":"ui", "id":id, "slot":slot, "scope":scope,
            "title":id, "action":{"type":"openPanel", "target":"panel"}}));
    }
    Store(
        serde_json::from_value(json!({"revision":1,"records":[{
            "manifest":{"schemaVersion":2, "id":"nav-kit", "name":"Navigation", "version":"1.0.0",
                "engines":{"work":"*"}, "contributions":contributions},
            "enabled":true, "sha256":"a".repeat(64)
        }]}))
        .unwrap(),
    )
}

pub(in crate::shell) fn window<'a>(
    cx: &'a mut gpui::TestAppContext,
    root: &std::path::Path,
) -> (gpui::Entity<Shell>, &'a mut gpui::VisualTestContext) {
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::updates::Updates::initialize(vec![], cx);
    });
    let (_, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| Shell::new(Snapshot::fixture(), None, window.appearance(), cx));
        crate::prepare_node_view(&view, window, cx, false);
        Workbench::root(view, window, cx)
    });
    cx.simulate_resize(gpui::size(px(1400.), px(900.)));
    cx.run_until_parked();
    let view = cx.update(|window, cx| {
        let view = Workbench::from_window(window, cx)
            .unwrap()
            .read(cx)
            .active();
        view.update(cx, |shell, cx| {
            shell.node = Some(Node::share_test_node(root));
            shell.snapshot.node = "rpi-work://local".into();
            shell.desktop_plugins.set_archives(catalog());
            cx.notify();
        });
        view
    });
    (view, cx)
}

#[test]
fn node_instances_are_opaque_stable_and_distinct() {
    let address = "address:https://node.invalid:8443";
    let key = node_instance(address);
    assert!(key.bytes().all(|b| b.is_ascii_hexdigit()));
    assert_eq!(key, node_instance(address));
    assert_ne!(key, node_instance("node:other"));
    assert_ne!(key, node_instance("local"));
}

#[gpui::test]
fn local_groups_and_device_controls_stay_on_their_node(cx: &mut gpui::TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let (view, cx) = window(cx, root.path());
    let id = uuid::Uuid::new_v4().to_string();
    cx.update(|_, cx| view.update(cx, |shell, cx| {
        shell.preferences.navigation = Preferences::load(&json!({"projectGroups":{
            "local":{id.clone():{"name":"Local", "color":"#0099AA", "projects":["rpi-work", "removed"]}},
            "node:other":{id.clone():{"name":"Other", "color":"#0099AA", "projects":["pi-rust"]}}
        }}));
        assert_eq!(shell.plugin_local_groups(), vec![(id.clone(), vec!["rpi-work".to_owned()])]);
        cx.notify();
    }));
    cx.run_until_parked();
    for action in [
        "plugin-action/node.row.actions/nav-kit/node",
        "plugin-action/node.status.items/nav-kit/status",
        "plugin-action/project.group.decorations/nav-kit/badge",
    ] {
        assert!(cx.debug_bounds(action).is_some(), "{action}");
    }
    let node = cx
        .debug_bounds("plugin-action/node.row.actions/nav-kit/node")
        .unwrap();
    cx.simulate_click(node.center(), Default::default());
    cx.run_until_parked();
    cx.update(|window, cx| {
        let active = Workbench::from_window(window, cx)
            .unwrap()
            .read(cx)
            .active();
        assert_eq!(active.entity_id(), view.entity_id());
        assert!(view.read(cx).plugin_ui.dock_open(UiSlot::BottomPanels));
    });
    let row = cx.debug_bounds("project-group-toggle").unwrap().center();
    cx.simulate_mouse_down(row, gpui::MouseButton::Right, Default::default());
    cx.simulate_mouse_up(row, gpui::MouseButton::Right, Default::default());
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("plugin-action/project.group.menu/nav-kit/menu")
            .is_some()
    );
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.update(|_, cx| {
        view.update(cx, |shell, _| {
            assert_eq!(shell.session, Some(0));
            shell.snapshot.projects[0].removed = true;
            assert!(shell.plugin_local_groups().is_empty());
            shell.snapshot.projects[0].removed = false;
            shell.node = Some(Node::column_test_node());
            assert!(shell.plugin_local_groups().is_empty());
            shell.node = None;
            assert!(shell.plugin_local_groups().is_empty());
        })
    });
}
