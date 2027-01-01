use super::*;
use std::{fs, path::Path};

const ID: &str = "review-workbench-panel";
const GET: &str = "desktop.data.get";
const LIST: &str = "desktop.data.list";
const WRITE: &str = "desktop.data.commit";
const CONFIG: &str = "desktop.scopedConfig.get";
const SET: &str = "desktop.scopedConfig.commit";
const EXPORT: &str = "desktop.scopedConfig.export";
const IMPORT: &str = "desktop.scopedConfig.import";
const LEGACY: &str = "desktop.storage.get";
const GRANTS: [&str; 8] = [GET, LIST, WRITE, CONFIG, SET, EXPORT, IMPORT, LEGACY];

fn archive(id: &str, version: &str, grants: &[&str]) -> Archive {
    let mut manifest: Value = serde_json::from_str(include_str!(
        "../../../../../../examples/work-plugin-rich-panel/plugin.json"
    ))
    .unwrap();
    let mut component: Value = serde_json::from_str(include_str!(
        "../../../../../../examples/work-plugin-rich-panel/panels/component.json"
    ))
    .unwrap();
    for doc in [&mut manifest, &mut component] {
        doc["id"] = json!(id);
        doc["version"] = json!(version);
    }
    manifest["configuration"] = json!({
        "mode":{"type":"choice","label":"Mode","default":"full","options":["full","compact"]},
        "visible":{"type":"toggle","label":"Visible","default":true},
        "title":{"type":"text","label":"Title","default":"Hello","maxBytes":16}
    });
    for (index, grant) in grants.iter().enumerate() {
        component["actions"][format!("action{index}")] =
            json!({"capability":grant,"localOnly":true});
    }
    let mut tar = tar::Builder::new(Vec::new());
    for (path, text) in [
        ("plugin.json", manifest.to_string()),
        ("panels/component.json", component.to_string()),
        ("panels/guide.html", "<p>Example</p>".to_owned()),
    ] {
        let mut header = tar::Header::new_ustar();
        header.set_mode(0o644);
        header.set_size(text.len() as u64);
        tar.append_data(&mut header, path, text.as_bytes()).unwrap();
    }
    Archive::parse(&tar.into_inner().unwrap(), "0.1.37").unwrap()
}

struct Device {
    root: tempfile::TempDir,
    store: Store,
}
impl Device {
    fn new() -> Self {
        let mut device = Self {
            root: tempfile::tempdir().unwrap(),
            store: Store::default(),
        };
        device.install(ID, "1.0.0", &GRANTS);
        device
    }
    fn install(&mut self, id: &str, version: &str, grants: &[&str]) {
        let old = self.store.records().iter().find(|r| r.manifest.id == id);
        self.store = Store::install_archive_at(
            self.path(),
            &archive(id, version, grants),
            None,
            old,
            grants.iter().copied().map(str::to_owned).collect(),
        )
        .unwrap()
        .commit()
        .unwrap();
    }
    fn path(&self) -> &Path {
        self.root.path()
    }
    fn admit(&self, id: &str, action: &str) -> std::result::Result<InspectorAdmission, String> {
        let record = self
            .store
            .records()
            .iter()
            .find(|r| r.manifest.id == id)
            .unwrap();
        Store::admit_inspector_call_at(self.path(), self.store.revision, id, &record.sha256, action)
    }
    fn call(&self, action: &str, args: Value) -> std::result::Result<Value, String> {
        self.admit(ID, action)?.scoped_data(project(), args)
    }
}
fn project() -> DataScope {
    DataScope::Project("project".into())
}
fn batch(version: u64, changes: Value) -> Value {
    let mut body = json!({"expectedVersion":version});
    body["changes"] = changes;
    body
}

