use serde_json::{json, Value};
use std::sync::Arc;
use work_component_api::{
    host::Host,
    mobile::{Catalog, Item, Reply},
    Action, Bundle, Call, InstallRequest, Manifest,
};

fn show() -> Value {
    json!({"id":"hello", "slot":"mobile.composer.actions", "title":"Hello", "operation":"show", "text":"Hi\nthere\t!"})
}

fn entries() -> Vec<Value> {
    vec![
        show(),
        json!({"id":"note", "slot":"mobile.composer.context.items", "title":"Note", "operation":"context", "text":"Example"}),
        json!({"id":"info", "slot":"mobile.settings.sections", "title":"Info", "operation":"health"}),
    ]
}

fn package(plugin: &str, items: Vec<Value>) -> Result<Bundle, String> {
    let mut manifest: Manifest = serde_json::from_value(json!({
        "schemaVersion":1, "id":plugin, "version":"1.2.3", "title":"Sample", "description":"",
        "panels":[{"id":"settings", "slot":"settings", "protocol":1, "title":"Settings", "entry":"index.html"}],
        "actions":{}
    })).unwrap();
    for entry in &items {
        let id = entry["id"].as_str().unwrap();
        manifest.actions.insert(
            id.into(),
            Action {
                capability: format!("node.mobile.{id}"),
                local_only: false,
            },
        );
    }
    Bundle::new(
        manifest,
        [
            ("index.html".into(), "<p>Settings</p>".into()),
            (
                "mobile.json".into(),
                json!({"schemaVersion":1,"items":items}).to_string(),
            ),
        ]
        .into(),
    )
}

fn request(bundle: Bundle, ids: &[&str]) -> InstallRequest {
    InstallRequest {
        bundle,
        grants: ids.iter().map(|id| format!("node.mobile.{id}")).collect(),
    }
}

