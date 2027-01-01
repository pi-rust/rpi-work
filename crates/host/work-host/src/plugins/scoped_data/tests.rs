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
    panel_archive(id, version, grants, false)
}

fn panel_archive(id: &str, version: &str, grants: &[&str], session: bool) -> Archive {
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
    if session || grants.contains(&work_plugin_api::WORKSPACE_RECOVERY) {
        manifest["contributions"] = json!([{
            "type":"ui", "id":"review-guide", "slot":"inspector.tabs", "title":"Review guide", "scope":"session"
        }]);
    }
    if grants.contains(&work_plugin_api::WORKSPACE_RECOVERY) {
        manifest["contributions"][0]["scope"] = json!("project");
        component["actions"] = json!({});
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

#[tokio::test]
async fn workflow_reopens_on_its_node_and_rechecks_the_admission() {
    use work_client::WorkspaceClient;
    use work_component_api::workflow as wf;
    let mut device = Device::new();
    assert!(device.admit(ID, wf::LIST).is_err());
    device.install(ID, "1.1.0", wf::OPERATIONS);
    let data = tempfile::tempdir().unwrap();
    let project = tempfile::tempdir().unwrap();
    let open = || {
        WorkspaceClient::local_rpc(data.path().join("not-executed"), data.path().join("node"))
            .unwrap()
    };
    let client = open();
    let id = client
        .create_project("numbers", project.path().to_str(), false)
        .await
        .unwrap()
        .id;
    let plan = json!({"run":"f".repeat(32),"version":1,"steps":[{"op":"value","value":5},{"op":"review","source":0}]});
    let create = wf::Request::parse(wf::CREATE, plan).unwrap();
    let admit = |action| device.admit(ID, action).unwrap();
    assert!(admit(wf::LIST).workflow(&client, &id, &create).is_err());
    assert!(
        admit(wf::CREATE)
            .workflow(&client, "wrong", &create)
            .is_err()
    );
    let remote = WorkspaceClient::new("http://127.0.0.1:1").unwrap();
    assert_eq!(
        admit(wf::LIST)
            .workflow(&remote, &id, &wf::Request::List)
            .unwrap_err(),
        "workflow_unsupported"
    );
    let started = admit(wf::CREATE).workflow(&client, &id, &create).unwrap();
    let mut step = json!({"run":started["plan"]["run"],"revision":1,"instance":started["instance"],"single":true});
    let advance = wf::Request::parse(wf::ADVANCE, step.clone()).unwrap();
    let pending = admit(wf::ADVANCE).workflow(&client, &id, &advance).unwrap();
    assert_eq!(pending["status"], "review");
    drop(client);
    let reopened = open();
    assert_eq!(
        admit(wf::LIST)
            .workflow(&reopened, &id, &wf::Request::List)
            .unwrap()["runs"][0],
        pending
    );
    assert!(
        admit(wf::ADVANCE)
            .workflow(&reopened, &id, &advance)
            .is_err()
    );
    step.as_object_mut().unwrap().remove("single");
    step["revision"] = json!(2);
    let decision = wf::Request::parse(wf::CONFIRM, json!({"expected":step,"value":5})).unwrap();
    assert_eq!(
        admit(wf::CONFIRM)
            .workflow(&reopened, &id, &decision)
            .unwrap()["status"],
        "completed"
    );
    let old = device.store.revision;
    let digest = device.store.records()[0].sha256.clone();
    device.install(ID, "1.2.0", &[wf::LIST]);
    assert!(Store::admit_inspector_call_at(device.path(), old, ID, &digest, wf::CONFIRM).is_err());
    assert!(device.admit(ID, wf::CONFIRM).is_err());
    assert_eq!(
        device
            .admit(ID, wf::LIST)
            .unwrap()
            .workflow(&reopened, &id, &wf::Request::List)
            .unwrap(),
        json!({"runs":[]})
    );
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

#[test]
fn cleanup_commits_one_partition_and_rejects_delayed_writes() {
    let mut d = Device::new();
    let other = "second-review-panel";
    d.install(other, "1.0.0", &GRANTS);
    let session = DataScope::Session("project".into(), "one".into());
    let another = DataScope::Project("another".into());
    let batch = batch(
        0,
        json!([{"key":"mode","value":"compact"},{"key":"visible","value":false}]),
    );
    for (id, scope) in [
        (ID, project()),
        (other, project()),
        (ID, session.clone()),
        (ID, another.clone()),
    ] {
        d.admit(id, WRITE)
            .unwrap()
            .scoped_data(scope, batch.clone())
            .unwrap();
    }
    d.call(SET, batch.clone()).unwrap();
    let preview = |cap| {
        Store::preview_cleanup_at(
            d.path(),
            &d.store.records()[0],
            d.store.revision,
            project(),
            cap,
        )
        .unwrap()
    };
    let change = preview(WRITE);
    assert_eq!((change.count(), change.version()), (2, 1));
    let late = d.admit(ID, WRITE).unwrap();
    change.prepare().unwrap().commit().unwrap();
    assert_eq!(
        d.call(LIST, json!({})).unwrap(),
        json!({"version":2,"keys":[],"next":null})
    );
    assert!(preview(WRITE).prepare().is_err());
    for expected in [0, 1] {
        let mut stale = batch.clone();
        stale["expectedVersion"] = json!(expected);
        assert_eq!(d.call(WRITE, stale).unwrap_err(), CONFLICT);
    }
    assert_eq!(late.scoped_data(project(), batch).unwrap_err(), CONFLICT);
    for (id, scope) in [(other, project()), (ID, session), (ID, another)] {
        assert_eq!(
            d.admit(id, LIST)
                .unwrap()
                .scoped_data(scope, json!({}))
                .unwrap(),
            json!({"version":1,"keys":["mode","visible"],"next":null})
        );
    }
    let key = json!({"key":"mode"});
    assert_eq!(d.call(CONFIG, key.clone()).unwrap()["value"], "compact");
    preview(SET).prepare().unwrap().commit().unwrap();
    assert_eq!(
        d.call(CONFIG, key).unwrap(),
        json!({"version":2,"found":false,"value":"full"})
    );
}

#[test]
fn cleanup_cancellation_rolls_back_and_modified_preview_cannot_commit() {
    let d = Device::new();
    let preview = || {
        Store::preview_cleanup_at(
            d.path(),
            &d.store.records()[0],
            d.store.revision,
            project(),
            WRITE,
        )
        .unwrap()
    };
    assert_eq!(preview().count(), 0);
    assert!(!d.path().join("plugin-data-v1").exists());
    let set = |version, value| {
        d.call(WRITE, batch(version, json!([{"key":"item","value":value}])))
            .unwrap()
    };
    set(0, true);
    let pending = preview().prepare().unwrap();
    assert!(Store::change_at(d.path(), ID, Some(false), "0.1.37").is_err());
    drop(pending);
    let read = || d.call(GET, json!({"key":"item"})).unwrap();
    assert_eq!(read(), json!({"version":1,"found":true,"value":true}));
    let old = preview();
    set(1, false);
    assert!(old.prepare().is_err());
    let file = d
        .path()
        .join("plugin-data-v1")
        .join(format!("{}.sqlite", Archive::digest(ID.as_bytes())));
    let db = rusqlite::Connection::open(file).unwrap();
    let old = preview();
    db.execute("UPDATE records SET value='true'", []).unwrap();
    assert!(old.prepare().is_err());
    let old = preview();
    db.execute("UPDATE identity SET nonce=lower(hex(randomblob(32)))", [])
        .unwrap();
    assert!(old.prepare().is_err());
    let old = preview();
    db.execute_batch(
        "CREATE TRIGGER redirect AFTER DELETE ON records BEGIN DELETE FROM revisions; END;",
    )
    .unwrap();
    assert!(old.prepare().is_err());
    db.execute_batch("DROP TRIGGER redirect").unwrap();
    assert_eq!(read(), json!({"version":2,"found":true,"value":true}));
    db.execute("UPDATE revisions SET version=?1", [MAX_VERSION])
        .unwrap();
    assert!(preview().prepare().is_err());
    assert_eq!(read()["value"], true);
}

#[test]
fn cleanup_requires_live_matching_registration_and_mutation_grant() {
    let mut d = Device::new();
    d.call(WRITE, batch(0, json!([{"key":"item","value":true}])))
        .unwrap();
    let current = &d.store.records()[0];
    let preview = |record, scope, cap| {
        Store::preview_cleanup_at(d.path(), record, d.store.revision, scope, cap)
    };
    let mut spoof = current.clone();
    spoof.sha256 = "b".repeat(64);
    assert!(preview(&spoof, project(), WRITE).is_err());
    for cap in [
        GET,
        LIST,
        CONFIG,
        LEGACY,
        IMPORT,
        "desktop.vault.clear",
        "desktop.data.cleanup",
    ] {
        assert!(preview(current, project(), cap).is_err());
    }
    assert!(
        preview(
            current,
            DataScope::Session("project".into(), "other".into()),
            WRITE
        )
        .is_err()
    );
    assert!(d.call("desktop.data.cleanup", json!({})).is_err());
    let revoke = preview(current, project(), WRITE).unwrap();
    let reinstall = preview(current, project(), WRITE).unwrap();
    Store::edit_record_at(d.path(), current, |records, index| {
        records[index].inspector_grants.clear();
    })
    .unwrap();
    assert!(revoke.prepare().is_err());
    assert!(preview(current, project(), WRITE).is_err());
    d.store = Store::change_at(d.path(), ID, None, "0.1.37").unwrap();
    d.install(ID, "1.0.0", &GRANTS);
    assert!(reinstall.prepare().is_err());
    assert_eq!(d.call(GET, json!({"key":"item"})).unwrap()["value"], true);
}

#[test]
fn cleanup_removes_only_the_sealed_document_without_a_cipher() {
    let mut d = Device::new();
    let id = "secure-panel";
    let (read, write, clear) = (
        "desktop.vault.get",
        "desktop.vault.set",
        "desktop.vault.clear",
    );
    d.install(id, "1.0.0", &[read, write, clear, WRITE, GET]);
    let record = d
        .store
        .records()
        .iter()
        .find(|record| record.manifest.id == id)
        .unwrap();
    let call = |action, args| {
        d.admit(id, action)
            .unwrap()
            .vault_data(project(), args, &FixtureVault::default())
    };
    call(write, json!({"expectedVersion":0,"value":{"sample":true}})).unwrap();
    d.admit(id, WRITE)
        .unwrap()
        .scoped_data(project(), batch(0, json!([{"key":"sealed","value":true}])))
        .unwrap();
    let preview =
        Store::preview_cleanup_at(d.path(), record, d.store.revision, project(), clear).unwrap();
    assert_eq!(preview.count(), 1);
    preview.prepare().unwrap().commit().unwrap();
    assert_eq!(
        call(read, json!({})).unwrap(),
        json!({"version":2,"found":false,"value":null})
    );
    assert_eq!(
        call(write, json!({"expectedVersion":1,"value":{}})).unwrap_err(),
        CONFLICT
    );
    assert_eq!(
        d.admit(id, GET)
            .unwrap()
            .scoped_data(project(), json!({"key":"sealed"}))
            .unwrap()["value"],
        true
    );
}

#[test]
fn cleanup_rechecks_safe_mode_epoch_and_verified_panel_digest() {
    use crate::plugins::{MarketChange, Preferences, store::inspector_path};
    let d = Device::new();
    d.call(WRITE, batch(0, json!([{"key":"item","value":true}])))
        .unwrap();
    let record = &d.store.records()[0];
    let preview =
        || Store::preview_cleanup_at(d.path(), record, d.store.revision, project(), WRITE);
    let before = preview().unwrap();
    let paused = Preferences::set_market_at(d.path(), 0, MarketChange::SafeMode(true))
        .unwrap()
        .unwrap();
    assert!(preview().is_err());
    Preferences::set_market_at(d.path(), paused.revision(), MarketChange::SafeMode(false))
        .unwrap()
        .unwrap();
    assert!(before.prepare().is_err());
    let before = preview().unwrap();
    let path = inspector_path(d.path(), &record.sha256).unwrap();
    let bytes = fs::read(&path).unwrap();
    fs::write(&path, b"{}").unwrap();
    assert!(before.prepare().is_err());
    assert!(preview().is_err());
    fs::write(path, bytes).unwrap();
    assert_eq!(preview().unwrap().count(), 1);
}

#[test]
fn cleanup_session_does_not_touch_siblings_or_the_same_id_in_another_project() {
    let root = tempfile::tempdir().unwrap();
    let store = Store::install_archive_at(
        root.path(),
        &panel_archive(ID, "1.0.0", &[WRITE, LIST], true),
        None,
        None,
        BTreeSet::from([WRITE.to_string(), LIST.to_string()]),
    )
    .unwrap()
    .commit()
    .unwrap();
    let d = Device { root, store };
    let selected = DataScope::Session("project".into(), "one".into());
    let sibling = DataScope::Session("project".into(), "two".into());
    let other = DataScope::Session("another".into(), "one".into());
    for scope in [&selected, &sibling, &other] {
        d.admit(ID, WRITE)
            .unwrap()
            .scoped_data(
                scope.clone(),
                batch(0, json!([{"key":"item","value":true}])),
            )
            .unwrap();
    }
    let preview = |scope| {
        Store::preview_cleanup_at(
            d.path(),
            &d.store.records()[0],
            d.store.revision,
            scope,
            WRITE,
        )
    };
    assert!(preview(project()).is_err());
    preview(selected.clone())
        .unwrap()
        .prepare()
        .unwrap()
        .commit()
        .unwrap();
    let list = |scope| {
        d.admit(ID, LIST)
            .unwrap()
            .scoped_data(scope, json!({}))
            .unwrap()
    };
    assert_eq!(list(selected), json!({"version":2,"keys":[],"next":null}));
    for scope in [sibling, other] {
        assert_eq!(
            list(scope),
            json!({"version":1,"keys":["item"],"next":null})
        );
    }
}

#[test]
fn workspace_recovery_uses_its_own_lease_and_rejects_stale_changes() {
    use work_plugin_api::{LAUNCH_WORKSPACE, WORKSPACE_RECOVERY};
    let mut d = Device::new();
    let cipher = FixtureVault::default();
    let a = Archive::digest(b"project-one");
    let b = Archive::digest(b"project-two");
    assert!(
        d.admit(ID, GET)
            .unwrap()
            .workspace_recovery(&a, None, None, &cipher)
            .is_err()
    );
    d.install(
        "workspace",
        "1.0.0",
        &[LAUNCH_WORKSPACE, WORKSPACE_RECOVERY],
    );
    let grant = d.admit("workspace", WORKSPACE_RECOVERY).unwrap();
    let data = json!({"path":"demo.txt","text":"unsaved"});
    assert!(
        grant
            .workspace_recovery("invalid", None, None, &cipher)
            .is_err()
    );
    assert!(
        grant
            .workspace_recovery(&a, None, Some(data.clone()), &cipher)
            .is_err()
    );
    assert!(
        grant
            .workspace_recovery(
                &a,
                Some(0),
                Some(json!({"text":"a".repeat(MAX_ARGS)})),
                &cipher
            )
            .is_err()
    );
    assert_eq!(
        grant
            .workspace_recovery(&a, Some(0), Some(data.clone()), &cipher)
            .unwrap()["version"],
        1
    );
    assert_eq!(
        grant
            .workspace_recovery(&a, Some(0), None, &cipher)
            .unwrap_err(),
        CONFLICT
    );
    assert_eq!(
        grant
            .workspace_recovery(&a, Some(0), Some(json!({})), &cipher)
            .unwrap_err(),
        CONFLICT
    );
    assert_eq!(
        grant.workspace_recovery(&a, None, None, &cipher).unwrap()["value"],
        data
    );
    assert_eq!(
        grant.workspace_recovery(&b, None, None, &cipher).unwrap()["found"],
        false
    );
    assert!(
        grant
            .workspace_recovery(&a, None, None, &FixtureVault::default())
            .is_err()
    );
    assert_eq!(
        grant
            .workspace_recovery(&a, Some(1), None, &cipher)
            .unwrap()["version"],
        2
    );
    assert_eq!(
        grant.workspace_recovery(&a, None, None, &cipher).unwrap()["found"],
        false
    );
}
