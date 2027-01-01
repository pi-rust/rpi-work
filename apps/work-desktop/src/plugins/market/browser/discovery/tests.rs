use super::super::super::tests::{click, local_catalog};
use super::*;
use crate::shell::resource_settings::outlet_tests::{fixture, plugin};
use serde_json::json;

fn open_browser(
    cx: &mut gpui::TestAppContext,
    prefs: Preferences,
) -> (gpui::Entity<Shell>, &mut gpui::VisualTestContext) {
    let (view, cx) = fixture(cx);
    cx.simulate_resize(gpui::size(px(1440.), px(1800.)));
    cx.update(|window, cx| {
        view.update(cx, |shell, cx| {
            shell.desktop_plugins.set_preferences(prefs);
            shell.resource_settings.plugins.index = Some(Err(String::new()));
            shell.resource_settings.plugins.installed = true;
            shell.open_resource_catalog_settings(window, cx);
            shell.change_catalog_view(ResourceTab::Plugins, false, false, cx);
            cx.notify();
        })
    });
    cx.run_until_parked();
    click(cx, "market-toggle");
    (view, cx)
}

#[gpui::test]
fn checks_wait_for_opt_in_and_stop_on_cancel_reinstall_or_reload(cx: &mut gpui::TestAppContext) {
    let (dir, prefs) = local_catalog();
    let source = prefs.market_source().resolve().unwrap();
    let executor = cx.executor();
    let (view, cx) = open_browser(cx, prefs);
    let installed = |revision| {
        let mut store = serde_json::to_value(&plugin(&[]).0).unwrap();
        store["revision"] = json!(revision);
        store["records"][0]["manifest"]["id"] = json!("token-usage");
        store["records"][0]["source"] = json!(source.identity());
        Store(serde_json::from_value(store).unwrap())
    };
    cx.update(|_, cx| {
        view.update(cx, |shell, cx| {
            // Advancing three thousand six hundred seconds also ticks all GPUI
            // animation timers. Inject a time unit for this scheduler only.
            shell.resource_settings.plugins.market.discovery.clock_hour =
                Some(Duration::from_millis(100));
            shell.desktop_plugins.set_archives(installed(1));
            cx.notify();
        })
    });
    cx.run_until_parked();
    click(cx, "market-discovery");
    assert!(cx.debug_bounds("market-check-1").is_none());
    click(cx, "market-load");
    cx.update(|_, cx| assert!(view.read(cx).discovery().checks.is_none()));
    click(cx, "market-check-1");
    cx.update(|_, cx| {
        assert!(
            view.read(cx)
                .discovery()
                .checks
                .as_ref()
                .unwrap()
                .result
                .is_none()
        )
    });
    // Check the new index, independently of the manually loaded snapshot.
    let path = dir.path().join("plugin-index.json");
    let mut index: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    index["plugins"][2]["version"] = json!("1.1.1");
    std::fs::write(&path, index.to_string()).unwrap();
    executor.advance_clock(Duration::from_millis(99));
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert!(
            view.read(cx)
                .discovery()
                .checks
                .as_ref()
                .unwrap()
                .result
                .is_none()
        )
    });
    executor.advance_clock(Duration::from_millis(1));
    cx.run_until_parked();
    cx.update(|_, cx| {
        let shell = view.read(cx);
        let page = &shell.resource_settings.plugins;
        let result = shell
            .discovery()
            .checks
            .as_ref()
            .unwrap()
            .result
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap();
        assert_eq!(result, &["token-usage · 1.0.0 → 1.1.1"]);
        assert!(page.download.is_none() && page.preview.is_none() && page.installations.is_empty());
    });
    click(cx, "market-check-stop");
    cx.update(|_, cx| assert!(view.read(cx).discovery().checks.is_none()));
    click(cx, "market-check-6");
    cx.update(|_, cx| {
        view.update(cx, |shell, cx| {
            shell.desktop_plugins.set_archives(installed(2));
            cx.notify();
        })
    });
    cx.run_until_parked();
    cx.update(|_, cx| assert!(view.read(cx).discovery().checks.is_none()));
    click(cx, "market-check-24");
    click(cx, "market-load");
    cx.update(|_, cx| assert!(view.read(cx).discovery().checks.is_none()));
    click(cx, "market-check-1");
    click(cx, "market-discovery");
    cx.update(|_, cx| assert!(view.read(cx).discovery().checks.is_none()));
}

