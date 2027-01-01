use serde_json::{json, Value};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use work_component_api::{
    host::Host,
    mobile::{install_request, Item},
    mobile_review::{Request, State},
    Bundle, InstallRequest,
};

const LOGIN: &str = "owner-login-1";
fn document() -> String {
    json!({"schemaVersion":1,"items":[
        {"id":"a","slot":"mobile.composer.actions","title":"Alpha","operation":"show","text":"example"},
        {"id":"b","slot":"mobile.settings.sections","title":"Beta","operation":"health"},
        {"id":"c","slot":"mobile.settings.sections","title":"Gamma","operation":"health"}
    ]}).to_string()
}
fn install() -> Request {
    Request::Install {
        plugin: "demo.id".into(),
    }
}
fn package() -> InstallRequest {
    install_request(
        "demo.id",
        "1.2.3",
        document(),
        &["a".into(), "b".into()].into(),
    )
    .unwrap()
}
fn change(item: &Item, op: &str, ids: &[&str]) -> Request {
    serde_json::from_value(json!({"operation":op,"plugin":item.plugin,"generation":item.generation,"sha256":item.sha256,"items":ids})).unwrap()
}
fn submit(host: &Host, request: Request) -> String {
    let receipt = host
        .request_review(LOGIN, request, Arc::new(|| true))
        .unwrap();
    let id = &receipt.review_id;
    assert_eq!(id.len(), 32);
    assert!(id
        .bytes()
        .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
    assert_eq!(
        serde_json::to_value(&receipt).unwrap(),
        json!({"reviewId":id,"state":"pending"})
    );
    assert!(host.has_pending_reviews());
    assert!(host.review_receipt("other-login", id).is_err());
    receipt.review_id
}

#[test]
fn strict_request_shape_no_uploads_and_no_implicit_grants() {
    for input in [
        r#"["install","demo.id"]"#,
        r#"{"operation":"install","plugin":"demo.id","plugin":"spoof"}"#,
        r#"{"operation":"install","plugin":"demo.id","url":"https://example.invalid"}"#,
        r#"{"operation":"install","plugin":"demo.id","items":[]}"#,
        r#"{"operation":"install","plugin":"demo.id","document":{}}"#,
        r#"{"operation":"remove","plugin":"demo.id"}"#,
        r#"{"operation":"approve","plugin":"demo.id"}"#,
    ] {
        assert!(serde_json::from_str::<Request>(input).is_err(), "{input}");
    }
    let root = tempfile::tempdir().unwrap();
    let host = Host::open(root.path().into()).unwrap();
    assert!(host
        .request_review(
            LOGIN,
            Request::Install {
                plugin: "../demo.id".into()
            },
            Arc::new(|| true)
        )
        .is_err());
    assert!(host
        .request_review(LOGIN, install(), Arc::new(|| false))
        .is_err());
    let id = submit(
        &host,
        serde_json::from_str(r#"{"operation":"install","plugin":"demo.id"}"#).unwrap(),
    );
    assert!(host
        .request_review(LOGIN, install(), Arc::new(|| true))
        .is_err());
    let review = host.pending_reviews().unwrap().remove(0);
    assert!(host.approve_review(&review).is_err());
    assert!(review
        .preview_install("other", "1.2.3", document())
        .is_err());
    let mut malicious: Value = serde_json::from_str(&document()).unwrap();
    malicious["items"][0]["script"] = json!("run");
    assert!(review
        .preview_install(review.plugin(), "1.2.3", malicious.to_string())
        .is_err());
    let mut preview = review
        .preview_install(review.plugin(), "1.2.3", document())
        .unwrap();
    assert_eq!(preview.items().len(), 3);
    assert!(host.approve_review(&preview).is_err());
    assert!(preview.toggle_install_item("unknown").is_err());
    preview.toggle_install_item("a").unwrap();
    preview.toggle_install_item("b").unwrap();
    assert!(host.catalog().unwrap().is_empty());
    let (before, _) = host.mobile_snapshot().unwrap();
    host.approve_review(&preview).unwrap();
    assert!(!host.has_pending_reviews());
    assert!(host.approve_review(&preview).is_err());
    assert!(host.reject_review(&preview).is_err());
    assert_eq!(
        host.review_receipt(LOGIN, &id).unwrap().state,
        State::Approved
    );
    let (after, catalog) = host.mobile_snapshot().unwrap();
    assert_ne!(before, after);
    assert_eq!(catalog.items.len(), 2);
    assert_eq!(catalog.items[0].sha256, preview.items()[0].sha256);
    assert_eq!(
        host.mobile_invoke(catalog.items[0].clone()).unwrap().text,
        "example"
    );
}

#[test]
fn narrowing_and_removal_are_bound_to_the_exact_installation() {
    let root = tempfile::tempdir().unwrap();
    let open = || Host::open(root.path().into()).unwrap();
    let host = open();
    host.install(package()).unwrap();
    let old = host.mobile_catalog().unwrap().items.remove(0);
    let mut stale = old.clone();
    stale.sha256 = "0".repeat(64);
    for bad in [
        change(&old, "grants", &["a", "a"]),
        change(&old, "grants", &["a", "b"]),
        change(&old, "grants", &["c"]),
        change(&old, "remove", &["a"]),
        change(&stale, "remove", &[]),
    ] {
        assert!(host.request_review(LOGIN, bad, Arc::new(|| true)).is_err());
    }
    let id = submit(&host, change(&old, "remove", &[]));
    let preview = host.pending_reviews().unwrap().remove(0);
    host.remove("demo.id").unwrap();
    host.install(package()).unwrap();
    assert!(host.approve_review(&preview).is_err());
    assert_eq!(
        host.review_receipt(LOGIN, &id).unwrap().state,
        State::Expired
    );
    assert!(host
        .request_review(LOGIN, change(&old, "remove", &[]), Arc::new(|| true))
        .is_err());
    let current = host.mobile_catalog().unwrap().items.remove(0);
    submit(&host, change(&current, "grants", &["b"]));
    let mut preview = host.pending_reviews().unwrap().remove(0);
    assert!(preview.toggle_install_item("a").is_err());
    host.approve_review(&preview).unwrap();
    assert!(host.mobile_invoke(current).is_err());
    drop(host);
    let host = open();
    let items = host.mobile_catalog().unwrap().items;
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].id, "b");
    assert!(host.remove_remote("demo.id").is_err());
    submit(&host, change(&items[0], "remove", &[]));
    host.approve_review(&host.pending_reviews().unwrap()[0])
        .unwrap();
    assert!(host.catalog().unwrap().is_empty());
    assert!(!root.path().join("demo.id.json").exists());
}

