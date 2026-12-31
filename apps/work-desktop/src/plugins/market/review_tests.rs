use super::*;
use crate::shell::resource_settings::outlet_tests::fixture;

#[gpui::test]
fn publisher_collections_feedback_and_withdrawal_follow_visible_snapshot(
    cx: &mut gpui::TestAppContext,
) {
    let (dir, prefs) = local_catalog();
    let index = dir.path().join("plugin-index.json");
    let mut doc: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&index).unwrap()).unwrap();
    doc["plugins"][2]["author"] = json!("Other");
    doc["plugins"][2]["review"] =
        json!({"withdrawn":true,"advisory":"[ignore](https://example.invalid)"});
    doc["plugins"][0]["review"] = json!({"collections":["Editors"],"platforms":[format!("{}-{}",std::env::consts::OS,std::env::consts::ARCH)]});
    std::fs::write(&index, doc.to_string()).unwrap();
    let (view, cx) = fixture(cx);
    cx.simulate_resize(gpui::size(px(1440.), px(2000.)));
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
    click(cx, "market-load");
    for selector in [
        "market-withdrawn/token-usage/1.1.0",
        "market-advisory/token-usage/1.1.0",
        "market-risk/token-usage/1.1.0",
        "market-compatibility/token-usage/1.0.1",
        "market-offline/token-usage/1.0.1",
    ] {
        assert!(cx.debug_bounds(selector).is_some(), "missing {selector}");
    }
    for selector in [
        "market-official-badge/token-usage/1.0.1",
        "market-issues/token-usage/1.0.1",
        "market-offline/token-usage/1.1.0",
        "market-download/token-usage/1.1.0",
    ] {
        assert!(cx.debug_bounds(selector).is_none(), "unexpected {selector}");
    }
    let request = cx.update(|_, cx| {
        view.update(cx, |shell, cx| {
            let request = shell
                .resource_settings
                .plugins
                .market
                .snapshot
                .as_ref()
                .unwrap()
                .request;
            shell.preview_market_release(request, 0, cx);
            let page = &shell.resource_settings.plugins;
            assert!(
                page.download.is_none()
                    && page.preview.is_none()
                    && page.market.snapshot.as_ref().unwrap().selected.is_none()
            );
            request
        })
    });
    click(cx, "market-matrix/token-usage/1.0.1");
    assert!(cx.debug_bounds("market-matrix-row/0").is_some());
    assert!(cx.debug_bounds("market-matrix-row/1").is_some());
    // A debug rectangle can survive a previous frame. Exercise the exact
    // click callback against the current view to reject a stale download.
    cx.update(|_, cx| {
        view.update(cx, |shell, cx| {
            assert!(matches!(
                shell.resource_settings.plugins.market.group,
                Some(Group::Matrix(_))
            ));
            assert!(shell.market_selection(request, 1).is_none());
            shell.preview_market_release(request, 1, cx);
            assert!(shell.resource_settings.plugins.download.is_none());
        })
    });
    click(cx, "market-group-close");
    click(cx, "market-publisher/token-usage/1.0.1");
    cx.update(|_, cx| {
        let shell = view.read(cx);
        let snapshot = shell
            .resource_settings
            .plugins
            .market
            .snapshot
            .as_ref()
            .unwrap();
        let listing = snapshot.listing().unwrap();
        assert!(listing.releases[0].withdrawn());
        assert!(!shell.market_release_current(&snapshot.action_key(0)));
        assert!(shell.market_release_current(&snapshot.action_key(1)));
    });
    cx.update(|_, cx| {
        let shell = view.read(cx);
        let state = &shell.resource_settings.plugins.market;
        assert!(matches!(state.group.as_ref(), Some(Group::Publisher(name, Publisher::Unverified)) if name == "Example"));
        assert!(shell.market_selection(request, 0).is_none());
    });
    click(cx, "market-group-close");
    click(cx, "market-collection/token-usage/1.0.1/0");
    cx.update(|_, cx| {
        let shell = view.read(cx);
        let snapshot = shell
            .resource_settings
            .plugins
            .market
            .snapshot
            .as_ref()
            .unwrap();
        let listing = snapshot.listing().unwrap();
        assert!(listing.releases[0].withdrawn());
        assert!(!shell.market_release_current(&snapshot.action_key(0)));
        assert!(shell.market_release_current(&snapshot.action_key(1)));
    });
    click(cx, "market-feedback/token-usage/1.0.1");
    cx.update(|_, cx| {
        let text = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .unwrap();
        assert!(text.starts_with("token-usage v1.0.1\n"));
        for private in [
            "Example",
            "Editors",
            "Local notes",
            "example.invalid",
            dir.path().to_str().unwrap(),
        ] {
            assert!(!text.contains(private));
        }
        assert_eq!(
            view.read(cx).resource_settings.plugins.market.copied,
            Some(1)
        );
    });
    click(cx, "market-download/token-usage/1.0.1");
    cx.update(|_, cx| {
        view.update(cx, |shell, cx| {
            assert!(shell.plugin_review_open());
            assert!(shell.dismiss_plugin_preview(cx));
        })
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("market-archive-risk").is_some());
    doc["plugins"][0]["review"] = json!({"work":">=999.0.0"});
    std::fs::write(&index, doc.to_string()).unwrap();
    click(cx, "market-load");
    cx.update(|_, cx| {
        let snapshot = view
            .read(cx)
            .resource_settings
            .plugins
            .market
            .snapshot
            .as_ref()
            .unwrap();
        assert!(snapshot.checked.is_none());
        assert!(!snapshot.listing().unwrap().releases[1].can_review(HOST_VERSION));
    });
    cx.update(|_, cx| {
        view.update(cx, |shell, cx| {
            assert!(shell.market_selection(request, 1).is_none());
            let new = shell
                .resource_settings
                .plugins
                .market
                .snapshot
                .as_ref()
                .unwrap()
                .request;
            shell.preview_market_release(new, 1, cx);
            let page = &shell.resource_settings.plugins;
            assert!(page.market.group.is_none() && page.market.copied.is_none());
            assert!(
                page.installations.is_empty() && page.preview.is_none() && page.download.is_none()
            );
            assert!(shell.desktop_plugins.archives.records().is_empty());
        })
    });
}
