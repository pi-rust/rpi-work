//! Offline distribution tests. The registration test has its own process and configuration.
use super::{Archive, HOST_VERSION, Preview, Registration, save_plugin_archive};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use zip::{ZipWriter, write::SimpleFileOptions};

fn sample(path: &Path, marker: &str, extra: Option<&str>) {
    let mut digest = Sha256::new();
    for (file, content) in [("server", "bin"), ("web/index.html", "page")] {
        digest.update(file.as_bytes());
        digest.update([0]);
        digest.update((content.len() as u64).to_be_bytes());
        digest.update(content);
    }
    let hash = format!("{:x}", digest.finalize());
    let plugin = json!({"schemaVersion":2,"id":"sample-editor","name":"Sample","version":"1.0.0",
        "engines":{"work":">=0.1.93, <0.2.0"},"contributions":[{"type":"ui","id":"main","slot":"inspector.tabs","scope":"project","title":"Sample","text":"Review"}]});
    let component = json!({"schemaVersion":1,"id":"sample-editor","title":"Sample","version":"1.0.0","description":"Editor",
        "actions":{"start":{"capability":"desktop.workspace.launch","localOnly":true},"recover":{"capability":"desktop.workspace.recovery","localOnly":true},
        "restore":{"capability":"desktop.storage.get","localOnly":true},"save":{"capability":"desktop.storage.set","localOnly":true}},
        "panels":[{"id":"main","title":"Sample","slot":"inspector.tabs","entry":"main.html","protocol":1}]});
    let descriptor = json!({"sha256":hash,"platform":format!("macos-{}",std::env::consts::ARCH),"tokenEnv":"SAMPLE_TOKEN",
        "cookie":"sample","readyPrefix":"ready ","arguments":[]});
    let mut tar = tar::Builder::new(Vec::new());
    for (name, text) in [
        ("plugin.json", plugin.to_string()),
        ("panels/component.json", component.to_string()),
        (
            "panels/main.html",
            format!("<script type=\"application/json\">{descriptor}</script>"),
        ),
    ] {
        let mut header = tar::Header::new_ustar();
        header.set_size(text.len() as u64);
        header.set_mode(0o644);
        tar.append_data(&mut header, name, text.as_bytes()).unwrap();
    }
    let tar = tar.into_inner().unwrap();
    let mut zip = ZipWriter::new(fs::File::create(path).unwrap());
    let options = SimpleFileOptions::default();
    for (name, content) in [
        (
            "package/plugin.tar.sha256",
            format!("{}  plugin.tar\n", Archive::digest(&tar)).into_bytes(),
        ),
        ("package/plugin.tar", tar),
        ("package/runtime.sha256", format!("{hash}\n").into_bytes()),
        ("package/runtime/server", marker.as_bytes().to_vec()),
        ("package/runtime/web/index.html", b"page".to_vec()),
    ] {
        zip.start_file(name, options).unwrap();
        zip.write_all(&content).unwrap();
    }
    match extra {
        Some("link") => zip
            .add_symlink("package/runtime/link", "/", options)
            .unwrap(),
        Some(name) => {
            zip.start_file(name, options).unwrap();
            zip.write_all(b"unexpected").unwrap();
        }
        None => (),
    }
    zip.finish().unwrap();
}

#[test]
fn workspace_zip_rejects_unsafe_and_ambiguous_entries() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sample.zip");
    sample(&path, "bin", None);
    let preview = Preview::local(&path).unwrap();
    assert_eq!(preview.runtime_summary(), Some((2, 1)));
    assert!(crate::shell::desktop_plugins::WorkspaceZip::read(&path, "0.1.92").is_err());
    for extra in [
        "link",
        "package/runtime/../file",
        "package/runtime//bad",
        "package/runtime/Server",
        "other/file",
        "package/second.tar",
        "package/runtime/a\\b",
        "package/runtime/.hidden/../../escape",
        "package/setup.command",
    ] {
        sample(&path, "bin", Some(extra));
        assert!(Preview::local(&path).is_err(), "{extra}");
    }
    fs::write(&path, b"PK truncated").unwrap();
    assert!(Preview::local(&path).is_err());
}