#[test]
fn versions_paginate_and_delete_without_crossing_scopes() {
    let mut device = Device::new();
    let key = json!({"key":"a"});
    let empty = json!({"version":0,"found":false,"value":null});
    assert_eq!(device.call(GET, key.clone()).unwrap(), empty);
    let args = batch(
        0,
        json!([{"key":"b","value":null},{"key":"a","value":[1,true]}]),
    );
    assert_eq!(
        device.call(WRITE, args.clone()).unwrap(),
        json!({"version":1})
    );
    assert_eq!(device.call(WRITE, args).unwrap_err(), CONFLICT);
    assert_eq!(device.call(GET, json!({"key":"b"})).unwrap()["found"], true);
    assert_eq!(
        device.call(LIST, json!({"limit":1})).unwrap(),
        json!({"version":1,"keys":["a"],"next":"a"})
    );
    assert_eq!(
        device.call(LIST, json!({"after":"a"})).unwrap(),
        json!({"version":1,"keys":["b"],"next":null})
    );
    let session = DataScope::Session("project".into(), "one".into());
    device
        .admit(ID, WRITE)
        .unwrap()
        .scoped_data(
            session.clone(),
            batch(0, json!([{"key":"a","value":"session"}])),
        )
        .unwrap();
    for scope in [
        DataScope::Project("other".into()),
        DataScope::Session("other".into(), "one".into()),
        DataScope::Session("project".into(), "two".into()),
    ] {
        assert_eq!(
            device
                .admit(ID, GET)
                .unwrap()
                .scoped_data(scope, key.clone())
                .unwrap(),
            empty
        );
    }
    assert_eq!(
        device
            .admit(ID, GET)
            .unwrap()
            .scoped_data(session, key.clone())
            .unwrap()["value"],
        "session"
    );
    device.install("second-panel", "1.0.0", &[GET]);
    assert_eq!(
        device
            .admit("second-panel", GET)
            .unwrap()
            .scoped_data(project(), key.clone())
            .unwrap(),
        empty
    );
    assert!(device.admit("second-panel", WRITE).is_err());
    assert_eq!(
        device.call(GET, key.clone()).unwrap()["value"],
        json!([1, true])
    );
    device
        .call(WRITE, batch(1, json!([{"key":"a","delete":true}])))
        .unwrap();
    assert_eq!(
        device.call(GET, key).unwrap(),
        json!({"version":2,"found":false,"value":null})
    );
}

#[test]
fn selection_restores_only_valid_manifest_choices_and_never_grants() {
    let device = Device::new();
    let mode = json!({"key":"mode"});
    assert_eq!(
        device.call(CONFIG, mode.clone()).unwrap(),
        json!({"version":0,"found":false,"value":"full"})
    );
    let backup = device
        .call(EXPORT, json!({"keys":["visible","mode"]}))
        .unwrap()["backup"]
        .clone();
    assert_eq!(
        backup["values"],
        json!([{"key":"visible","value":true},{"key":"mode","value":"full"}])
    );
    let change = batch(
        0,
        json!([{"key":"visible","value":false},{"key":"mode","value":"compact"}]),
    );
    device.call(SET, change).unwrap();
    assert_eq!(device.call(GET, mode.clone()).unwrap()["version"], 0);
    let request = json!({"keys":["mode"],"expectedVersion":1,"backup":backup});
    for bad in [
        json!({"keys":[]}),
        json!({"keys":["title"]}),
        json!({"keys":["visible","visible"]}),
    ] {
        assert!(device.call(EXPORT, bad).is_err());
    }
    for field in ["grants", "inspectorGrants", "permissions", "scope"] {
        let mut injected = request.clone();
        injected["backup"][field] = json!([WRITE]);
        assert!(device.call(IMPORT, injected).is_err());
    }
    let mut bad = request.clone();
    bad["backup"]["values"][0]["value"] = json!(1);
    assert!(device.call(IMPORT, bad).is_err());
    assert!(
        device
            .admit(ID, IMPORT)
            .unwrap()
            .scoped_data(
                DataScope::Session("project".into(), "one".into()),
                request.clone()
            )
            .is_err()
    );
    let other = Device::new();
    let mut copied = request.clone();
    copied["expectedVersion"] = json!(0);
    assert_eq!(other.call(IMPORT, copied).unwrap_err(), INVALID);
    assert_eq!(
        device.call(CONFIG, mode.clone()).unwrap()["value"],
        "compact"
    );
    assert_eq!(
        device.call(IMPORT, request.clone()).unwrap(),
        json!({"version":2})
    );
    assert_eq!(device.call(IMPORT, request).unwrap_err(), CONFLICT);
    assert_eq!(device.call(CONFIG, mode.clone()).unwrap()["value"], "full");
    assert_eq!(
        device.call(CONFIG, json!({"key":"visible"})).unwrap()["value"],
        false
    );
    device
        .call(SET, batch(2, json!([{"key":"mode","delete":true}])))
        .unwrap();
    assert_eq!(
        device.call(CONFIG, mode).unwrap(),
        json!({"version":3,"found":false,"value":"full"})
    );
    assert_eq!(
        Store::load_at(device.path()).unwrap().revision,
        device.store.revision
    );
}

