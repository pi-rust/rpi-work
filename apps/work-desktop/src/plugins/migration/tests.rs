use super::*;
use serde_json::json;
use std::fs;

fn store() -> Store {
    let manifest: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../../../../examples/work-plugin-ui/plugin.json"
    ))
    .unwrap();
    Store(
        serde_json::from_value(json!({
            "revision": 4,
            "records": [{"manifest": manifest, "enabled": true, "sha256": "a".repeat(64),
                "inspector_grants": ["desktop.usageNodes"], "source": "local-source"}]
        }))
        .unwrap(),
    )
}

fn source() -> Preferences {
    serde_json::from_value(json!({
        "plugins": {"review-workbench-ui": {"@ui": {"hidden": true, "values": {"private": 42}}}},
        "market": {"safe_mode": true, "favorites": ["review-workbench-ui", "pending-plugin"],
            "policies": {"review-workbench-ui": "pinned"}}
    }))
    .unwrap()
}

#[test]
fn exchange_uses_only_portable_fields_and_never_reopens_a_reviewed_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("list.json");
    let store = store();
    let local = Preferences::default();
    assert!(matches!(
        export_list(&path, &source(), &store),
        Output::Exported
    ));
    let bytes = read_list(&path).unwrap();
    for excluded in ["private", "local-source", "desktop.usageNodes", "safe_mode"] {
        assert!(!std::str::from_utf8(&bytes).unwrap().contains(excluded));
    }
    assert!(matches!(export_list(&path, &local, &store), Output::Exists));
    assert_eq!(fs::read(&path).unwrap(), bytes);
    let Output::Review(revision, review) = preview_list(&path, &local, &store) else {
        panic!()
    };
    assert_eq!(revision.registry, store.revision);
    assert_eq!(revision.preferences, local.revision());
    fs::write(&path, b"{}").unwrap();
    assert!(matches!(
        preview_list(&path, &local, &store),
        Output::Invalid
    ));
    let [pending, item] = review.items() else {
        panic!()
    };
    assert!(!pending.installed && !changed(pending));
    assert!(item.exact && item.favorite_changed && item.policy_changed && item.layout_changes > 0);
    assert_eq!(item.policy, UpdatePolicy::Pinned);
    assert!(!local.is_favorite(&item.id));
}

#[test]
fn files_must_be_regular_bounded_and_new() {
    let dir = tempfile::tempdir().unwrap();
    assert!(read_list(dir.path()).is_none());
    let file = dir.path().join("file");
    assert!(matches!(
        export_list(&file, &Preferences::default(), &Store::default()),
        Output::ExportFailed
    ));
    assert!(!file.exists());
    let size = Preferences::MAX_MIGRATION_BYTES as u64;
    let handle = File::create(&file).unwrap();
    handle.set_len(size).unwrap();
    assert_eq!(
        read_list(&file).unwrap().len(),
        Preferences::MAX_MIGRATION_BYTES
    );
    handle.set_len(size + 1).unwrap();
    assert!(read_list(&file).is_none());
    #[cfg(unix)]
    {
        handle.set_len(1).unwrap();
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&file, &link).unwrap();
        assert!(read_list(&link).is_none());
        assert!(matches!(
            export_list(&link, &source(), &store()),
            Output::Exists
        ));
        assert_eq!(fs::read(file).unwrap(), [0]);
    }
}

#[cfg(feature = "ui-tests")]
#[gpui::test]
fn cancel_and_stale_confirmation_cannot_write_preferences(cx: &mut gpui::TestAppContext) {
    // Mount only the actual controls. Do not start discovery or access any device registry.
    struct Controls(gpui::Entity<Shell>);
    impl gpui::Render for Controls {
        fn render(&mut self, _: &mut gpui::Window, cx: &mut Context<Self>) -> impl IntoElement {
            self.0.update(cx, |shell, cx| shell.migration_controls(cx))
        }
    }
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::updates::Updates::initialize(vec![], cx);
    });
    let store = store();
    let bytes = source().export_migration(&store, HOST_VERSION).unwrap();
    let review = Arc::new(
        Preferences::default()
            .preview_migration(&bytes, &store, HOST_VERSION)
            .unwrap(),
    );
    let (view, cx) = cx.add_window_view(|window, cx| {
        let shell = cx.new(|cx| {
            let mut shell = Shell::new(
                crate::data::Snapshot::fixture(),
                None,
                window.appearance(),
                cx,
            );
            shell.desktop_plugins.set_archives(store);
            shell.resource_settings.plugins.market.open = true;
            shell.resource_settings.plugins.migration.output =
                Output::Review(shell.migration_revision(), review.clone());
            shell
        });
        cx.observe(&shell, |_, _, cx| cx.notify()).detach();
        Controls(shell)
    });
    cx.simulate_resize(gpui::size(gpui::px(1100.), gpui::px(720.)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("migration-confirm").is_some());
    let cancel = cx.debug_bounds("migration-cancel").unwrap();
    cx.simulate_click(cancel.center(), Default::default());
    cx.run_until_parked();
    cx.update(|_, cx| {
        let shell = view.read(cx).0.clone();
        shell.update(cx, |shell, cx| {
            assert!(matches!(
                shell.resource_settings.plugins.migration.output,
                Output::Idle
            ));
            shell.confirm_migration(&review, cx);
            let mut stale = shell.migration_revision();
            stale.registry += 1;
            shell.resource_settings.plugins.migration.output =
                Output::Review(stale, review.clone());
            shell.confirm_migration(&review, cx);
            assert!(matches!(
                shell.resource_settings.plugins.migration.output,
                Output::Stale
            ));
            assert!(!shell.plugin_ui.saving);
            assert!(!shell.desktop_plugins.preferences.safe_mode());
            assert!(shell.desktop_plugins.preferences.favorites().is_empty());
        });
    });
}