#[test]
fn workspace_zip_registration() {
    // Run the actual preview and commit routines, never modifying the caller's registry.
    const CHILD: &str = "WORK_WORKSPACE_ZIP_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let mut command = std::process::Command::new(std::env::current_exe().unwrap());
        command
            .args([
                "--exact",
                std::thread::current().name().unwrap(),
                "--nocapture",
            ])
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env(CHILD, &root)
            .env("TMPDIR", &root)
            .env("RPI_WORK_CONFIG_DIR", root.join("config"))
            .env("RPI_WORK_HOME", root.join("work"))
            .env("HOME", &root)
            .current_dir(&root);
        if let Some(file) = std::env::var_os("WORK_WORKSPACE_ZIP_FIXTURE") {
            fs::copy(file, root.join("real.zip")).unwrap();
            // No service is started unless the caller separately pins the exact
            // local archive digest for this isolated run.
            if let Ok(expected) = std::env::var("WORK_WORKSPACE_SERVICE_SHA256") {
                assert!(work_plugin_api::is_digest(&expected));
                command.env("WORK_WORKSPACE_SERVICE_SHA256", expected);
            }
            if let Some(old) = std::env::var_os("WORK_WORKSPACE_ZIP_PREVIOUS") {
                fs::copy(old, root.join("previous.zip")).unwrap();
            }
        }
        assert!(command.status().unwrap().success());
        assert!(root.join("passed").exists());
        return;
    }
    let root = PathBuf::from(std::env::var_os(CHILD).unwrap());
    assert_eq!(root, std::env::current_dir().unwrap());
    let config = root.join("config");
    assert_eq!(std::env::var_os("RPI_WORK_CONFIG_DIR").unwrap(), config);
    fs::create_dir(&config).unwrap();
    let path = root.join("sample.zip");
    sample(&path, "bin", None);
    let first = Preview::local(&path).unwrap();
    let tar = root.join("original.tar");
    fs::write(&tar, &first.bytes).unwrap();
    assert!(Preview::local(&tar).unwrap().runtime_summary().is_none());
    assert_eq!(fs::read_dir(&config).unwrap().count(), 0);
    sample(&path, "tampered", None);
    let install =
        |preview: &Preview| save_plugin_archive(preview, None, None, Registration::Standard, || {});
    assert!(matches!(install(&first),Err(error) if error=="workspace_zip_changed"));
    let bad = Preview::local(&path).unwrap();
    assert!(matches!(install(&bad),Err(error) if error=="workspace_runtime_mismatch"));
    assert_eq!(fs::read_dir(&config).unwrap().count(), 0);
    sample(&path, "bin", None);
    let valid = Preview::local(&path).unwrap();
    let prepare = || valid.workspace.as_ref().unwrap().prepare().unwrap();
    let failed = || Err::<(), _>("cancelled".to_owned());
    assert_eq!(prepare().commit(failed).unwrap_err(), "cancelled");
    let base = config.join("workspace-runtimes/sample-editor");
    assert_eq!(fs::read_dir(&base).unwrap().count(), 0);
    let policy = config.join("gpui-plugin-policy.json");
    let deny = json!({"schemaVersion":1,"expiresAt":u64::MAX,"deny":[],"allow":[]}).to_string();
    fs::write(&policy, &deny).unwrap();
    assert!(matches!(install(&valid), Err(error) if error == "plugin_policy_denied"));
    assert_eq!(fs::read_dir(&base).unwrap().count(), 0);
    fs::remove_file(&policy).unwrap();
    prepare().commit(|| Ok(())).unwrap();
    let installed = fs::read_dir(&base).unwrap().next().unwrap().unwrap().path();
    assert!(prepare().commit(failed).is_err());
    assert_eq!(fs::read(installed.join("server")).unwrap(), b"bin");
    fs::write(installed.join("web/index.html"), b"local change").unwrap();
    assert!(install(&valid).is_err());
    assert_eq!(
        fs::read(installed.join("web/index.html")).unwrap(),
        b"local change"
    );
    fs::write(installed.join("web/index.html"), b"page").unwrap();
    let real = root.join("real.zip");
    let actual = if real.exists() {
        Preview::local(&real).unwrap()
    } else {
        valid
    };
    let previous = root.join("previous.zip");
    let (store, resources) = if previous.exists() {
        let old = Preview::local(&previous).unwrap();
        let (prior, _) = install(&old).unwrap();
        let upgrade = |record| {
            save_plugin_archive(&actual, Some(record), None, Registration::Standard, || {})
        };
        let before = &prior.records()[0];
        let mut approved = before.inspector_grants.clone();
        for capability in [
            work_plugin_api::WORKSPACE_FOLLOW,
            work_plugin_api::WORKSPACE_REVIEW,
            work_plugin_api::WORKSPACE_CONTEXT,
            work_plugin_api::WORKSPACE_RECOVERY,
        ] {
            if actual
                .archive
                .inspector_bundle()
                .unwrap()
                .actions()
                .values()
                .any(|a| a.capability == capability)
            {
                approved.insert(capability.to_owned());
            }
        }
        if approved != before.inspector_grants {
            assert!(
                work_host::plugins::Store::install_with_inspector_grants(
                    &actual.archive,
                    None,
                    Some(before),
                    before.inspector_grants.clone()
                )
                .is_err()
            );
            assert_eq!(
                work_host::plugins::Store::load().unwrap().records()[0].sha256,
                before.sha256
            );
        }
        let (next, _) = upgrade(before).unwrap();
        let current = &next.records()[0];
        assert_eq!(current.sha256, actual.archive.sha256());
        assert_eq!(current.inspector_grants, approved);
        // History restores the reviewed TAR. Its original runtime must still exist.
        fs::write(&tar, &old.bytes).unwrap();
        let history = Preview::local(&tar).unwrap();
        let rollback = |revision| {
            save_plugin_archive(
                &history,
                Some(current),
                None,
                Registration::Rollback(revision),
                || {},
            )
        };
        assert!(
            matches!(rollback(prior.revision), Err(error) if error == "rollback_target_changed")
        );
        let (restored, _) = rollback(next.revision).unwrap();
        assert_eq!(restored.records()[0].sha256, old.archive.sha256());
        assert_eq!(
            restored.records()[0].inspector_grants,
            before.inspector_grants
        );
        assert!(crate::shell::desktop_plugins::cleanup_runtime(&restored.records()[0]).is_some());
        println!("Verified ZIP upgrade and reviewed TAR rollback with retained runtime");
        upgrade(&restored.records()[0]).unwrap()
    } else {
        install(&actual).unwrap()
    };
    assert!(resources.is_empty());
    let record = &store.records()[0];
    assert_eq!(record.sha256, actual.archive.sha256());
    assert!(
        record
            .inspector_grants
            .contains(work_plugin_api::LAUNCH_WORKSPACE)
    );
    if let Ok(expected) = std::env::var("WORK_WORKSPACE_SERVICE_SHA256") {
        assert!(real.exists());
        assert_eq!(expected, record.sha256);
        super::Shell::verify_service_usage(store.revision, record, &root);
    }
    let recovery = || {
        work_host::plugins::Store::admit_inspector_call(
            store.revision,
            &record.manifest.id,
            &record.sha256,
            work_plugin_api::WORKSPACE_RECOVERY,
        )
    };
    if record.inspector_grants.contains("desktop.storage.set") {
        super::Shell::verify_workspace_layout(store.revision, &record.manifest.id, &record.sha256);
    }
    let has_recovery = record
        .inspector_grants
        .contains(work_plugin_api::WORKSPACE_RECOVERY);
    if has_recovery {
        super::Shell::verify_recovery_fixture(recovery().unwrap(), &config, &record.manifest.id);
    }
    let context = || {
        work_host::plugins::Store::admit_inspector_call(
            store.revision,
            &record.manifest.id,
            &record.sha256,
            work_plugin_api::WORKSPACE_CONTEXT,
        )
        .is_ok()
    };
    let draft = || {
        work_host::plugins::Store::admit_inspector_call(
            store.revision,
            &record.manifest.id,
            &record.sha256,
            "desktop.insertDraft",
        )
        .is_ok()
    };
    let has_draft = record.inspector_grants.contains("desktop.insertDraft");
    let has_context = record
        .inspector_grants
        .contains(work_plugin_api::WORKSPACE_CONTEXT);
    assert_eq!(context(), has_context);
    assert_eq!(draft(), has_draft);
    // Changing policy must stop execution even without a registry update.
    use work_host::plugins::{MarketChange, Preferences};
    let grants = || super::Shell::workspace_grants(&record.manifest.id, &record.sha256);
    assert_eq!(grants().as_ref(), Some(&record.inspector_grants));
    assert!(super::Shell::workspace_grants(&record.manifest.id, "wrong").is_none());
    fs::write(&policy, deny).unwrap();
    assert_eq!(
        work_host::plugins::Store::load().unwrap().revision,
        store.revision
    );
    assert!(grants().is_none());
    assert!(!context());
    assert!(!draft());
    assert!(recovery().is_err());
    fs::write(&policy, b"invalid").unwrap();
    assert!(grants().is_none());
    assert!(!context());
    assert!(!draft());
    assert!(recovery().is_err());
    fs::remove_file(&policy).unwrap();
    let safe_mode = |value| {
        let revision = Preferences::load().unwrap().revision();
        Preferences::set_market(revision, MarketChange::SafeMode(value))
            .unwrap()
            .unwrap();
    };
    safe_mode(true);
    assert!(grants().is_none());
    assert!(!context());
    assert!(!draft());
    assert!(recovery().is_err());
    safe_mode(false);
    assert_eq!(recovery().is_ok(), has_recovery);
    assert_eq!(context(), has_context);
    assert_eq!(draft(), has_draft);
    assert_eq!(grants().as_ref(), Some(&record.inspector_grants));
    let cleanup = crate::shell::desktop_plugins::cleanup_runtime(record).unwrap();
    let (store, removed) =
        work_host::plugins::Store::uninstall_reviewed(record, HOST_VERSION, |_| cleanup()).unwrap();
    assert!(removed && store.records().is_empty());
    assert!(!context());
    assert!(!draft());
    assert!(recovery().is_err());
    println!(
        "Verified workspace ZIP, {:?} runtime files and MiB",
        actual.runtime_summary()
    );
    fs::write(root.join("passed"), b"ok").unwrap();
}