#[test]
fn stale_admissions_fail_after_revocation_reinstall_or_update() {
    let mut device = Device::new();
    let key = json!({"key":"mode"});
    let held = device.admit(ID, WRITE).unwrap();
    assert!(Store::change_at(device.path(), ID, Some(false), "0.1.37").is_err());
    held.scoped_data(project(), batch(0, json!([{"key":"mode","value":true}])))
        .unwrap();
    let old = device.store.revision;
    let digest = device.store.records()[0].sha256.clone();
    let delayed = |path: &Path| Store::admit_inspector_call_at(path, old, ID, &digest, WRITE);
    device.store = Store::edit_record_at(
        device.path(),
        &device.store.records()[0],
        |records, index| records[index].inspector_grants.clear(),
    )
    .unwrap();
    assert!(delayed(device.path()).is_err());
    assert!(device.admit(ID, GET).is_err());
    device.store = Store::change_at(device.path(), ID, None, "0.1.37").unwrap();
    device.install(ID, "1.0.0", &GRANTS);
    assert!(delayed(device.path()).is_err());
    assert_eq!(device.call(GET, key.clone()).unwrap()["value"], true);
    assert!(device.call(LEGACY, key.clone()).is_err());
    assert_eq!(
        device
            .admit(ID, LEGACY)
            .unwrap()
            .storage(key.clone())
            .unwrap()["found"],
        false
    );
    device.install(ID, "1.1.0", &GRANTS);
    assert!(delayed(device.path()).is_err());
    assert_eq!(device.call(GET, key).unwrap()["found"], false);
}

#[test]
fn invalid_requests_fail_closed_without_partial_commits() {
    let device = Device::new();
    for entry in [
        json!({"key":"x","value":true,"delete":true}),
        json!({"key":"x","delete":false}),
        json!({"key":"x","value":1,"path":"example"}),
        json!({"key":"token","value":true}),
        json!({"key":"sk-example","value":true}),
        json!({"key":"x","value":{"api_key":"sample"}}),
        json!({"key":"x","value":"Bearer example"}),
        json!({"key":"x","value":"x".repeat(MAX_VALUE)}),
        json!({"key":"valid","value":1}),
    ] {
        assert!(
            device
                .call(WRITE, batch(0, json!([{"key":"valid","value":1},entry])))
                .is_err()
        );
    }
    for entry in [
        json!({"key":"visible","value":1}),
        json!({"key":"title","value":"ok"}),
        json!({"key":"mode","value":"unknown"}),
        json!({"key":"unknown","delete":true}),
    ] {
        assert!(device.call(SET, batch(0, json!([entry]))).is_err());
    }
    for args in [
        json!({"limit":0}),
        json!({"limit":65}),
        json!({"after":null}),
        json!({"scope":"project"}),
        json!({"sql":"SELECT 1"}),
        json!({"pluginId":"another"}),
    ] {
        assert!(device.call(LIST, args).is_err());
    }
    assert!(
        device
            .admit(ID, LIST)
            .unwrap()
            .scoped_data(DataScope::Project(String::new()), json!({}))
            .is_err()
    );
    assert_eq!(
        device.call(LIST, json!({})).unwrap(),
        json!({"version":0,"keys":[],"next":null})
    );
}

