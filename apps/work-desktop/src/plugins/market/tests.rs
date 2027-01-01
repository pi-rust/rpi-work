use super::*;
use serde_json::json;

#[test]
fn clipboard_preview_retains_only_a_validated_public_index() {
    assert_eq!(
        public_index(" https://EXAMPLE.org/plugins/\n").as_deref(),
        Some("https://example.org/plugins/plugin-index.json")
    );
    for invalid in [
        "http://example.org",
        "https://user@example.org",
        "https://example.org/?query",
        "https://example.org/#fragment",
        "https://example.org/%2e",
        "https://example.org/../private",
    ] {
        assert!(public_index(invalid).is_none());
    }
}

#[test]
fn obsolete_result_and_error_cannot_replace_new_request_or_cross_channels() {
    let prefs = Preferences::default();
    let mut state = State {
        snapshot: Some(Snapshot::new(&prefs)),
        ..Default::default()
    };
    let old = state.snapshot.as_ref().unwrap().request;
    state.reset_results();
    let current = Snapshot::new(&prefs);
    let request = current.request;
    state.snapshot = Some(current);
    let success = || {
        Ok(Listing {
            releases: vec![],
            partial: false,
        })
    };
    state.finish(old, &prefs, success());
    state.finish(old, &prefs, Err(Error::Unavailable));
    for market in [
        json!({"preview":true}),
        json!({"source":{"https":"https://example.org/plugins"}}),
    ] {
        let changed = serde_json::from_value(json!({"market":market})).unwrap();
        state.finish(request, &changed, success());
        state.finish(request, &changed, Err(Error::Unavailable));
    }
    assert!(state.snapshot.as_ref().unwrap().result.is_none());
    state.finish(request, &prefs, success());
    state.finish(request, &prefs, Err(Error::InvalidIndex));
    assert!(state.snapshot.unwrap().listing().is_some());
}

pub(super) fn local_catalog() -> (tempfile::TempDir, Preferences) {
    let dir = tempfile::tempdir().unwrap();
    let tar = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/work-plugin-token-usage/token-usage-1.0.1.tar"
    ));
    let rows = ["1.0.1", "1.2.0-beta.1", "1.1.0"].map(|version| {
        json!({
            "id":"token-usage", "version":version, "size":tar.len(), "sha256":Archive::digest(tar),
            "tags":["Tools"], "author":"Example", "releaseNotes":"Local notes"
        })
    });
    std::fs::write(
        dir.path().join("plugin-index.json"),
        json!({"schemaVersion":2, "plugins":rows}).to_string(),
    )
    .unwrap();
    std::fs::write(dir.path().join("token-usage-1.0.1.tar"), tar).unwrap();
    let prefs = serde_json::from_value(json!({"market": {
        "source":{"local":dir.path()}, "favorites":["token-usage"], "policies":{"token-usage":"checkOnly"}
    }})).unwrap();
    (dir, prefs)
}

#[tokio::test]
async fn explicit_preview_and_combined_filters_use_the_same_snapshot() {
    let (_dir, prefs) = local_catalog();
    let source = prefs.market_source().resolve().unwrap();
    let network = NetworkSettings::direct();
    let list = source
        .discover(Snapshot::new(&prefs).channel, &network)
        .await
        .unwrap();
    assert_eq!(list.releases.len(), 2);
    let m = list.releases[1].metadata();
    let mut state = State {
        favorites: true,
        tag: Some("Tools".into()),
        ..Default::default()
    };
    assert!(state.matches(&prefs, m, "tools 1.0.1 example"));
    assert!(!state.matches(&Preferences::default(), m, "tools"));
    assert!(!state.matches(&prefs, m, "1.1.0"));
    state.policy = Some(UpdatePolicy::Pinned);
    assert!(!state.matches(&prefs, m, ""));
    state.policy = Some(UpdatePolicy::CheckOnly);
    assert!(state.matches(&prefs, m, ""));
    state.tag = Some("Other".into());
    assert!(!state.matches(&prefs, m, ""));
    let preview: Preferences = serde_json::from_value(json!({"market":{"preview":true}})).unwrap();
    let with_preview = source
        .discover(Snapshot::new(&preview).channel, &network)
        .await
        .unwrap();
    assert!(with_preview.releases[0].metadata().preview);
}