#[cfg(feature = "ui-tests")]
#[gpui::test]
fn workspace_zip_review_cancels_without_registration(cx: &mut gpui::TestAppContext) {
    use super::Shell;
    use crate::shell::{resource_settings::ResourceTab, workbench::Workbench};
    use gpui::{AppContext, point, px};
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("editor.zip");
    sample(&path, "bin", None);
    let preview = Preview::local(&path).unwrap();
    cx.update(|app| {
        gpui_component::init(app);
        crate::updates::Updates::initialize(vec![], app);
    });
    let (_, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| {
            let mut shell = Shell::new(
                crate::data::Snapshot::fixture(),
                None,
                window.appearance(),
                cx,
            );
            shell.resource_settings.plugins.index = Some(Err(String::new()));
            shell.resource_settings.plugins.installed = true;
            shell
        });
        crate::prepare_node_view(&view, window, cx, false);
        Workbench::root(view, window, cx)
    });
    cx.simulate_resize(gpui::size(px(1440.), px(1000.)));
    cx.run_until_parked();
    let view = cx.update(|window, cx| {
        let view = Workbench::from_window(window, cx)
            .unwrap()
            .read(cx)
            .active();
        view.update(cx, |shell, cx| {
            shell.open_resource_catalog_settings(window, cx);
            shell.change_catalog_view(ResourceTab::Plugins, false, false, cx);
            shell.show_plugin_preview(preview, point(px(0.), px(0.)), cx);
        });
        view
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("workspace-runtime-review").is_some());
    // GPUI 0.2.2 retains debug_bounds across frames, so use the first paint
    // of the installed-list control plus the current preview state after cancel.
    assert!(cx.debug_bounds("market-toggle").is_none());
    let back = cx.debug_bounds("cancel-plugin-preview").unwrap();
    cx.simulate_click(back.center(), Default::default());
    cx.run_until_parked();
    cx.update(|_, cx| {
        let shell = view.read(cx);
        assert!(shell.resource_settings.plugins.preview.is_none());
        assert!(!shell.plugin_review_open());
        assert!(!shell.plugin_install_pending());
        assert!(shell.desktop_plugins.archives.records().is_empty());
    });
    assert!(cx.debug_bounds("market-toggle").is_some());
}

