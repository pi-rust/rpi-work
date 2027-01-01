use std::fs;

use serde_json::{Value, json};
use work_plugin_api::Archive;

use super::{DENIED, EXPIRED, FILE, INVALID, MAX_BYTES, Record, SIGNATURE, SOURCE, VERSION, check};

const INDEX: &str = "https://catalog.example.invalid/private/plugin-index.json";

// Deterministic POSIX ustar fixture signed once by scripts/ci/plugin-sign.mjs.
// Only the public verification material survives that invocation.
fn record() -> Record {
    let manifest = br#"{"schemaVersion":2,"id":"example.plugin","version":"1.0.0","name":"Example","engines":{"work":"*"},"contributions":[{"type":"ui","id":"card","slot":"home.cards","title":"Card"}]}"#;
    let mut bytes = vec![0; 2048];
    bytes[..11].copy_from_slice(b"plugin.json");
    bytes[100..157].copy_from_slice(
        b"0000644\x000000000\x000000000\x0000000000262\x0000000000000\x00010136\x00 0",
    );
    bytes[257..265].copy_from_slice(b"ustar\x0000");
    bytes[512..512 + manifest.len()].copy_from_slice(manifest);
    let archive = Archive::parse(&bytes, "0.2.0").unwrap();
    serde_json::from_value(json!({
        "manifest": archive.manifest(), "source": INDEX,
        "sha256": archive.sha256(), "enabled": true
    }))
    .unwrap()
}

fn policy() -> Value {
    json!({
        "schemaVersion":1, "expiresAt":4_102_444_800_u64, "deny":[],
        "allow":[{
            "id":"example.plugin", "version":"1.0.0", "versions":">=1.0.0, <2.0.0", "source":INDEX,
            "sha256":"b9e78b0f3e68baa48911c7bfd63f508eb81f704a1c3194826033aef4a54b26cc",
            "publicKey":"TPGDACICG2yDtOAti+ZwsXWT4P/nBZ0f7f4iwdC2Sxs=",
            "signature":"g65mrw3Ckmr6HHy0Ctwv27KKGJwX8v5ZHRWH75TS+VWwY9Wx13ZCFbfvlhoF7VL68c4YqrehhD8HmOtrhCSSBA=="
        }]
    })
}

#[test]
fn absence_preserves_legacy_behavior_and_policy_changes_apply_immediately() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(FILE);
    let mut plugin = record();
    let check_now = |plugin: &Record| check(dir.path(), plugin);
    assert_eq!(check_now(&plugin), Ok(()));
    let mut value = policy();
    fs::write(&path, value.to_string()).unwrap();
    assert_eq!(check_now(&plugin), Ok(()));
    plugin.development = true;
    assert_eq!(check_now(&plugin), Err(DENIED.into()));
    plugin.development = false;
    plugin.source = None;
    assert_eq!(check_now(&plugin), Err(SOURCE.into()));
    plugin.source = Some(format!("{INDEX}/other"));
    assert_eq!(check_now(&plugin), Err(SOURCE.into()));
    plugin = record();
    plugin.manifest.version.push_str("+build");
    assert_eq!(check_now(&plugin), Err(VERSION.into()));
    plugin = record();
    plugin.sha256 = "a".repeat(64);
    assert_eq!(check_now(&plugin), Err(SIGNATURE.into()));
    plugin = record();
    plugin.manifest.id = "other.plugin".into();
    assert_eq!(check_now(&plugin), Err(DENIED.into()));
    plugin = record();
    value["deny"] = json!(["example.plugin"]);
    fs::write(&path, value.to_string()).unwrap();
    assert_eq!(check_now(&plugin), Err(DENIED.into()));
    value["deny"] = json!([]);
    value["allow"] = json!([]);
    fs::write(&path, value.to_string()).unwrap();
    assert_eq!(check_now(&plugin), Err(DENIED.into()));
    value = policy();
    value["expiresAt"] = json!(0);
    fs::write(&path, value.to_string()).unwrap();
    assert_eq!(check_now(&plugin), Err(EXPIRED.into()));
    fs::write(&path, policy().to_string()).unwrap();
    assert_eq!(check_now(&plugin), Ok(()));
}