#[cfg(feature = "ui-tests")]
#[gpui::test]
fn user_loads_local_index_and_reviews_the_selected_older_version(cx: &mut gpui::TestAppContext) {
    use super::super::super::ResourceTab;
    use crate::shell::workbench::Workbench;
    let (_dir, prefs) = local_catalog();
    let identity = prefs
        .market_source()
        .resolve()
        .unwrap()
        .identity()
        .to_owned();
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::updates::Updates::initialize(vec![], cx);
    });
    let (_, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| {
            let mut shell = Shell::new(
                crate::data::Snapshot::fixture(),
                None,
                window.appearance(),
                cx,
            );
            shell.desktop_plugins.set_preferences(prefs);
            shell.resource_settings.plugins.index = Some(Err(String::new()));
            shell.resource_settings.plugins.installed = true;
            shell
        });
        crate::prepare_node_view(&view, window, cx, false);
        Workbench::root(view, window, cx)
    });
    cx.simulate_resize(gpui::size(px(1440.), px(1100.)));
    cx.run_until_parked();
    let view = cx.update(|window, cx| {
        let view = Workbench::from_window(window, cx)
            .unwrap()
            .read(cx)
            .active();
        view.update(cx, |shell, cx| {
            shell.open_resource_catalog_settings(window, cx);
            shell.change_catalog_view(ResourceTab::Plugins, false, false, cx);
            cx.notify();
        });
        view
    });
    cx.run_until_parked();
    let click = |cx: &mut gpui::VisualTestContext, selector: &'static str| {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("missing {selector}"));
        cx.simulate_click(bounds.center(), Default::default());
        cx.run_until_parked();
    };
    click(cx, "market-toggle");
    cx.update(|_, cx| {
        assert!(
            view.read(cx)
                .resource_settings
                .plugins
                .market
                .snapshot
                .is_none()
        )
    });
    cx.update(|_, cx| {
        view.update(cx, |shell, cx| {
            shell.resource_search.buffer.replace(None, "tools 1.0.1");
            shell.search_plugin_portal(cx);
            assert!(shell.resource_settings.plugins.portal_read.is_none());
            cx.notify();
        })
    });
    click(cx, "market-load");
    click(cx, "market-favorites");
    click(cx, "market-filter/CheckOnly");
    click(cx, "market-notes/token-usage/1.0.1");
    cx.update(|_, cx| {
        let state = &view.read(cx).resource_settings.plugins.market;
        assert!(state.favorites);
        assert_eq!(state.policy, Some(UpdatePolicy::CheckOnly));
        assert_eq!(state.notes, Some(1));
        assert_eq!(
            state
                .snapshot
                .as_ref()
                .unwrap()
                .listing()
                .unwrap()
                .releases
                .len(),
            2
        );
    });
    cx.update(|_, cx| {
        view.update(cx, |shell, cx| {
            let request = shell
                .resource_settings
                .plugins
                .market
                .snapshot
                .as_ref()
                .unwrap()
                .request;
            shell.preview_market_release(uuid::Uuid::new_v4(), 1, cx);
            shell.preview_market_release(request, usize::MAX, cx);
            assert!(shell.resource_settings.plugins.download.is_none());
        });
    });
    click(cx, "market-download/token-usage/1.0.1");
    cx.update(|_, cx| {
        let shell = view.read(cx);
        let page = &shell.resource_settings.plugins;
        let review = page.preview.as_ref().unwrap();
        assert_eq!(review.archive.manifest().version, "1.0.1");
        assert_eq!(review.source.as_deref(), Some(identity.as_str()));
        assert!(page.installations.is_empty());
        assert!(shell.desktop_plugins.archives.records().is_empty());
        cx.set_global(DevicePreferences(Preferences::default()));
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        let page = &view.read(cx).resource_settings.plugins;
        assert!(page.market.snapshot.is_none() && page.preview.is_none());
    });
}

#[cfg(feature = "ui-tests")]
#[path = "review_tests.rs"]
mod review_tests;