#[cfg(feature = "ui-tests")]
#[gpui::test]
fn workspace_zip_local_check_reports_pending_until_failure_or_review(
    cx: &mut gpui::TestAppContext,
) {
    use super::Shell;
    use crate::shell::{resource_settings::ResourceTab, workbench::Workbench};
    use gpui::AppContext;
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().canonicalize().unwrap();
    fs::write(dir.join("bad.zip"), b"invalid").unwrap();
    sample(&dir.join("valid.zip"), "bin", None);
    cx.update(|app| {
        gpui_component::init(app);
        crate::updates::Updates::initialize(vec![], app);
    });
    let (_, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| {
            let mut data = crate::data::Snapshot::fixture();
            data.projects[0].path = dir.to_string_lossy().into_owned();
            let mut shell = Shell::new(data, None, window.appearance(), cx);
            shell.resource_settings.plugins.index = Some(Err(String::new()));
            shell.resource_settings.plugins.installed = true;
            shell
        });
        crate::prepare_node_view(&view, window, cx, false);
        Workbench::root(view, window, cx)
    });
    cx.run_until_parked();
    let view = cx.update(|window, cx| {
        let view = Workbench::from_window(window, cx)
            .unwrap()
            .read(cx)
            .active();
        view.update(cx, |shell, cx| {
            shell.open_resource_catalog_settings(window, cx);
            shell.change_catalog_view(ResourceTab::Plugins, false, false, cx);
            shell.project = Some(0);
            assert!(shell.desktop_archive_preview("../bad.zip", cx).is_err());
            assert!(!shell.plugin_archive_preparing());
        });
        view
    });
    for (name, opens) in [("bad.zip", false), ("valid.zip", true)] {
        cx.update(|_, cx| {
            view.update(cx, |shell, cx| {
                let state = shell.desktop_archive_preview(name, cx).unwrap();
                assert_eq!(state["status"], "preparing_trust_preview");
                assert!(shell.plugin_archive_preparing());
                assert!(!shell.plugin_review_open());
                assert!(!shell.plugin_install_pending());
                assert!(shell.desktop_archive_preview(name, cx).is_err());
            })
        });
        cx.run_until_parked();
        cx.update(|_, cx| {
            let shell = view.read(cx);
            assert!(!shell.plugin_archive_preparing());
            assert_eq!(shell.plugin_review_open(), opens);
            assert!(!shell.plugin_install_pending());
            assert!(shell.desktop_plugins.archives.records().is_empty());
        });
    }
}

