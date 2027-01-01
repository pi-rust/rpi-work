//! Exercise the public installer, real snapshot CLI adapter and global catalog.
use super::{Archive, ExtensionChanges, LocalWorkspace};
use crate::workspace::test_tempdir;
use serde_json::json;
use std::{fs, os::unix::fs::PermissionsExt, path::Path, sync::Arc, time::Duration};
use work_plugin_api::ExtensionChange;

fn fixture(base: &Path, mode: &str) -> LocalWorkspace {
    let executable = base.join("native");
    fs::write(&executable, include_bytes!("transaction_native.sh")).unwrap();
    fs::set_permissions(&executable, fs::Permissions::from_mode(0o700)).unwrap();
    fs::write(base.join("mode"), mode).unwrap();
    fs::create_dir_all(base.join("node/rpc/projects/other")).unwrap();
    LocalWorkspace::with_session_dir_and_projects_root(
        executable,
        base.join("node"),
        Some(base.join("sessions")),
        None,
        None,
        None,
    )
    .unwrap()
}

// Write only the fixed USTAR fields used by Archive::parse, without a test dependency.
fn append(tar: &mut Vec<u8>, path: &str, bytes: &[u8]) {
    let mut header = [0_u8; 512];
    header[..path.len()].copy_from_slice(path.as_bytes());
    header[124..136].copy_from_slice(format!("{:011o}\0", bytes.len()).as_bytes());
    header[148..156].fill(b' ');
    header[156] = b'0';
    header[257..265].copy_from_slice(b"ustar\x0000");
    let sum: usize = header.iter().map(|&b| usize::from(b)).sum();
    header[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    tar.extend(header);
    tar.extend(bytes);
    tar.resize(tar.len().next_multiple_of(512), 0);
}

fn archive(names: &[&str], extension: bool, payload: &str) -> Arc<Archive> {
    let mut tar = Vec::new();
    let mut resources = Vec::new();
    for name in names {
        let (kind, source) = if extension {
            let path = format!("resources/{name}.{}", std::env::consts::DLL_EXTENSION);
            append(&mut tar, &path, payload.as_bytes());
            (
                "extension",
                json!({"type":"prebuilt","targets":{(work_plugin_api::target()):path}}),
            )
        } else {
            let path = format!("resources/{name}");
            append(
                &mut tar,
                &format!("{path}/prompts/example.md"),
                payload.as_bytes(),
            );
            ("package", json!({"type":"bundled","path":path}))
        };
        resources.push(json!({"name":name,"kind":kind,"version":"1.0.0","source":source}));
    }
    let manifest = json!({"schemaVersion":2,"id":"transaction-test","name":"Transaction test","version":"1.0.0",
        "engines":{"work":"*"},"resources":resources});
    append(&mut tar, "plugin.json", manifest.to_string().as_bytes());
    tar.resize(tar.len() + 1024, 0);
    Arc::new(Archive::parse(&tar, "1.0.0").unwrap())
}

fn log(base: &Path) -> String {
    fs::read_to_string(base.join("log")).unwrap()
}

#[tokio::test]
async fn verified_batch_reuses_exact_resources_without_new_writes() {
    let root = test_tempdir();
    let owner = fixture(root.path(), "success");
    let input = archive(&["alpha", "beta"], false, "new");
    for reused in [false, true] {
        let results = owner
            .install_local_plugin_resources(input.clone())
            .await
            .unwrap();
        assert_eq!(results.len(), 2);
        assert!(results.iter().all(|result| result.reused == reused));
    }
    assert_eq!(log(root.path()), "install alpha\ninstall beta\n");
    assert_eq!(
        fs::read_dir(root.path().join("node/artifacts/plugin-transactions"))
            .unwrap()
            .count(),
        0
    );
}

#[tokio::test]
async fn lost_reply_leaves_unknown_target_and_compensates_only_prior_writes_in_reverse() {
    let root = test_tempdir();
    let base = root.path();
    let owner = fixture(base, "lost");
    let input = archive(&["alpha", "beta", "last"], false, "private-payload");
    let error = owner
        .install_local_plugin_resources(input.clone())
        .await
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("plugin_install_unconfirmed Package last"),
        "{error}"
    );
    assert!(error.contains("removed Package alpha"), "{error}");
    assert_eq!(
        log(base),
        "install alpha\ninstall beta\ninstall last\nremove beta\nremove alpha\n"
    );
    assert!(base.join("package-last.facts").exists());
    let receipt = fs::read_dir(base.join("node/artifacts/plugin-transactions"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let text = fs::read_to_string(receipt).unwrap();
    assert!(text.contains(input.sha256()));
    assert!(text.contains("pending") && text.contains("removed"));
    for private in ["private-payload", "alpha", "last", base.to_str().unwrap()] {
        assert!(!text.contains(private));
    }
}

#[tokio::test]
async fn uncertain_ownership_reference_failure_and_revocation_never_remove() {
    for mode in ["legacy", "drift", "corrupt", "revoked"] {
        let root = test_tempdir();
        let owner = fixture(root.path(), mode);
        let error = owner
            .install_local_plugin_resources(archive(&["alpha", "last"], false, "new"))
            .await
            .unwrap_err();
        assert_eq!(
            log(root.path()),
            "install alpha\ninstall last\n",
            "{mode} {error}"
        );
        assert!(root.path().join("package-alpha.facts").exists());
    }
}

#[tokio::test]
async fn final_readback_failure_and_refused_compensation_are_not_success() {
    for mode in ["readback", "denied"] {
        let root = test_tempdir();
        let owner = fixture(root.path(), mode);
        let error = owner
            .install_local_plugin_resources(archive(&["alpha", "last"], false, "new"))
            .await
            .unwrap_err()
            .to_string();
        assert_eq!(
            log(root.path()),
            "install alpha\ninstall last\nremove alpha\n",
            "{mode} {error}"
        );
        assert!(
            error.contains(if mode == "denied" {
                "review Package alpha"
            } else {
                "removed Package alpha"
            }),
            "{error}"
        );
        assert_eq!(
            root.path().join("package-alpha.facts").exists(),
            mode == "denied"
        );
    }
}

#[tokio::test]
async fn shared_extension_is_retained_and_reinstall_restores_exact_previous_snapshot() {
    let root = test_tempdir();
    let base = root.path();
    let owner = fixture(base, "fail");
    let shared = ExtensionChanges::from([("alpha".into(), ExtensionChange::Shared)]);
    let original = archive(&["alpha", "last"], true, "original");
    let error = owner
        .install_local_plugin_with_changes(original.clone(), shared)
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("retained Extension alpha"), "{error}");
    let previous = fs::read(base.join("extension-alpha.facts")).unwrap();
    fs::write(base.join("mode"), "success").unwrap();
    owner
        .install_local_plugin_resources(original.clone())
        .await
        .unwrap();
    fs::write(base.join("mode"), "fail").unwrap();
    let approved = original
        .extension_identities()
        .into_iter()
        .map(|(name, key)| (name, ExtensionChange::Reinstall(key)))
        .collect();
    let error = owner
        .install_local_plugin_with_changes(archive(&["alpha", "last"], true, "new"), approved)
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("restored Extension alpha"), "{error}");
    assert!(log(base).ends_with("reinstall alpha\nreinstall last\nreinstall alpha\n"));
    assert_eq!(
        fs::read(base.join("extension-alpha.facts")).unwrap(),
        previous
    );
}