#[test]
fn revocation_rejection_and_empty_scope_never_resume_old_access() {
    let root = tempfile::tempdir().unwrap();
    let host = Host::open(root.path().into()).unwrap();
    host.install(package()).unwrap();
    let current = host.mobile_catalog().unwrap().items.remove(0);
    let request = change(&current, "grants", &[]);
    let live = Arc::new(AtomicBool::new(true));
    let check = live.clone();
    let receipt = host
        .request_review(
            LOGIN,
            request.clone(),
            Arc::new(move || check.load(Ordering::Acquire)),
        )
        .unwrap();
    let pending = host.pending_reviews().unwrap().remove(0);
    live.store(false, Ordering::Release);
    assert!(host.approve_review(&pending).is_err());
    assert!(host.review_receipt(LOGIN, &receipt.review_id).is_err());
    assert!(host.mobile_invoke(current.clone()).is_ok());
    let id = submit(&host, request.clone());
    let pending = host.pending_reviews().unwrap().remove(0);
    host.reject_review(&pending).unwrap();
    assert_eq!(
        host.review_receipt(LOGIN, &id).unwrap().state,
        State::Rejected
    );
    assert!(host.approve_review(&pending).is_err());
    assert!(host.mobile_invoke(current.clone()).is_ok());
    submit(&host, request);
    host.approve_review(&host.pending_reviews().unwrap()[0])
        .unwrap();
    assert!(host.mobile_invoke(current).is_err());
    assert!(host.mobile_catalog().unwrap().items.is_empty());
    assert!(host.remove_remote("demo.id").is_err());
    drop(host);
    let host = Host::open(root.path().into()).unwrap();
    assert!(host.catalog().unwrap()[0].grants.is_empty());
    assert!(host.review_receipt(LOGIN, &id).is_err());
}

#[test]
fn noncanonical_component_is_outside_mobile_review() {
    let root = tempfile::tempdir().unwrap();
    let host = Host::open(root.path().into()).unwrap();
    let mut package = package();
    let mut files = package.bundle.files;
    files.insert("index.html".into(), "<p>Custom settings</p>".into());
    package.bundle = Bundle::new(package.bundle.manifest, files).unwrap();
    host.install(package).unwrap();
    let item = host.mobile_catalog().unwrap().items.remove(0);
    for op in ["grants", "remove"] {
        assert!(host
            .request_review(LOGIN, change(&item, op, &[]), Arc::new(|| true))
            .is_err());
    }
    assert!(host.mobile_invoke(item).is_ok());
}

#[test]
fn login_revoked_during_staging_leaves_original_file_and_registry_intact() {
    let root = tempfile::tempdir().unwrap();
    let host = Host::open(root.path().into()).unwrap();
    host.install(package()).unwrap();
    let item = host.mobile_catalog().unwrap().items.remove(0);
    let target = root.path().join("demo.id.json");
    let before = std::fs::read(&target).unwrap();
    let live = Arc::new(AtomicBool::new(true));
    let check = live.clone();
    let dir = root.path().to_owned();
    host.request_review(
        LOGIN,
        change(&item, "grants", &[]),
        Arc::new(move || {
            // Simulate revocation at the last check with the temporary file present.
            if std::fs::read_dir(&dir).unwrap().count() > 1 {
                check.store(false, Ordering::Release);
            }
            check.load(Ordering::Acquire)
        }),
    )
    .unwrap();
    let review = host.pending_reviews().unwrap().remove(0);
    assert!(host.approve_review(&review).is_err());
    assert!(!live.load(Ordering::Acquire));
    assert_eq!(std::fs::read(&target).unwrap(), before);
    assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 1);
    assert!(host.mobile_invoke(item).is_ok());
}