#[gpui::test]
fn recommendations_require_local_consent_and_expire_on_navigation(cx: &mut gpui::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    std::fs::write(
        root.join(".workrpi-plugins.json"),
        json!({"schemaVersion":1,"plugins":[
            {"id":"test.resources","version":"^1"},{"id":"missing","version":"*"}
        ]})
        .to_string(),
    )
    .unwrap();
    let (view, cx) = open_browser(cx, Preferences::default());
    cx.update(|_, cx| {
        view.update(cx, |shell, cx| {
            shell.node = Some(Node::share_test_node(&root));
            shell.project = Some(0);
            shell.snapshot.projects[0].path = root.display().to_string();
            shell.desktop_plugins.set_archives(plugin(&[]));
            cx.notify();
        })
    });
    cx.run_until_parked();
    click(cx, "market-discovery");
    cx.update(|_, cx| assert!(view.read(cx).discovery().project.is_none()));
    click(cx, "market-project-read");
    assert!(
        cx.debug_bounds("market-project-row/test.resources")
            .is_some()
    );
    assert!(cx.debug_bounds("market-project-row/missing").is_some());
    cx.update(|_, cx| {
        view.update(cx, |shell, cx| {
            shell.resource_search.set_value("test.resources");
            shell.search_plugin_portal(cx);
            let page = &shell.resource_settings.plugins;
            assert!(
                page.portal_read.is_none()
                    && page.market.snapshot.is_none()
                    && page.installations.is_empty()
            );
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("market-project-row/test.resources")
            .is_some()
    );
    assert!(cx.debug_bounds("market-project-row/missing").is_none());
    click(cx, "market-project-clear");
    cx.update(|_, cx| assert!(view.read(cx).discovery().project.is_none()));
    let stale_button = cx.debug_bounds("market-project-read").unwrap().center();
    click(cx, "market-project-read");
    cx.update(|_, cx| {
        view.update(cx, |shell, cx| {
            shell.navigation_revision = shell.navigation_revision.wrapping_add(1);
            cx.notify();
        })
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        view.update(cx, |shell, cx| {
            assert!(shell.discovery().project.is_none());
            shell.node = Some(Node::column_test_node());
            cx.notify();
        })
    });
    cx.run_until_parked();
    // A GPUI test window retains prior frame coordinates. A click at the old
    // location must not resurrect a local project on the replacement node.
    cx.update(|_, cx| assert!(recommendations::Scope::capture(view.read(cx)).is_none()));
    cx.simulate_click(stale_button, Default::default());
    cx.run_until_parked();
    cx.update(|_, cx| assert!(view.read(cx).discovery().project.is_none()));
}

#[gpui::test]
fn stale_consent_and_queued_results_cannot_cross_a_local_reconnection(
    cx: &mut gpui::TestAppContext,
) {
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    let root = first.path().canonicalize().unwrap();
    std::fs::write(
        root.join(".workrpi-plugins.json"),
        r#"{"schemaVersion":1,"plugins":[{"id":"test.resources","version":"*"}]}"#,
    )
    .unwrap();
    let (view, cx) = open_browser(cx, Preferences::default());
    click(cx, "market-discovery");
    let (panel, old) = cx.update(|_, cx| {
        view.update(cx, |shell, cx| {
            shell.node = Some(Node::share_test_node(&root));
            shell.project = Some(0);
            shell.snapshot.projects[0].path = root.display().to_string();
            let panel = shell.discovery().panel.unwrap();
            let scope = recommendations::Scope::capture(shell).unwrap();
            shell.read_recommendations(panel, &scope, cx);
            assert!(shell.discovery().project.is_some());
            shell.node = Some(Node::share_test_node(second.path()));
            cx.notify();
            (panel, scope)
        })
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        view.update(cx, |shell, cx| {
            assert!(shell.discovery().project.is_none());
            shell.read_recommendations(panel, &old, cx);
            assert!(shell.discovery().project.is_none());
            shell.node = Some(Node::column_test_node());
            assert!(recommendations::Scope::capture(shell).is_none());
        })
    });
}