fn sample_market(root: &Path) -> (PathBuf, serde_json::Value) {
    use crate::shell::desktop_plugins::WorkspaceZip;
    let file = format!(
        "sample-editor-1.0.0-workspace-macos-{}.zip",
        std::env::consts::ARCH
    );
    let zip = root.join(&file);
    sample(&zip, "bin", None);
    let local = Preview::local(&zip).unwrap();
    let runtime = WorkspaceZip::runtime_digest(&local.archive).unwrap();
    fs::write(root.join("sample-editor-1.0.0.tar"), &local.bytes).unwrap();
    let tag = "sample-editor-v1.0.0-preview";
    let index = json!({"schemaVersion":1,"releaseTag":tag,"plugins":[{"id":"sample-editor","version":"1.0.0",
        "sha256":local.archive.sha256(),"size":local.bytes.len()}]});
    let bound = json!({"schemaVersion":1,"releaseTag":tag,"workspaces":[{
        "platform":format!("macos-{}",std::env::consts::ARCH),"file":file,"sha256":local.zip_digest(),
        "size":zip.metadata().unwrap().len(),"tarSha256":local.archive.sha256(),
        "runtimeSha256":runtime,"runtimeFiles":2,"runtimeBytes":7}]});
    let meta = root.join("plugin-workspaces.json");
    let catalog = root.join("plugin-index.json");
    fs::write(&catalog, index.to_string()).unwrap();
    fs::write(&meta, bound.to_string()).unwrap();
    (zip, bound)
}

#[cfg(feature = "ui-tests")]
#[gpui::test]
fn workspace_zip_market_click_and_cancel(cx: &mut gpui::TestAppContext) {
    use crate::shell::resource_settings::{ResourceTab, outlet_tests::fixture};
    let dir = tempfile::tempdir().unwrap();
    let (zip, _) = sample_market(dir.path());
    let prefs =
        serde_json::from_value(json!({"market":{"source":{"local":dir.path()},"preview":true}}))
            .unwrap();
    let (view, cx) = fixture(cx);
    cx.simulate_resize(gpui::size(gpui::px(1440.), gpui::px(2000.)));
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
    let click = |cx: &mut gpui::VisualTestContext, selector: &'static str| {
        let button = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("missing {selector}"));
        cx.simulate_click(button.center(), Default::default());
        cx.run_until_parked();
    };
    click(cx, "market-toggle");
    click(cx, "market-load");
    click(cx, "market-download/sample-editor/1.0.0/preview");
    assert!(cx.debug_bounds("workspace-runtime-review").is_some());
    let path = cx.update(|_, cx| {
        let page = &view.read(cx).resource_settings.plugins;
        let preview = page.preview.as_ref().unwrap();
        assert!(page.release_for(preview).is_some());
        assert_eq!(preview.runtime_summary(), Some((2, 1)));
        assert!(preview.source.as_deref().unwrap().starts_with("local:"));
        preview.download().unwrap().path().to_owned()
    });
    assert!(path.is_file());
    click(cx, "cancel-plugin-preview");
    cx.update(|_, cx| {
        let shell = view.read(cx);
        assert!(shell.resource_settings.plugins.preview.is_none());
        assert!(shell.desktop_plugins.archives.records().is_empty());
    });
    assert!(zip.is_file());
    assert!(!path.exists());
}