#[cfg(feature = "ui-tests")]
pub(super) fn click(cx: &mut gpui::VisualTestContext, selector: &'static str) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("missing {selector}"));
    cx.simulate_click(bounds.center(), Default::default());
    cx.run_until_parked();
}

#[cfg(feature = "ui-tests")]
mod outlets {
    use super::*;
    use crate::shell::resource_settings::outlet_tests::{fixture, plugin};

    fn provider(slot: UiSlot, revision: u64, enabled: bool) -> Store {
        let mut catalog = serde_json::to_value(&plugin(&[slot]).0).unwrap();
        catalog["revision"] = json!(revision);
        let record = &mut catalog["records"][0];
        record["enabled"] = json!(enabled);
        if slot.supports_component() {
            record["manifest"]["contributions"][1]["component"] =
                json!({"kind":"badge", "label":"Example"});
        }
        let store = Store(serde_json::from_value(catalog).unwrap());
        store.records()[0].manifest.validate(HOST_VERSION).unwrap();
        store
    }

    fn check_market_entry(cx: &mut gpui::TestAppContext, slot: UiSlot, selector: &'static str) {
        let (_dir, prefs) = local_catalog();
        let source = prefs.market_source().clone();
        let (view, cx) = fixture(cx);
        cx.simulate_resize(gpui::size(px(1440.), px(1900.)));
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
        assert!(cx.debug_bounds(selector).is_none());
        cx.update(|_, cx| {
            view.update(cx, |shell, cx| {
                shell.desktop_plugins.set_archives(provider(slot, 1, true));
                shell.resource_search.set_value("tools 1.0.1");
                cx.notify();
            })
        });
        cx.run_until_parked();
        if matches!(
            slot,
            UiSlot::MarketInstallProviders | UiSlot::MarketCategoryProviders
        ) {
            assert!(cx.debug_bounds(selector).is_some());
            cx.update(|_, cx| {
                view.update(cx, |shell, cx| {
                    assert!(shell.market_outlet_current(slot, None));
                    assert!(!shell.market_outlet_current(slot, Some("fake")));
                    shell.resource_settings.plugins.market.candidate =
                        public_index("https://example.org/catalog");
                    assert!(!shell.market_outlet_current(slot, None));
                    cx.notify();
                })
            });
            cx.run_until_parked();
            assert!(cx.debug_bounds(selector).is_none());
            click(cx, "market-cancel");
        } else {
            assert!(cx.debug_bounds(selector).is_none());
            click(cx, "market-load");
            if slot == UiSlot::MarketPluginActions {
                cx.update(|_, cx| {
                    view.update(cx, |shell, _| {
                        let snapshot = shell
                            .resource_settings
                            .plugins
                            .market
                            .snapshot
                            .as_ref()
                            .unwrap();
                        let key = snapshot.action_key(1);
                        assert!(shell.market_outlet_current(slot, Some(&key)));
                        assert!(!shell.market_outlet_current(slot, Some(&snapshot.action_key(0))));
                        assert!(!shell.market_outlet_current(slot, Some(&snapshot.key(1))));
                        assert!(!shell.market_outlet_current(slot, Some("../../private")));
                        let other = Snapshot::new(&shell.desktop_plugins.preferences);
                        assert!(!shell.market_outlet_current(slot, Some(&other.action_key(1))));
                        shell.resource_search.set_value("unmatched");
                        assert!(!shell.market_outlet_current(slot, Some(&key)));
                        shell.resource_search.set_value("tools 1.0.1");
                        assert!(shell.market_outlet_current(slot, Some(&key)));
                    })
                });
            } else {
                assert!(cx.debug_bounds(selector).is_none());
                click(cx, "market-download/token-usage/1.0.1");
                assert_eq!(
                    cx.debug_bounds(selector).is_some(),
                    slot == UiSlot::MarketReviewItems
                );
                cx.update(|_, cx| {
                    view.update(cx, |shell, cx| {
                        assert!(shell.plugin_review_open());
                        let key = shell.market_review_key(slot);
                        assert_eq!(
                            shell.market_outlet_current(slot, Some(&key)),
                            slot == UiSlot::MarketReviewItems
                        );
                        shell.resource_settings.plugins.details_open = true;
                        assert!(shell.market_outlet_current(slot, Some(&key)));
                        let preview = shell.resource_settings.plugins.preview.clone().unwrap();
                        shell.show_plugin_preview(preview, point(px(0.), px(0.)), cx);
                        assert!(!shell.market_outlet_current(slot, Some(&key)));
                        shell.resource_settings.plugins.details_open = true;
                        assert!(!shell.market_outlet_current(slot, Some(&key)));
                        cx.notify();
                    })
                });
                cx.run_until_parked();
            }
        }
        assert!(cx.debug_bounds(selector).is_some());
        let retired_position = cx.debug_bounds(selector).unwrap().center();
        let component = "plugin-component/test.resources/entry-0";
        assert_eq!(
            cx.debug_bounds(component).is_some(),
            slot.supports_component()
        );
        cx.update(|_, cx| {
            view.update(cx, |shell, cx| {
                shell.desktop_plugins.set_archives(provider(slot, 2, false));
                cx.notify();
            })
        });
        cx.run_until_parked();
        cx.update(|_, cx| {
            view.update(cx, |shell, cx| {
                assert!(!shell.has_plugin_slot(slot));
                assert!(shell.plugin_outlet(slot, None, cx).is_none());
            })
        });
        cx.simulate_click(retired_position, Default::default());
        cx.run_until_parked();
        cx.update(|_, cx| {
            let shell = view.read(cx);
            assert!(shell.settings_plugin_open());
            assert!(!shell.plugin_ui.dock_open(UiSlot::FloatingPanel));
            assert!(shell.resource_settings.plugins.installations.is_empty());
        });
        cx.update(|_, cx| {
            view.update(cx, |shell, cx| {
                shell.desktop_plugins.set_archives(provider(slot, 3, true));
                cx.notify();
            })
        });
        cx.run_until_parked();
        click(cx, selector);
        assert!(cx.debug_bounds("floating-plugin").is_some());
        cx.update(|_, cx| {
            let shell = view.read(cx);
            assert!(!shell.settings_plugin_open());
            assert!(shell.desktop_plugins.preferences.market_source() == &source);
            let page = &shell.resource_settings.plugins;
            assert!(page.installations.is_empty() && page.download.is_none());
            assert_eq!(shell.desktop_plugins.archives.records().len(), 1);
            assert_eq!(
                shell.desktop_plugins.archives.records()[0].manifest.id,
                "test.resources"
            );
            if matches!(
                slot,
                UiSlot::MarketInstallProviders | UiSlot::MarketCategoryProviders
            ) {
                assert!(page.market.snapshot.is_none() && page.preview.is_none());
            }
        });
    }