#[cfg(unix)]
#[test]
fn links_and_untrusted_schema_are_rejected() {
    use std::os::unix::fs::symlink;
    let device = Device::new();
    let directory = device.path().join("plugin-data-v1");
    let outside = tempfile::tempdir().unwrap();
    symlink(outside.path(), &directory).unwrap();
    let write = || device.call(WRITE, batch(0, json!([{"key":"a","value":true}])));
    assert_eq!(write().unwrap_err(), UNAVAILABLE);
    assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
    fs::remove_file(&directory).unwrap();
    write().unwrap();
    let name = format!("{}.sqlite", Archive::digest(ID.as_bytes()));
    let path = directory.join(&name);
    for suffix in ["-journal", "-wal", "-shm"] {
        let link = directory.join(format!("{name}{suffix}"));
        symlink(outside.path().join("other"), &link).unwrap();
        assert_eq!(device.call(LIST, json!({})).unwrap_err(), UNAVAILABLE);
        fs::remove_file(link).unwrap();
    }
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute_batch("CREATE TRIGGER t AFTER INSERT ON records BEGIN DELETE FROM records; END")
        .unwrap();
    drop(db);
    assert_eq!(device.call(LIST, json!({})).unwrap_err(), UNAVAILABLE);
    fs::remove_file(&path).unwrap();
    symlink(outside.path().join("other"), &path).unwrap();
    assert_eq!(write().unwrap_err(), UNAVAILABLE);
}

#[test]
fn replacing_the_database_invalidates_previously_exported_values() {
    let device = Device::new();
    let backup = device.call(EXPORT, json!({"keys":["visible"]})).unwrap()["backup"].clone();
    let path = device
        .path()
        .join("plugin-data-v1")
        .join(format!("{}.sqlite", Archive::digest(ID.as_bytes())));
    fs::remove_file(path).unwrap();
    assert_eq!(
        device
            .call(
                IMPORT,
                json!({"backup":backup,"keys":["visible"],"expectedVersion":0})
            )
            .unwrap_err(),
        INVALID
    );
}

#[test]
fn simultaneous_commits_use_the_version_inside_the_transaction() {
    let device = Device::new();
    device
        .call(WRITE, batch(0, json!([{"key":"a","value":1}])))
        .unwrap();
    let attempt = || device.call(WRITE, batch(1, json!([{"key":"a","value":2}])));
    std::thread::scope(|s| {
        let first = s.spawn(attempt);
        let second = attempt();
        let results = [first.join().unwrap(), second];
        assert!(results.contains(&Ok(json!({"version":2}))));
        assert!(results.contains(&Err(CONFLICT.to_owned())));
    });
}

#[test]
fn simultaneous_first_writes_create_one_database_and_report_conflicts() {
    const WRITERS: usize = 8;
    let device = Device::new();
    let barrier = std::sync::Barrier::new(WRITERS);
    std::thread::scope(|scope| {
        let attempts: Vec<_> = (0..WRITERS)
            .map(|_| {
                scope.spawn(|| {
                    let admission = device.admit(ID, WRITE);
                    barrier.wait();
                    let admission = admission.unwrap();
                    admission.scoped_data(project(), batch(0, json!([{"key":"item","value":true}])))
                })
            })
            .collect();
        let results: Vec<_> = attempts
            .into_iter()
            .map(|task| task.join().unwrap())
            .collect();
        assert_eq!(
            results.iter().filter(|r| r.is_ok()).count(),
            1,
            "{results:?}"
        );
        assert!(results.contains(&Ok(json!({"version":1}))));
        assert_eq!(
            results
                .iter()
                .filter(|r| r.as_ref().is_err_and(|e| e == CONFLICT))
                .count(),
            WRITERS - 1,
            "{results:?}"
        );
    });
    assert_eq!(
        device.call(GET, json!({"key":"item"})).unwrap(),
        json!({"version":1,"found":true,"value":true})
    );
}