#[test]
fn workspace_zip_market_binds_release_and_discards_unapproved_files() {
    use crate::shell::desktop_plugins::WorkspaceZip;
    use work_host::plugins::catalog::market::{Channel, Source};
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let (zip, bound) = sample_market(root);
    let local = Preview::local(&zip).unwrap();
    let runtime = WorkspaceZip::runtime_digest(&local.archive).unwrap();
    let meta = root.join("plugin-workspaces.json");
    let catalog = root.join("plugin-index.json");
    let source = Source::local(root).unwrap();
    let network = super::NetworkSettings::direct();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            assert!(
                source
                    .discover(Channel::Stable, &network)
                    .await
                    .unwrap()
                    .releases
                    .is_empty()
            );
            let listing = source
                .discover(Channel::IncludePreview, &network)
                .await
                .unwrap();
            let selected = &listing.releases[0];
            let (archive, bytes) = selected
                .archive_with_progress(&network, HOST_VERSION, &|_| {})
                .await
                .unwrap();
            let request =
                || selected.workspace_download(&network, &archive, &runtime, None, &|_| {});
            let temp = request().await.unwrap();
            let path = temp.path().to_owned();
            assert_ne!(path, zip);
            let approved = WorkspaceZip::downloaded(temp, &bytes, HOST_VERSION).unwrap();
            assert_eq!(approved.digest(), local.zip_digest().unwrap());
            assert!(path.exists());
            drop(approved);
            assert!(!path.exists());
            assert!(
                WorkspaceZip::downloaded(request().await.unwrap(), b"another TAR", HOST_VERSION)
                    .is_err()
            );
            for (field, value) in [
                ("size", json!(25)),
                ("platform", json!("linux-aarch64")),
                ("file", json!("../other.zip")),
                ("runtimeSha256", json!("a".repeat(64))),
                ("tarSha256", json!("b".repeat(64))),
                ("url", json!("https://example.invalid/archive")),
            ] {
                let mut bad = bound.clone();
                bad["workspaces"][0][field] = value;
                fs::write(&meta, bad.to_string()).unwrap();
                assert!(request().await.is_err(), "{field}");
            }
            for (field, value) in [
                ("sha256", json!("a".repeat(64))),
                ("runtimeFiles", json!(3)),
                ("runtimeBytes", json!(8)),
            ] {
                let mut bad = bound.clone();
                bad["workspaces"][0][field] = value;
                fs::write(&meta, bad.to_string()).unwrap();
                assert!(
                    WorkspaceZip::downloaded(request().await.unwrap(), &bytes, HOST_VERSION)
                        .is_err(),
                    "{field}"
                );
            }
            for values in [
                json!([[1, 0, "a".repeat(64)]]),
                json!([[1, 2, "a".repeat(64)], [2, 2, "b".repeat(64)]]),
                json!([[0, 2, "invalid"]]),
                json!([[usize::MAX, 2, "b".repeat(64)]]),
                json!([[0, 4194305, "b".repeat(64)]]),
            ] {
                let mut bad = bound.clone();
                bad["workspaces"][0]["blocks"] = values;
                fs::write(&meta, bad.to_string()).unwrap();
                assert!(request().await.is_err());
            }
            fs::write(&meta, bound.to_string()).unwrap();
            let external = root.join("outside");
            fs::rename(&zip, &external).unwrap();
            std::os::unix::fs::symlink(&external, &zip).unwrap();
            assert!(request().await.is_err());
            fs::remove_file(&zip).unwrap();
            fs::rename(external, &zip).unwrap();
            fs::write(&catalog, b"{}").unwrap();
            assert!(request().await.is_err());
            assert!(
                selected
                    .recheck_install(&network, HOST_VERSION, &archive)
                    .await
                    .is_err()
            );
        });
}

#[test]
fn workspace_zip_market_release_fixture() {
    use crate::shell::desktop_plugins::WorkspaceZip;
    use work_host::plugins::catalog::market::{Channel, Source};
    let Some(directory) = std::env::var_os("WORK_WORKSPACE_MARKET_FIXTURE") else {
        return;
    };
    let source = Source::local(Path::new(&directory)).unwrap();
    let network = super::NetworkSettings::direct();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            let listing = source
                .discover(Channel::IncludePreview, &network)
                .await
                .unwrap();
            assert_eq!(listing.releases.len(), 1);
            let release = &listing.releases[0];
            assert!(
                release
                    .archive_with_progress(&network, "0.1.93", &|_| {})
                    .await
                    .is_err()
            );
            let host = "0.1.94";
            let (archive, bytes) = release
                .archive_with_progress(&network, host, &|_| {})
                .await
                .unwrap();
            let runtime = WorkspaceZip::runtime_digest(&archive).unwrap();
            let download = release
                .workspace_download(&network, &archive, &runtime, None, &|_| {})
                .await
                .unwrap();
            let path = download.path().to_owned();
            let zip = WorkspaceZip::downloaded(download, &bytes, host).unwrap();
            release
                .recheck_install(&network, host, &archive)
                .await
                .unwrap();
            println!(
                "Verified selected market release and older host rejection, {} files {} bytes",
                zip.files, zip.size
            );
            drop(zip);
            assert!(!path.exists());
        });
}