    #[gpui::test]
    fn categories_require_confirmed_source(cx: &mut gpui::TestAppContext) {
        check_market_entry(
            cx,
            UiSlot::MarketCategoryProviders,
            "plugin-action/market.category.providers/test.resources/entry-0",
        );
    }

    #[gpui::test]
    fn helpers_cannot_install_or_switch_sources(cx: &mut gpui::TestAppContext) {
        check_market_entry(
            cx,
            UiSlot::MarketInstallProviders,
            "plugin-action/market.install.providers/test.resources/entry-0",
        );
    }

    #[gpui::test]
    fn release_actions_follow_filtered_snapshot(cx: &mut gpui::TestAppContext) {
        check_market_entry(
            cx,
            UiSlot::MarketPluginActions,
            "plugin-action/market.plugin.actions/test.resources/entry-0",
        );
    }

    #[gpui::test]
    fn details_require_expanded_review(cx: &mut gpui::TestAppContext) {
        check_market_entry(
            cx,
            UiSlot::MarketDetailsSections,
            "plugin-action/market.details.sections/test.resources/entry-0",
        );
    }

    #[gpui::test]
    fn third_party_notes_never_confirm_the_review(cx: &mut gpui::TestAppContext) {
        check_market_entry(
            cx,
            UiSlot::MarketReviewItems,
            "plugin-action/market.review.items/test.resources/entry-0",
        );
    }
}