#[test]
fn only_exact_granted_items_resolve_without_handlers() {
    let root = tempfile::tempdir().unwrap();
    let host = Host::open(root.path().into()).unwrap();
    let bundle = package("demo", entries()).unwrap();
    assert!(host.register_builtin(bundle.clone()).is_err());
    assert!(host
        .register_capability(
            "node.mobile.hello",
            false,
            Arc::new(|_, _| panic!("unexpected handler"))
        )
        .is_err());
    assert!(host.install(request(bundle.clone(), &["extra"])).is_err());
    let installed = host.install(request(bundle, &["hello", "info"])).unwrap();
    assert_eq!(host.panel("demo", "settings").unwrap(), "<p>Settings</p>");
    assert!(host.panel("demo", "mobile.json").is_err());
    for local in [false, true] {
        let call = Call {
            action: "hello".into(),
            arguments: json!({}),
            expected_sha256: Some(installed.sha256.clone()),
        };
        assert_eq!(
            host.call("demo", call, local).unwrap_err(),
            "mobile_invocation_required"
        );
    }
    let catalog = host.mobile_catalog().unwrap();
    assert_eq!(catalog.schema_version, 1);
    assert_eq!(catalog.items.len(), 2);
    let hello = &catalog.items[0];
    assert_eq!(hello.sha256, installed.sha256);
    assert_eq!(hello.generation.len(), 64);
    assert!(hello
        .generation
        .bytes()
        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
    let reply = host.mobile_invoke(hello.clone()).unwrap();
    assert_eq!(reply.item, *hello);
    assert_eq!(reply.text, "Hi\nthere\t!");
    assert_eq!(
        host.mobile_invoke(catalog.items[1].clone()).unwrap().text,
        "version=1.2.3\ngranted=2"
    );
    let note = Item {
        id: "note".into(),
        title: "Note".into(),
        slot: "mobile.composer.context.items".into(),
        operation: "context".into(),
        ..hello.clone()
    };
    assert!(host.mobile_invoke(note).is_err());
    let wire = serde_json::to_value(&catalog).unwrap();
    assert_eq!(wire["schemaVersion"], 1);
    assert_eq!(
        serde_json::from_value::<Catalog>(wire.clone()).unwrap(),
        catalog
    );
    assert!(!wire.to_string().contains("Example"));
    let mut bad = wire;
    bad["extra"] = json!(true);
    assert!(serde_json::from_value::<Catalog>(bad).is_err());
    let mut bad = serde_json::to_value(&reply).unwrap();
    assert_eq!(serde_json::from_value::<Reply>(bad.clone()).unwrap(), reply);
    bad["action"] = json!("send");
    assert!(serde_json::from_value::<Reply>(bad).is_err());
    let mut bad = serde_json::to_value(hello).unwrap();
    for field in [
        "plugin",
        "id",
        "slot",
        "title",
        "sha256",
        "generation",
        "operation",
    ] {
        let mut modified = bad.clone();
        modified[field] = json!("changed");
        assert!(
            host.mobile_invoke(serde_json::from_value(modified).unwrap())
                .is_err(),
            "{field}"
        );
    }
    let positional = json!([
        hello.plugin,
        hello.id,
        hello.slot,
        hello.title,
        hello.sha256,
        hello.generation,
        hello.operation
    ]);
    assert!(serde_json::from_value::<Item>(positional).is_err());
    bad["draft"] = json!("injected");
    assert!(serde_json::from_value::<Item>(bad).is_err());
}

#[test]
fn stale_clicks_fail_on_install_removal_reinstall_and_restart() {
    let root = tempfile::tempdir().unwrap();
    let open = || Host::open(root.path().into()).unwrap();
    let host = open();
    let bundle = package("demo", entries()).unwrap();
    host.install(request(bundle.clone(), &["note"])).unwrap();
    let current = |host: &Host| host.mobile_catalog().unwrap().items.remove(0);
    let first = current(&host);
    assert_eq!(host.mobile_invoke(first.clone()).unwrap().text, "Example");
    host.install(request(package("other", entries()).unwrap(), &[]))
        .unwrap();
    let next = current(&host);
    assert!(host.mobile_invoke(first).is_err());
    host.remove("other").unwrap();
    assert!(host.mobile_invoke(next).is_err());
    let old = current(&host);
    host.remove("demo").unwrap();
    assert!(host.mobile_catalog().unwrap().items.is_empty());
    assert!(host.mobile_invoke(old.clone()).is_err());
    host.install(request(bundle.clone(), &["note"])).unwrap();
    let fresh = current(&host);
    assert_eq!(old.sha256, fresh.sha256);
    assert_ne!(old.generation, fresh.generation);
    assert!(host.mobile_invoke(old).is_err());
    drop(host);
    let host = open();
    assert!(host.mobile_invoke(fresh).is_err());
    assert_eq!(host.mobile_invoke(current(&host)).unwrap().text, "Example");
    host.remove("demo").unwrap();
    host.install(request(bundle, &[])).unwrap();
    drop(host);
    assert!(open().mobile_catalog().unwrap().items.is_empty());
}

#[test]
fn declarations_are_digest_bound_settings_only_and_bijective() {
    let bundle = package("demo", entries()).unwrap();
    let mut corrupt = bundle.clone();
    corrupt.files.get_mut("mobile.json").unwrap().push(' ');
    assert!(corrupt.validate().is_err());
    let mut inspector = bundle.manifest.clone();
    inspector.panels[0].slot = "inspector.tabs".into();
    assert!(Bundle::new_desktop_inspector(inspector, bundle.files.clone()).is_err());
    for case in [
        "panel",
        "missing",
        "nested",
        "unknown",
        "alias",
        "local",
        "orphan",
        "duplicate",
    ] {
        let Bundle {
            mut manifest,
            mut files,
            ..
        } = bundle.clone();
        match case {
            "panel" => manifest.panels[0].entry = "mobile.json".into(),
            "missing" => {
                files.remove("mobile.json");
            }
            "nested" => {
                files.insert("dir/mobile.json".into(), "{}".into());
            }
            "unknown" => {
                manifest.actions.remove("hello");
            }
            "alias" => {
                manifest.actions.get_mut("hello").unwrap().capability = "node.mobile.note".into()
            }
            "local" => manifest.actions.get_mut("hello").unwrap().local_only = true,
            "orphan" => {
                manifest.actions.insert(
                    "extra".into(),
                    Action {
                        capability: "node.mobile.extra".into(),
                        local_only: false,
                    },
                );
            }
            "duplicate" => {
                let mut values = entries();
                values[1] = show();
                files.insert(
                    "mobile.json".into(),
                    json!({"schemaVersion":1,"items":values}).to_string(),
                );
            }
            _ => unreachable!(),
        }
        assert!(Bundle::new(manifest, files).is_err(), "{case}");
    }
    let items = serde_json::to_string(&entries()).unwrap();
    for invalid in [
        "{".into(),
        format!("[1,{items}]"),
        format!(r#"{{"schemaVersion":1,"schemaVersion":1,"items":{items}}}"#),
        format!(r#"{{"schemaVersion":2,"items":{items}}}"#),
        format!(r#"{{"schemaVersion":1,"code":"run","items":{items}}}"#),
    ] {
        let mut files = bundle.files.clone();
        files.insert("mobile.json".into(), invalid);
        assert!(Bundle::new(bundle.manifest.clone(), files).is_err());
    }
}

#[test]
fn ids_slots_and_plain_text_use_protocol_byte_limits() {
    for slot in [
        "mobile.composer.actions",
        "mobile.composer.context.items",
        "mobile.message.actions",
        "mobile.message.footer",
        "mobile.session.actions",
        "mobile.session.decorations",
        "mobile.workspace.cards",
        "mobile.notification.items",
        "mobile.settings.sections",
        "mobile.bottom.sheet",
    ] {
        let mut value = show();
        value["slot"] = json!(slot);
        package("demo", vec![value]).unwrap();
    }
    let mut exact = show();
    exact["title"] = json!("中".repeat(40));
    exact["text"] = json!("é".repeat(2048));
    let id = "x".repeat(96);
    exact["id"] = json!(id);
    let root = tempfile::tempdir().unwrap();
    let host = Host::open(root.path().into()).unwrap();
    host.install(request(package(&id, vec![exact]).unwrap(), &[&id]))
        .unwrap();
    let reply = host
        .mobile_invoke(host.mobile_catalog().unwrap().items.remove(0))
        .unwrap();
    assert_eq!(reply.text.len(), 4096);
    for (field, bad) in [
        ("id", json!("..")),
        ("id", json!(".")),
        ("id", json!("a/b")),
        ("id", json!("x".repeat(97))),
        ("slot", json!("mobile.unknown")),
        ("slot", json!("desktop.settings")),
        ("title", json!("\tX")),
        ("title", json!("\nX")),
        ("title", json!(" ")),
        ("title", json!(format!("{}x", "中".repeat(40)))),
        ("title", json!("X\u{202e}")),
        ("text", json!("\n\t")),
        ("text", json!(format!("{}x", "é".repeat(2048)))),
        ("text", json!("a\r")),
        ("text", json!("a\0")),
        ("text", json!("a\u{2066}")),
        ("text", json!("a\u{061c}")),
        ("text", json!("a\u{200f}")),
        ("text", Value::Null),
        ("operation", json!("context")),
        ("operation", json!("health")),
        ("operation", json!("send")),
        ("script", json!("execute")),
        ("session", json!("other")),
        ("arguments", json!({})),
    ] {
        let mut item = show();
        item[field] = bad;
        assert!(package("demo", vec![item]).is_err(), "{field}");
    }
}

#[test]
fn limit_counts_effective_grants_across_packages_before_persistence() {
    let root = tempfile::tempdir().unwrap();
    let host = Host::open(root.path().into()).unwrap();
    let items: Vec<_> = (0..32)
        .map(|n| {
            let mut entry = show();
            entry["id"] = json!(format!("item{n}"));
            entry
        })
        .collect();
    let mut too_many = items.clone();
    too_many.push(show());
    assert!(package("over", too_many).is_err());
    for plugin in ["a", "b"] {
        let bundle = package(plugin, items.clone()).unwrap();
        let grants = bundle
            .manifest
            .actions
            .values()
            .map(|a| a.capability.clone())
            .collect();
        host.install(InstallRequest { bundle, grants }).unwrap();
    }
    host.install(request(package("ungranted", entries()).unwrap(), &[]))
        .unwrap();
    let full = host.mobile_catalog().unwrap();
    assert_eq!(full.items.len(), 64);
    let extra = request(package("extra", entries()).unwrap(), &["hello"]);
    assert!(host.install(extra.clone()).is_err());
    assert_eq!(host.mobile_catalog().unwrap(), full);
    assert!(!root.path().join("extra.json").exists());
    drop(host);
    let host = Host::open(root.path().into()).unwrap();
    assert_eq!(host.mobile_catalog().unwrap().items.len(), 64);
    host.remove("a").unwrap();
    host.install(extra).unwrap();
    assert_eq!(host.mobile_catalog().unwrap().items.len(), 33);
}

#[test]
fn legacy_grant_does_not_authorize_a_mobile_item_or_its_reinstallation() {
    let root = tempfile::tempdir().unwrap();
    let host = Host::open(root.path().into()).unwrap();
    let mut mixed = package("demo", entries()).unwrap();
    mixed.manifest.actions.insert(
        "legacy".into(),
        Action {
            capability: "test.legacy".into(),
            local_only: false,
        },
    );
    let bundle = Bundle::new(mixed.manifest, mixed.files).unwrap();
    host.register_capability("test.legacy", false, Arc::new(|_, _| Ok(json!("ok"))))
        .unwrap();
    host.install(InstallRequest {
        bundle: bundle.clone(),
        grants: ["test.legacy".into()].into(),
    })
    .unwrap();
    assert!(host.mobile_catalog().unwrap().items.is_empty());
    let call = Call {
        action: "legacy".into(),
        expected_sha256: None,
        arguments: json!({}),
    };
    assert_eq!(host.call("demo", call.clone(), false).unwrap(), json!("ok"));
    host.remove("demo").unwrap();
    host.install(request(bundle, &["hello"])).unwrap();
    assert!(host.call("demo", call, false).is_err());
    assert_eq!(host.mobile_catalog().unwrap().items.len(), 1);
    drop(host);
    let file = root.path().join("demo.json");
    let mut persisted: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert!(persisted.get("mobile").is_none());
    assert!(persisted.get("generation").is_none());
    persisted["bundle"]["files"]["mobile.json"] = json!("{}");
    std::fs::write(file, serde_json::to_vec(&persisted).unwrap()).unwrap();
    assert!(Host::open(root.path().into()).is_err());
}

#[test]
fn remote_removal_cannot_retire_even_an_ungranted_mobile_registration() {
    let root = tempfile::tempdir().unwrap();
    let host = Host::open(root.path().into()).unwrap();
    let bundle = package("mobile-test", entries()).unwrap();
    host.install(request(bundle, &[])).unwrap();
    assert_eq!(
        host.remove_remote("mobile-test").unwrap_err(),
        "mobile_local_remove_required"
    );
    let reloaded = Host::open(root.path().into()).unwrap();
    assert_eq!(reloaded.catalog().unwrap().len(), 1);
    reloaded.remove("mobile-test").unwrap();
    assert_eq!(reloaded.catalog().unwrap().len(), 0);
}

#[test]
fn native_views_preserve_v1_and_require_a_fresh_exact_grant() {
    let root = tempfile::tempdir().unwrap();
    let host = Host::open(root.path().into()).unwrap();
    let document = include_str!("../../../../examples/mobile-actions/native.json");
    let install = || {
        work_component_api::mobile::install_request(
            "example.mobile",
            "1.0.0",
            document.into(),
            &["preferences".to_owned()].into(),
        )
        .unwrap()
    };
    host.install(install()).unwrap();
    let catalog = host.mobile_catalog().unwrap();
    assert!(catalog.valid());
    assert_eq!(catalog.items.len(), 1);
    let selected = catalog.items[0].clone();
    assert_eq!(selected.operation, "show");
    assert_eq!(selected.id, "preferences");
    let reply = host.mobile_invoke(selected.clone()).unwrap();
    assert!(reply.matches(&selected));
    let source: Value = serde_json::from_str(document).unwrap();
    assert_eq!(source["items"][1]["text"], reply.text);
    let mut extra = serde_json::to_value(&selected).unwrap();
    extra["fields"] = json!({"Label": "never sent"});
    assert!(serde_json::from_value::<Item>(extra).is_err());
    let mut unapproved = selected.clone();
    unapproved.id = "notice".into();
    unapproved.slot = "mobile.notification.items".into();
    unapproved.title = "Release notes".into();
    assert!(host.mobile_invoke(unapproved).is_err());
    host.remove("example.mobile").unwrap();
    assert!(host.mobile_invoke(selected.clone()).is_err());
    host.install(install()).unwrap();
    assert!(host.mobile_invoke(selected).is_err());
    let fresh = host.mobile_catalog().unwrap().items.remove(0);
    assert!(!reply.matches(&fresh));
    assert_eq!(host.mobile_invoke(fresh).unwrap().text, reply.text);
}

#[test]
fn audit_requires_reserved_ids_settings_and_individual_grants() {
    let audit = |id: &str| json!({"id":id,"operation":"audit","slot":"mobile.settings.sections","title":"Check"});
    let status = audit("audit.status");
    for (field, value) in [
        ("id", "jobs.cancel"),
        ("slot", "mobile.workspace.cards"),
        ("text", "run"),
    ] {
        let mut invalid = status.clone();
        invalid[field] = json!(value);
        assert!(package("demo", vec![invalid]).is_err());
    }
    let bundle = package(
        "demo",
        vec![status, audit("audit.start"), audit("audit.cancel")],
    )
    .unwrap();
    let root = tempfile::tempdir().unwrap();
    let host = Host::open(root.path().into()).unwrap();
    host.install(request(bundle, &["audit.status"])).unwrap();
    let catalog = host.mobile_catalog().unwrap();
    assert!(catalog.valid());
    assert_eq!(catalog.items.len(), 1);
    let mut item = catalog.items[0].clone();
    assert_eq!(item.operation, "audit");
    assert!(host
        .mobile_invoke(item.clone())
        .unwrap()
        .text
        .contains(&item.generation));
    item.project_v1();
    assert_eq!(item.operation, "show");
    assert!(host.mobile_invoke(item).is_err());
    for body in [r#"[]"#, r#"{"item":{},"taskId":"","after":0,"after":1}"#] {
        assert!(serde_json::from_str::<work_component_api::mobile::AuditRead>(body).is_err());
    }
}