// Run only in a disposable child launched by the local HTTPS market fixture.
#[test]
fn workspace_zip_market_https() {
    use crate::shell::desktop_plugins::WorkspaceZip;
    use work_host::plugins::catalog::{
        ArchiveProgress,
        market::{Channel, Source},
    };
    let Some(port) = std::env::var_os("WORK_WORKSPACE_MARKET_TLS_PORT") else {
        return;
    };
    let port: u16 = port.to_str().unwrap().parse().unwrap();
    let root = std::env::current_dir().unwrap();
    assert_eq!(
        std::env::var_os("RPI_WORK_CONFIG_DIR").unwrap(),
        root.join("config")
    );
    assert_eq!(std::env::var_os("HOME").unwrap(), root.join("home"));
    assert_eq!(std::env::var_os("TMPDIR").unwrap(), root.join("tmp"));
    assert_eq!(std::env::var("RPI_WORK_TLS_TRUST").unwrap(), "exclusive");
    let expected = std::env::var("WORK_WORKSPACE_MARKET_TAR").unwrap();
    assert!(work_plugin_api::is_digest(&expected));
    assert!(
        work_host::plugins::Store::load()
            .unwrap()
            .records()
            .is_empty()
    );
    let network = super::NetworkSettings::direct();
    let tag = std::env::var("WORK_WORKSPACE_MARKET_TAG").unwrap();
    assert!(
        tag.bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-'))
    );
    let source = |kind| {
        Source::https(&format!(
            "https://127.0.0.1:{port}/{kind}/download/{tag}/plugin-index.json"
        ))
        .unwrap()
    };
    let run = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    run.block_on(async {
        for kind in ["redirect", "short", "cancel", "withdrawn", "approve"] {
            let source = source(kind);
            let listing = source.discover(Channel::IncludePreview,&network).await.unwrap();
            let release = &listing.releases[0];
            let (archive, bytes) = release.archive_with_progress(&network, HOST_VERSION,&|_|{}).await.unwrap();
            assert_eq!(archive.sha256(),expected);
            let runtime = WorkspaceZip::runtime_digest(&archive).unwrap();
            if kind == "cancel" {
                let (tx,mut rx) = tokio::sync::watch::channel(false);
                let progress = |event| {
                    if matches!(event,ArchiveProgress::Transferring{received, ..} if received > 0) {tx.send_replace(true);}
                };
                tokio::select! {
                    biased;
                    result = rx.wait_for(|stop|*stop) => {assert!(*result.unwrap());},
                    _ = release.workspace_download(&network,&archive,&runtime,None,&progress) => panic!("download continued after cancellation"),
                }
                assert_eq!(fs::read_dir(root.join("tmp")).unwrap().count(),0);
                continue;
            }
            let result = release.workspace_download(&network,&archive,&runtime,None,&|_|{}).await;
            if matches!(kind,"redirect" | "short") {
                assert!(result.is_err());
                continue;
            }
            let download = result.unwrap();
            let path = download.path().to_owned();
            let workspace = WorkspaceZip::downloaded(download,&bytes,HOST_VERSION).unwrap();
            let preview = Preview { archive, bytes, source:Some(source.identity().to_owned()),workspace:Some(workspace) };
            assert!(work_host::plugins::Store::load().unwrap().records().is_empty());
            if kind == "withdrawn" {
                fs::write(root.join("withdraw"),b"yes").unwrap();
                assert!(release.recheck_install(&network,HOST_VERSION,&preview.archive).await.is_err());
                drop(preview);
                assert!(!path.exists());
                continue;
            }
            release.recheck_install(&network,HOST_VERSION,&preview.archive).await.unwrap();
            let (store,resources) = save_plugin_archive(&preview,None,None,Registration::Standard,||{}).unwrap();
            assert!(resources.is_empty());
            let record = &store.records()[0];
            assert_eq!(record.source.as_deref(),Some(source.identity()));
            assert_eq!(record.sha256,expected);
            assert!(record.inspector_grants.contains(work_plugin_api::LAUNCH_WORKSPACE));
            assert_eq!(work_host::plugins::Store::load().unwrap().records()[0].sha256,expected);
            let cleanup = crate::shell::desktop_plugins::cleanup_runtime(record).unwrap();
            let (store,removed) = work_host::plugins::Store::uninstall_reviewed(record,HOST_VERSION, |_|cleanup()).unwrap();
            assert!(store.records().is_empty() && removed);
            drop(preview);
            assert!(!path.exists());
        }
    });
    fs::write(root.join("passed"), b"ok").unwrap();
}

