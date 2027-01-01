use super::*;
use crate::shell::workbench::Workbench;
use serde_json::json;
use std::sync::LazyLock;

static REVIEW: LazyLock<String> =
    LazyLock::new(|| format!("market-history-review/{}", previous().archive.sha256()));
static DELETE: LazyLock<String> =
    LazyLock::new(|| format!("market-history-delete/{}", previous().archive.sha256()));

fn previous() -> Preview {
    let bytes = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/work-plugin-token-usage/token-usage-1.0.1.tar"
    ))
    .to_vec();
    Preview {
        #[cfg(target_os = "macos")]
        workspace: None,
        archive: Archive::parse(&bytes, HOST_VERSION).unwrap(),
        bytes,
        source: None,
    }
}

#[gpui::test]
fn installed_history_reviews_only_a_current_result_and_requires_confirmation(
    cx: &mut gpui::TestAppContext,
) {
    let older = previous();
    let digest = older.archive.sha256().to_owned();
    let mut manifest = older.archive.manifest().clone();
    manifest.version = "1.0.2".into();
    let store: Registry = serde_json::from_value(json!({
        "revision": 12,
        "records":[{"manifest":manifest, "enabled":true, "sha256":"b".repeat(64), "data_predecessors":[["1.0.1",digest]]}]
    })).unwrap();
    let prefs: Preferences =
        serde_json::from_value(json!({"revision":4,"market":{"archive_history":true}})).unwrap();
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
            // Fixture shells intentionally skip device registration. Subscribe
            // exactly as a real workspace does without loading user preferences.
            Shell::observe_plugins(cx);
            shell.desktop_plugins.set_preferences(prefs);
            shell.desktop_plugins.set_archives(Store(store));
            shell.resource_settings.plugins.index = Some(Err(String::new()));
            shell.resource_settings.plugins.installed = true;
            shell
        });
        crate::prepare_node_view(&view, window, cx, false);
        Workbench::root(view, window, cx)
    });
    cx.simulate_resize(gpui::size(px(1440.), px(1200.)));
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
    click(cx, "market-installed");
    assert!(cx.debug_bounds("market-history-toggle").is_some());
    assert!(cx.debug_bounds("market-history-scan").is_some());
    assert!(cx.debug_bounds(&REVIEW).is_none());
    // Deliver isolated metadata and a real TAR at the two background completion
    // boundaries. No desktop settings directory is read or written by the test.
    cx.update(|_, cx| {
        cx.set_global(Index {
            revision: Some(12),
            digests: BTreeSet::from([digest.clone()]),
            generation: uuid::Uuid::new_v4(),
        });
        view.update(cx, |_, cx| cx.notify());
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds(&REVIEW).is_some());
    assert!(cx.debug_bounds(&DELETE).is_some());
    let cancel = cx.update(|_, cx| view.read(cx).tr("取消", "Cancel"));
    click(cx, &DELETE);
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer(cancel);
    cx.run_until_parked();
    assert!(cx.debug_bounds(&REVIEW).is_some());
    let (cancel, old_request) = cx.update(|window, cx| {
        view.update(cx, |shell, cx| {
            let request = Request::new(shell, cx);
            assert!(request.current(shell, cx));
            let stale = Request {
                registry: 11,
                ..request
            };
            shell.finish_history(stale, Ok(previous()), cx);
            shell.finish_history(stale, Err(String::new()), cx);
            assert!(shell.resource_settings.plugins.preview.is_none());
            assert!(shell.resource_settings.plugins.notice.is_none());
            shell.finish_history(request, Ok(older), cx);
            let page = &shell.resource_settings.plugins;
            assert_eq!(page.preview.as_ref().unwrap().archive.sha256(), digest);
            assert!(page.installations.is_empty());
            shell.review_plugin_install(false, window, cx);
            (shell.tr("取消", "Cancel"), request)
        })
    });
    cx.run_until_parked();
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer(cancel);
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert!(
            view.read(cx)
                .resource_settings
                .plugins
                .installations
                .is_empty()
        );
        cx.set_global(DevicePreferences(
            serde_json::from_value(json!({"revision":5})).unwrap(),
        ));
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        let shell = view.read(cx);
        assert!(shell.resource_settings.plugins.preview.is_none());
        assert_eq!(shell.desktop_plugins.archives.revision, 12);
    });
    // GPUI retains the previous frame’s debug bounds. Check the actual
    // eligibility used to mount the button, then exercise late click and reply.
    cx.update(|_, cx| {
        view.update(cx, |shell, cx| {
            let record = shell.desktop_plugins.archives.records()[0].clone();
            assert!(!can_review(&record, &shell.desktop_plugins.preferences));
            shell.preview_history(old_request, &record, &digest, cx);
            shell.finish_history(old_request, Ok(previous()), cx);
            assert!(shell.resource_settings.plugins.pending.is_none());
            assert!(shell.resource_settings.plugins.preview.is_none());
            assert!(shell.resource_settings.plugins.installations.is_empty());
        })
    });
    click(cx, &REVIEW);
    cx.update(|_, cx| assert!(view.read(cx).resource_settings.plugins.preview.is_none()));
}