#[tokio::test]
async fn disconnected_caller_cannot_release_lease_during_compensation() {
    let root = test_tempdir();
    let base = root.path();
    let owner = fixture(base, "hold");
    let installer = owner.clone();
    let task = tokio::spawn(async move {
        installer
            .install_local_plugin_resources(archive(&["alpha", "last"], false, "new"))
            .await
    });
    tokio::time::timeout(Duration::from_secs(8), async {
        while !fs::read_to_string(base.join("log"))
            .unwrap_or_default()
            .contains("install last")
        {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    task.abort();
    assert!(task.await.is_err());
    assert!(owner.inner.lifecycle.try_write().is_err());
    fs::write(base.join("release"), "").unwrap();
    let _lease = tokio::time::timeout(Duration::from_secs(8), owner.inner.lifecycle.write())
        .await
        .unwrap();
    assert_eq!(log(base), "install alpha\ninstall last\nremove alpha\n");
}

#[tokio::test]
async fn saved_global_project_reference_prevents_removal() {
    use super::super::{
        NativeApply, NativeKind, NativeScope, NativeSelection, NativeTools,
        commit_project_resource_intent, resource_reference,
    };
    let root = test_tempdir();
    let base = root.path();
    let owner = fixture(base, "fail");
    let facts = json!({"recordedDigest":"a".repeat(64),"path":base.join("global/alpha")});
    let reference = resource_reference(
        "other",
        NativeScope::Global,
        NativeKind::Package,
        "alpha",
        &facts,
    )
    .unwrap();
    let request = NativeApply {
        expected_revision: 0,
        operation_id: "saved-package".into(),
        supersedes_operation_id: None,
        target: NativeSelection {
            main_package: reference,
            package_instructions: Vec::new(),
            skills: Vec::new(),
            extensions: Vec::new(),
            tools: NativeTools::Default {},
            supplementary_instructions: String::new(),
        },
    };
    commit_project_resource_intent(&owner.project_resource_path("other"), &request, None).unwrap();
    let error = owner
        .install_local_plugin_resources(archive(&["alpha", "last"], false, "new"))
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("review Package alpha"), "{error}");
    assert_eq!(log(base), "install alpha\ninstall last\n");
    assert!(base.join("package-alpha.facts").exists());
}

#[tokio::test]
async fn altered_previous_snapshot_never_becomes_restore_input() {
    let root = test_tempdir();
    let base = root.path();
    let owner = fixture(base, "success");
    let original = archive(&["alpha", "last"], true, "original");
    owner
        .install_local_plugin_resources(original.clone())
        .await
        .unwrap();
    let facts: serde_json::Value =
        serde_json::from_slice(&fs::read(base.join("extension-alpha.facts")).unwrap()).unwrap();
    let source = Path::new(facts["source"].as_str().unwrap());
    assert!(source.starts_with(base));
    fs::write(source, "tampered").unwrap();
    fs::write(base.join("mode"), "fail").unwrap();
    let changes = original
        .extension_identities()
        .into_iter()
        .map(|(name, key)| (name, ExtensionChange::Reinstall(key)))
        .collect();
    let error = owner
        .install_local_plugin_with_changes(archive(&["alpha", "last"], true, "new"), changes)
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("retained Extension alpha"), "{error}");
    assert_eq!(
        log(base),
        "install alpha\ninstall last\nreinstall alpha\nreinstall last\n"
    );
}

#[tokio::test]
async fn forged_receipt_is_neither_success_nor_removal_authority() {
    let root = test_tempdir();
    let base = root.path();
    let owner = fixture(base, "forged");
    let error = owner
        .install_local_plugin_resources(archive(&["alpha", "last"], false, "new"))
        .await
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("plugin_install_unconfirmed Package alpha"),
        "{error}"
    );
    assert_eq!(log(base), "install alpha\n");
    assert!(base.join("package-alpha.facts").exists());
}

#[tokio::test]
async fn journal_symlink_blocks_batch_before_any_native_mutation() {
    let root = test_tempdir();
    let base = root.path();
    let owner = fixture(base, "success");
    fs::create_dir_all(base.join("node/artifacts")).unwrap();
    fs::create_dir(base.join("outside")).unwrap();
    std::os::unix::fs::symlink(
        base.join("outside"),
        base.join("node/artifacts/plugin-transactions"),
    )
    .unwrap();
    assert!(
        owner
            .install_local_plugin_resources(archive(&["alpha", "last"], false, "new"))
            .await
            .is_err()
    );
    assert!(!base.join("log").exists());
    assert_eq!(fs::read_dir(base.join("outside")).unwrap().count(), 0);
}