// This adapter observes storage calls only. Native AES and keyring tests live in
// the desktop crate. No system credential store is accessed by these fixtures.
#[derive(Default)]
struct FixtureVault(std::cell::RefCell<std::collections::BTreeMap<(String, String, u64), Value>>);
impl VaultCipher for FixtureVault {
    fn seal(
        &self,
        account: &str,
        binding: &str,
        version: u64,
        value: &Value,
        _create: bool,
    ) -> Option<String> {
        self.0
            .borrow_mut()
            .insert((account.into(), binding.into(), version), value.clone());
        Some(format!("fixture-{version}"))
    }
    fn open(&self, account: &str, binding: &str, version: u64, ciphertext: &str) -> Option<Value> {
        if ciphertext != format!("fixture-{version}") {
            return None;
        }
        self.0
            .borrow()
            .get(&(account.into(), binding.into(), version))
            .cloned()
    }
}

#[test]
fn vault_rejects_plain_grants_and_preserves_data_on_stale_writes() {
    let read = "desktop.vault.get";
    let write = "desktop.vault.set";
    let clear = "desktop.vault.clear";
    let mut d = Device::new();
    assert!(d.admit(ID, read).is_err());
    let fixture = FixtureVault::default();
    assert!(
        d.admit(ID, GET)
            .unwrap()
            .vault_data(project(), json!({}), &fixture)
            .is_err()
    );
    d.install("secure-panel", "1.0.0", &[GET, LIST, read, write, clear]);
    let admit = |op| d.admit("secure-panel", op).unwrap();
    let call = |op, body| admit(op).vault_data(project(), body, &fixture);
    let payload = json!({"memo":"fictional display fixture"});
    let save = json!({"expectedVersion":0,"value":payload});
    let empty = json!({"version":0,"found":false,"value":null});
    assert_eq!(call(read, json!({})).unwrap(), empty);
    assert!(admit(read).scoped_data(project(), json!({})).is_err());
    assert_eq!(call(write, save.clone()).unwrap(), json!({"version":1}));
    assert_eq!(call(write, save).unwrap_err(), CONFLICT);
    assert_eq!(
        call(clear, json!({"expectedVersion":0})).unwrap_err(),
        CONFLICT
    );
    assert_eq!(
        admit(read)
            .vault_data(
                DataScope::Session("project".into(), "one".into()),
                json!({}),
                &fixture
            )
            .unwrap(),
        empty
    );
    assert_eq!(
        admit(LIST).scoped_data(project(), json!({})).unwrap()["keys"],
        json!([])
    );
    assert_eq!(
        admit(GET)
            .scoped_data(project(), json!({"key":"sealed"}))
            .unwrap(),
        empty
    );
    let db = d
        .path()
        .join("plugin-data-v1")
        .join(format!("{}.sqlite", Archive::digest(b"secure-panel")));
    let bytes = fs::read(&db).unwrap();
    assert!(!String::from_utf8_lossy(&bytes).contains("fictional display fixture"));
    assert_eq!(
        admit(read)
            .vault_data(project(), json!({}), &FixtureVault::default())
            .unwrap_err(),
        UNAVAILABLE
    );
    assert_eq!(
        admit(write)
            .vault_data(
                project(),
                json!({"expectedVersion":1,"value":{}}),
                &FixtureVault::default()
            )
            .unwrap_err(),
        UNAVAILABLE
    );
    for bad in [
        json!({"expectedVersion":1,"value":[]}),
        json!({"expectedVersion":1,"value":{"token":true}}),
        json!({"expectedVersion":1,"value":{},"project":"other"}),
    ] {
        assert_eq!(call(write, bad).unwrap_err(), INVALID);
    }
    assert_eq!(call(read, json!({})).unwrap()["value"], payload);
    assert_eq!(
        call(clear, json!({"expectedVersion":1})).unwrap(),
        json!({"version":2})
    );
    assert_eq!(
        call(read, json!({})).unwrap(),
        json!({"version":2,"found":false,"value":null})
    );
}