#[test]
fn exact_signed_fields_and_requirements_cannot_be_substituted() {
    let dir = tempfile::tempdir().unwrap();
    let plugin = record();
    for (field, replacement, error) in [
        ("version", json!("1.0.0+changed"), SIGNATURE),
        ("id", json!("other.plugin"), SIGNATURE),
        ("sha256", json!("0".repeat(64)), SIGNATURE),
        ("publicKey", json!("malformed"), SIGNATURE),
        ("signature", json!("invalid"), SIGNATURE),
        ("versions", json!(">=2"), VERSION),
        ("versions", json!("?"), INVALID),
        ("privateKey", json!("forbidden"), INVALID),
    ] {
        let mut value = policy();
        value["allow"][0][field] = replacement;
        fs::write(dir.path().join(FILE), value.to_string()).unwrap();
        assert_eq!(check(dir.path(), &plugin), Err(error.into()), "{field}");
    }
}

#[test]
fn only_explicit_source_identities_are_accepted() {
    let dir = tempfile::tempdir().unwrap();
    let mut plugin = record();
    let mut value = policy();
    for source in [
        "https://user@example.invalid/plugin-index.json",
        "https://example.invalid/plugin-index.json?token=forbidden",
        "https://example.invalid/token=forbidden/plugin-index.json",
        "https://example.invalid/a/../plugin-index.json",
        "https://example.invalid/%2e%2e/plugin-index.json",
        "https://example.invalid/plugin-index.json#fragment",
        "http://example.invalid/plugin-index.json",
        "local:../file",
        "../keys",
        "file:///archive",
    ] {
        value["allow"][0]["source"] = json!(source);
        fs::write(dir.path().join(FILE), value.to_string()).unwrap();
        assert_eq!(check(dir.path(), &plugin), Err(INVALID.into()));
    }
    for source in [None, Some(format!("local:{}", "a".repeat(64)))] {
        value["allow"][0]["source"] = json!(source.as_deref().unwrap_or("direct"));
        fs::write(dir.path().join(FILE), value.to_string()).unwrap();
        assert_eq!(check(dir.path(), &plugin), Err(SOURCE.into()));
        plugin.source = source;
        assert_eq!(check(dir.path(), &plugin), Ok(()));
    }
}

#[test]
fn malformed_policy_and_ambiguous_bindings_fail_closed() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(FILE);
    let plugin = record();
    let mut duplicate = policy();
    let release = duplicate["allow"][0].clone();
    duplicate["allow"].as_array_mut().unwrap().push(release);
    let mut aliases = policy();
    aliases["deny"] = json!(["review-workbench", "pi-rust.review-workbench"]);
    for text in [
        String::new(),
        "{}".to_owned(),
        aliases.to_string(),
        duplicate.to_string(),
        policy()
            .to_string()
            .replace("\"schemaVersion\":1", "\"schemaVersion\":2"),
        policy()
            .to_string()
            .replace("\"deny\":[]", "\"deny\":[],\"deny\":[]"),
    ] {
        fs::write(&path, text).unwrap();
        assert_eq!(check(dir.path(), &plugin), Err(INVALID.into()));
    }
    fs::File::create(&path)
        .unwrap()
        .set_len(MAX_BYTES + 1)
        .unwrap();
    assert_eq!(check(dir.path(), &plugin), Err(INVALID.into()));
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    assert_eq!(check(dir.path(), &plugin), Err(INVALID.into()));
}

#[cfg(unix)]
#[test]
fn linked_and_dangling_policy_files_are_not_absent() {
    let dir = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    let target = other.path().join(FILE);
    let path = dir.path().join(FILE);
    let plugin = record();
    std::os::unix::fs::symlink(&target, &path).unwrap();
    assert_eq!(check(dir.path(), &plugin), Err(INVALID.into()));
    fs::write(&target, policy().to_string()).unwrap();
    assert_eq!(check(dir.path(), &plugin), Err(INVALID.into()));
    fs::remove_file(&path).unwrap();
    fs::hard_link(target, path).unwrap();
    assert_eq!(check(dir.path(), &plugin), Err(INVALID.into()));
}
