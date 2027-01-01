use super::*;
use crate::workspace::test_tempdir;

fn header() -> serde_json::Value {
    json!({"schema":1,"archive":"a".repeat(64),"plan":[
        {"action":"install","target":"b".repeat(64)},
        {"action":"reinstall","target":"c".repeat(64)},
        {"action":"update","target":"d".repeat(64)}]})
}

fn receipt(events: &[(usize, &str)]) -> String {
    let mut text = format!("{}\n", header());
    for &(index, state) in events {
        text.push_str(&json!({"index":index,"state":state}).to_string());
        text.push('\n');
    }
    text
}

#[test]
fn old_receipts_preserve_unknown_writes_and_reverse_compensation_order() {
    let mut text = receipt(&[
        (0, "pending"),
        (0, "acknowledged"),
        (1, "pending"),
        (1, "acknowledged"),
        (2, "pending"),
    ]);
    assert!(parse(format!("{text}{{\"index\":0,\"state\":\"retained\"}}\n").as_bytes()).is_none());
    for (index, state) in [
        (1, "compensating"),
        (1, "restored"),
        (0, "compensating"),
        (0, "removed"),
    ] {
        text.push_str(&json!({"index":index,"state":state}).to_string());
        text.push('\n');
    }
    let parsed = parse(text.as_bytes()).unwrap();
    assert_eq!(
        parsed.progress.iter().map(|e| e.state).collect::<Vec<_>>(),
        [State::Removed, State::Restored, State::Pending]
    );
    assert!(parsed.header.management.is_none());
    assert!(parse(format!("{text}{{\"state\":\"verified\"}}\n").as_bytes()).is_none());
    let verified = receipt(&[
        (0, "pending"),
        (0, "unchanged"),
        (1, "pending"),
        (1, "acknowledged"),
        (2, "pending"),
        (2, "acknowledged"),
    ]) + "{\"state\":\"verified\"}\n";
    assert!(parse(verified.as_bytes()).unwrap().verified);
    assert!(parse(format!("{verified}{{\"state\":\"verified\"}}\n").as_bytes()).is_none());
}

#[test]
fn malformed_headers_events_and_truncated_lines_fail_closed() {
    let text = receipt(&[]);
    assert!(parse(text.trim().as_bytes()).is_none());
    for (key, value) in [
        ("schema", json!(0)),
        ("schema", json!(2)),
        ("archive", json!("A".repeat(64))),
        ("path", json!("outside")),
        ("management", json!(null)),
        ("plan", json!([])),
        ("plan", json!([["install", "a".repeat(64)]])),
        ("plan", json!([header()["plan"][0], header()["plan"][0]])),
    ] {
        let mut h = header();
        h[key] = value;
        assert!(parse(format!("{h}\n").as_bytes()).is_none());
    }
    for tail in [
        r#"{"index":0,"state":"pending","index":0}"#,
        r#"{"index":0,"state":"pending","path":"outside"}"#,
        r#"{"index":0,"state":"pending","identity":null}"#,
        r#"[0,"pending"]"#,
        r#"{"index":0,"state":{"pending":null}}"#,
        r#"{"index":1,"state":"pending"}"#,
        r#"{"index":3,"state":"pending"}"#,
        r#"{"index":0,"state":"acknowledged"}"#,
        r#"{"index":0,"state":"planned"}"#,
        r#"{"state":"verified"}"#,
        "{",
        "",
    ] {
        assert!(
            parse(format!("{text}{tail}\n").as_bytes()).is_none(),
            "{tail}"
        );
    }
    for events in [
        vec![(0, "pending"), (0, "pending")],
        vec![(0, "pending"), (0, "acknowledged"), (0, "removed")],
        vec![
            (0, "pending"),
            (0, "acknowledged"),
            (0, "compensating"),
            (0, "restored"),
        ],
        vec![
            (0, "pending"),
            (0, "unchanged"),
            (1, "pending"),
            (1, "unchanged"),
        ],
    ] {
        assert!(parse(receipt(&events).as_bytes()).is_none());
    }
}

