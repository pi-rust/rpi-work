use super::*;
use work_core::components::mobile_review::Request;

#[test]
fn file_preview_pins_content_and_loopback_cannot_decide() {
    let root = tempfile::tempdir().unwrap();
    let local = work_client::LocalWorkspace::with_session_dir(
        std::env::current_exe().unwrap(),
        root.path().join("node"),
        Some(root.path().join("sessions")),
    )
    .unwrap();
    let owner = local.node_owner();
    let host = owner.component_host();
    let client = work_client::WorkspaceClient::Local(Arc::new(local));
    assert!(!client.has_mobile_reviews());
    host.request_review(
        "login-1",
        Request::Install {
            plugin: "sample".into(),
        },
        Arc::new(|| true),
    )
    .unwrap();
    assert!(client.has_mobile_reviews());
    let review = client.pending_mobile_reviews().unwrap().remove(0);
    let doc = r#"{"schemaVersion":1,"items":[{"id":"item","title":"Header","slot":"mobile.settings.sections","operation":"show","text":"reviewed"}]}"#;
    for name in ["other@1.0.0.json", "sample.json", "sample@bad.json"] {
        let path = root.path().join(name);
        std::fs::write(&path, doc).unwrap();
        assert!(preview_file(&review, &path).is_none());
    }
    let path = root.path().join("sample@1.0.0.json");
    std::fs::write(&path, doc).unwrap();
    #[cfg(unix)]
    {
        let link = root.path().join("sample@1.1.0.json");
        std::os::unix::fs::symlink(&path, &link).unwrap();
        assert!(preview_file(&review, &link).is_none());
    }
    let mut preview = preview_file(&review, &path).unwrap();
    assert!(preview.keep().is_empty());
    preview.toggle_install_item("item").unwrap();
    std::fs::write(path, doc.replace("reviewed", "replacement")).unwrap();
    let remote = work_client::WorkspaceClient::new("http://127.0.0.1:0").unwrap();
    assert!(!remote.has_mobile_reviews());
    assert!(matches!(
        remote.pending_mobile_reviews(),
        Err(work_client::ClientError::Unsupported { .. })
    ));
    assert!(remote.approve_mobile_review(&preview).is_err());
    assert!(remote.reject_mobile_review(&preview).is_err());
    client.approve_mobile_review(&preview).unwrap();
    assert!(!client.has_mobile_reviews());
    let item = host.mobile_catalog().unwrap().items.remove(0);
    assert_eq!(host.mobile_invoke(item).unwrap().text, "reviewed");
}