#[test]
fn workspace_zip_market_delta() {
    use crate::shell::desktop_plugins::WorkspaceZip;
    use work_host::plugins::catalog::market::{Channel, Source};
    let Ok(prior) = std::env::var("WORK_WORKSPACE_MARKET_PREVIOUS") else {
        return;
    };
    let port: u16 = std::env::var("WORK_WORKSPACE_MARKET_TLS_PORT")
        .unwrap()
        .parse()
        .unwrap();
    let current = std::env::var("WORK_WORKSPACE_MARKET_TAR").unwrap();
    let root = std::env::current_dir().unwrap();
    assert_eq!(
        std::env::var_os("RPI_WORK_CONFIG_DIR").unwrap(),
        root.join("config")
    );
    assert_eq!(std::env::var_os("HOME").unwrap(), root.join("home"));
    assert_eq!(std::env::var_os("TMPDIR").unwrap(), root.join("tmp"));
    assert_eq!(std::env::var("RPI_WORK_TLS_TRUST").unwrap(), "exclusive");
    assert!(
        work_host::plugins::Store::load()
            .unwrap()
            .records()
            .is_empty()
    );
    let network = super::NetworkSettings::direct();
    let source = Source::https(&format!(
        "https://127.0.0.1:{port}/delta/latest/download/plugin-index.json"
    ))
    .unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let preview = |digest: &str, previous: Option<&Preview>| {
        runtime.block_on(async {
            let listing = source
                .discover(Channel::IncludePreview, &network)
                .await
                .unwrap();
            let release = &listing.releases[0];
            let (archive, bytes) = release
                .archive_with_progress(&network, HOST_VERSION, &|_| {})
                .await
                .unwrap();
            assert_eq!(archive.sha256(), digest);
            let runtime_hash = WorkspaceZip::runtime_digest(&archive).unwrap();
            let download = release
                .workspace_download(
                    &network,
                    &archive,
                    &runtime_hash,
                    previous.and_then(Preview::download),
                    &|_| {},
                )
                .await?;
            let workspace = WorkspaceZip::downloaded(download, &bytes, HOST_VERSION).unwrap();
            release
                .recheck_install(&network, HOST_VERSION, &archive)
                .await
                .unwrap();
            Ok::<_, work_host::plugins::catalog::market::Error>(Preview {
                archive,
                bytes,
                source: Some(source.identity().to_owned()),
                workspace: Some(workspace),
            })
        })
    };
    let old = preview(&prior, None).unwrap();
    assert_eq!(old.download().unwrap().reused(), 0);
    let (before, _) = save_plugin_archive(&old, None, None, Registration::Standard, || {}).unwrap();
    assert_eq!(before.records()[0].sha256, prior);
    fs::write(root.join("mode"), b"invalid").unwrap();
    assert!(preview(&current, Some(&old)).is_err());
    assert_eq!(
        work_host::plugins::Store::load().unwrap().records()[0].sha256,
        prior
    );
    fs::write(root.join("mode"), b"full").unwrap();
    let fallback = preview(&current, Some(&old)).unwrap();
    assert_eq!(fallback.download().unwrap().reused(), 0);
    drop(fallback);
    fs::write(root.join("mode"), b"range").unwrap();
    let next = preview(&current, Some(&old)).unwrap();
    let reused = next.download().unwrap().reused();
    assert!(reused > 0);
    let (after, _) = save_plugin_archive(
        &next,
        Some(&before.records()[0]),
        None,
        Registration::Standard,
        || {},
    )
    .unwrap();
    assert_eq!(after.records()[0].sha256, current);
    let history = Preview {
        archive: Archive::parse(&old.bytes, HOST_VERSION).unwrap(),
        bytes: old.bytes.clone(),
        source: old.source.clone(),
        workspace: None,
    };
    let rollback = |revision| {
        save_plugin_archive(
            &history,
            Some(&after.records()[0]),
            None,
            Registration::Rollback(revision),
            || {},
        )
    };
    assert!(rollback(before.revision).is_err());
    let (restored, _) = rollback(after.revision).unwrap();
    let record = &restored.records()[0];
    assert_eq!(record.sha256, prior);
    let cleanup = crate::shell::desktop_plugins::cleanup_runtime(record).unwrap();
    let (store, removed) =
        work_host::plugins::Store::uninstall_reviewed(record, HOST_VERSION, |_| cleanup()).unwrap();
    assert!(store.records().is_empty() && removed);
    fs::write(root.join("passed"), reused.to_string()).unwrap();
}