#[test]
fn filenames_sizes_and_special_files_are_checked_before_parsing() {
    let temp = test_tempdir();
    let dir = temp.path();
    let valid = "install-AbC123";
    fs::write(dir.join(valid), receipt(&[])).unwrap();
    assert!(read(dir, valid).is_ok());
    for name in [
        "../install-AbC123",
        "install-..\\bad",
        "install-AbC123/..",
        "install-",
        "install-abc1234",
    ] {
        assert!(read(dir, name).is_err());
    }
    File::create(dir.join("install-tooBig"))
        .unwrap()
        .set_len(MAX_BYTES + 1)
        .unwrap();
    assert!(read(dir, "install-tooBig").is_err());
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(dir.join(valid), dir.join("install-000001")).unwrap();
        assert!(read(dir, "install-000001").is_err());
        fs::hard_link(dir.join(valid), dir.join("install-000002")).unwrap();
        assert!(read(dir, "install-000002").is_err());
    }
}

#[cfg(unix)]
mod native {
    use super::*;
    use std::{os::unix::fs::PermissionsExt, sync::Arc};

    fn fixture(base: &Path, mode: &str) -> LocalWorkspace {
        let bin = base.join("native");
        fs::write(&bin, include_bytes!("transaction_native.sh")).unwrap();
        fs::set_permissions(&bin, fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(base.join("mode"), mode).unwrap();
        fs::create_dir_all(base.join("node/rpc/projects/other")).unwrap();
        LocalWorkspace::with_session_dir_and_projects_root(
            bin,
            base.join("node"),
            Some(base.join("sessions")),
            None,
            None,
            None,
        )
        .unwrap()
    }

    // Minimal USTAR input for the actual archive verifier and native installer.
    fn archive(payload: &str) -> Arc<Archive> {
        let manifest=json!({"schemaVersion":2,"id":"fixture","name":"Fixture","version":"1.0.0","engines":{"work":"*"},"resources":[{"kind":"package","name":"last","version":"1.0.0","source":{"type":"bundled","path":"resources/last"}}]}).to_string();
        let mut tar = Vec::new();
        for (path, bytes) in [
            ("plugin.json", manifest.as_bytes()),
            ("resources/last/prompts/test.md", payload.as_bytes()),
        ] {
            let mut block = [0_u8; 512];
            block[..path.len()].copy_from_slice(path.as_bytes());
            block[124..136].copy_from_slice(format!("{:011o}\0", bytes.len()).as_bytes());
            block[148..156].fill(b' ');
            block[156] = b'0';
            block[257..265].copy_from_slice(b"ustar\x0000");
            let sum: usize = block.iter().map(|&v| usize::from(v)).sum();
            block[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
            tar.extend(block);
            tar.extend(bytes);
            tar.resize(tar.len().next_multiple_of(512), 0);
        }
        tar.resize(tar.len() + 1024, 0);
        Arc::new(Archive::parse(&tar, "1.0.0").unwrap())
    }

    #[tokio::test]
    async fn lost_single_write_is_never_replayed_or_assumed_successful() {
        let temp = test_tempdir();
        let base = temp.path();
        let owner = fixture(base, "lost");
        assert!(
            owner
                .local_plugin_transactions()
                .await
                .unwrap()
                .receipts
                .is_empty()
        );
        let tar = archive("private");
        assert!(
            owner
                .install_local_plugin_resources(tar.clone())
                .await
                .is_err()
        );
        let directory = base.join("node").join(JOURNALS);
        fs::write(directory.join("install-broken"), "{").unwrap();
        let list = owner.local_plugin_transactions().await.unwrap();
        assert_eq!(list.rejected, 1);
        assert_eq!(list.receipts.len(), 1);
        let id = &list.receipts[0].id;
        let review = owner
            .inspect_local_plugin_transaction(id, Some(&tar))
            .await
            .unwrap();
        assert_eq!(review.next, "resolve_unknown_write");
        assert_eq!(review.items[0].state, State::Pending);
        assert_eq!(review.items[0].archive_state, Some("exact"));
        assert!(review.registration_check.is_none());
        assert!(
            owner
                .inspect_local_plugin_transaction(id, Some(&archive("wrong")))
                .await
                .is_err()
        );
        assert!(
            owner
                .archive_local_plugin_transaction(id, &"0".repeat(64))
                .await
                .is_err()
        );
        fs::write(base.join("revoked"), "").unwrap();
        assert!(
            owner
                .archive_local_plugin_transaction(id, &review.archive_confirmation)
                .await
                .is_err()
        );
        assert!(directory.join(id).exists());
        fs::remove_file(base.join("revoked")).unwrap();
        let review = owner
            .inspect_local_plugin_transaction(id, None)
            .await
            .unwrap();
        let original = fs::read(directory.join(id)).unwrap();
        owner
            .archive_local_plugin_transaction(id, &review.archive_confirmation)
            .await
            .unwrap();
        assert!(
            owner
                .local_plugin_transactions()
                .await
                .unwrap()
                .receipts
                .is_empty()
        );
        let saved = fs::read_dir(directory.join("reviewed"))
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        assert_eq!(fs::read(saved.join(id)).unwrap(), original);
        assert!(
            owner
                .archive_local_plugin_transaction(id, &review.archive_confirmation)
                .await
                .is_err()
        );
        assert!(base.join("package-last.facts").exists());
        assert_eq!(
            fs::read_to_string(base.join("log")).unwrap(),
            "install last\n"
        );
    }

    #[tokio::test]
    async fn registration_requires_exact_snapshot_current_capabilities_and_fresh_readback() {
        let temp = test_tempdir();
        let base = temp.path();
        let owner = fixture(base, "success");
        let tar = archive("original");
        owner
            .install_local_plugin_resources(tar.clone())
            .await
            .unwrap();
        let catalog = owner.native_global_catalog().await.unwrap();
        let entry = catalog.resources.iter().find(|e| e.name == "last").unwrap();
        let id = "install-test00";
        let path = base.join("node").join(JOURNALS).join(id);
        let header = json!({"schema":SCHEMA,"archive":tar.sha256(),"management":management_digest(&catalog),"plan":[{"action":"install","target":Archive::digest(b"Package last")}]});
        let ack = json!({"index":0,"state":"acknowledged","identity":identity(&entry.facts)});
        fs::write(
            &path,
            format!("{header}\n{{\"index\":0,\"state\":\"pending\"}}\n{ack}\n"),
        )
        .unwrap();
        let review = owner
            .inspect_local_plugin_transaction(id, Some(&tar))
            .await
            .unwrap();
        assert!(review.registration_check.is_some());
        assert_eq!(review.next, "review_registration");
        fs::write(base.join("revoked"), "").unwrap();
        assert!(
            !owner
                .inspect_local_plugin_transaction(id, Some(&tar))
                .await
                .is_ok_and(|r| r.registration_check.is_some())
        );
        fs::remove_file(base.join("revoked")).unwrap();
        let facts_path = base.join("package-last.facts");
        let mut facts = entry.facts.clone();
        facts["observed"]["sha256"] = json!("c".repeat(64));
        fs::write(&facts_path, facts.to_string()).unwrap();
        assert!(
            owner
                .inspect_local_plugin_transaction(id, Some(&tar))
                .await
                .unwrap()
                .registration_check
                .is_none()
        );
        fs::write(&facts_path, entry.facts.to_string()).unwrap();
        let source = Path::new(entry.facts["source"].as_str().unwrap());
        assert!(source.starts_with(base));
        fs::remove_dir_all(source).unwrap();
        assert!(
            owner
                .inspect_local_plugin_transaction(id, Some(&tar))
                .await
                .unwrap()
                .registration_check
                .is_none()
        );
        assert!(!source.exists());
        assert_eq!(
            fs::read_to_string(base.join("log")).unwrap(),
            "install last\n"
        );
    }
}
