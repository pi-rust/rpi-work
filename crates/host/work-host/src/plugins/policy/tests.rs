use std::fs;

use serde_json::{Value, json};
use work_plugin_api::Archive;

use super::{DENIED, EXPIRED, FILE, INVALID, MAX_BYTES, Record, SIGNATURE, SOURCE, VERSION, check};

const INDEX: &str = "https://catalog.example.invalid/private/plugin-index.json";

// Deterministic POSIX ustar fixture signed once by scripts/ci/plugin-sign.mjs.
// Only the public verification material survives that invocation.
fn archive_bytes() -> Vec<u8> {
    let manifest = br#"{"schemaVersion":2,"id":"example.plugin","version":"1.0.0","name":"Example","engines":{"work":"*"},"contributions":[{"type":"ui","id":"card","slot":"home.cards","title":"Card"}]}"#;
    let mut bytes = vec![0; 2048];
    bytes[..11].copy_from_slice(b"plugin.json");
    bytes[100..157].copy_from_slice(
        b"0000644\x000000000\x000000000\x0000000000262\x0000000000000\x00010136\x00 0",
    );
    bytes[257..265].copy_from_slice(b"ustar\x0000");
    bytes[512..512 + manifest.len()].copy_from_slice(manifest);
    bytes
}

fn record() -> Record {
    let archive = Archive::parse(&archive_bytes(), "0.2.0").unwrap();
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

// Offline public test vectors for two consecutive publisher bindings signed by
// one fixture root using plugin-sign.mjs --delegate. No signing keys are stored.
fn managed(rotated: bool) -> Value {
    let mut value = policy();
    value["schemaVersion"] = json!(2);
    value["denyVersions"] = json!([]);
    let binding = if rotated {
        value["allow"][0]["publicKey"] = json!("yAS/FHVeOC0l3Fqt+lE7AivXpp97FmJDJA6i0CWwdIU=");
        value["allow"][0]["signature"] = json!(
            "Z6v4/cklsRyxRIZLlGa+OIw6wKZ6yajn/AR+OLBepPs8HoyWI6m+/UlLL61x9uOI3vLqp5Thn7lstA2dxAqTBw=="
        );
        "qkBjRR6ipiQI5zi7t+t4VxW/RzHoU8eKhrKbn15uOzCwgQO8cvyt7oiTSMo0Q923yiZ206mSzMD6JzZHiLiuAw=="
    } else {
        "2t9sMVjyHc57/MP1tf5Cth4N6m5oX0OG5k+CCSSf5w7CqtwaCaaiziUZKXKlGCmTjGUBF+gTNgtYPaWZpGVEBA=="
    };
    value["publishers"] = json!([{
        "id":"example.plugin", "publicKey":value["allow"][0]["publicKey"],
        "rootKey":"PbBKsFH67YhauOFWTBjoQTO+H3x8FvyRHJKrqJZSdos=", "signature":binding
    }]);
    value
}

fn vulnerability() -> Value {
    json!({"id":"example.plugin", "from":"1.0.0", "until":"1.1.0"})
}

#[test]
fn rotation_requires_both_an_authenticated_binding_and_exact_release() {
    let dir = tempfile::tempdir().unwrap();
    let plugin = record();
    let evaluate = |value: &Value| {
        fs::write(dir.path().join(FILE), value.to_string()).unwrap();
        check(dir.path(), &plugin)
    };
    let old = managed(false);
    let new = managed(true);
    assert_eq!(evaluate(&old), Ok(()));
    let mut stale = new.clone();
    stale["allow"] = old["allow"].clone();
    assert_eq!(evaluate(&stale), Err(SIGNATURE.into()));
    stale["allow"][0]["publicKey"] = new["allow"][0]["publicKey"].clone();
    assert_eq!(evaluate(&stale), Err(SIGNATURE.into()));
    assert_eq!(evaluate(&new), Ok(()));
    for (pointer, replacement, error) in [
        (
            "/publishers/0/signature",
            old["publishers"][0]["signature"].clone(),
            SIGNATURE,
        ),
        (
            "/publishers/0/signature",
            new["allow"][0]["signature"].clone(),
            SIGNATURE,
        ),
        (
            "/publishers/0/rootKey",
            old["allow"][0]["publicKey"].clone(),
            SIGNATURE,
        ),
        (
            "/publishers/0/rootKey",
            new["allow"][0]["publicKey"].clone(),
            INVALID,
        ),
        ("/publishers/0/id", json!("other.plugin"), SIGNATURE),
        ("/publishers", json!([]), SIGNATURE),
        ("/expiresAt", json!(4_102_444_801_u64), SIGNATURE),
        ("/allow/0/source", json!("direct"), SOURCE),
        ("/allow/0/sha256", json!("f".repeat(64)), SIGNATURE),
        ("/deny", json!(["example.plugin"]), DENIED),
        ("/allow", json!([]), DENIED),
    ] {
        let mut value = new.clone();
        *value.pointer_mut(pointer).unwrap() = replacement;
        assert_eq!(evaluate(&value), Err(error.into()), "{pointer}");
    }
}

#[test]
fn vulnerability_ranges_cover_aliases_prereleases_and_all_builds() {
    let range: super::DeniedRange = serde_json::from_value(json!({
        "id":"pi-rust.review-workbench", "from":"1.0.0-beta.2", "until":"1.1.0"
    }))
    .unwrap();
    for (version, blocked) in [
        ("1.0.0-beta.1", false),
        ("1.0.0-beta.2", true),
        ("1.0.0+fixed", true),
        ("1.1.0-rc.1", true),
        ("1.1.0+build", false),
        ("1.2.0", false),
    ] {
        let version = semver::Version::parse(version).unwrap();
        assert_eq!(range.blocks("review-workbench", &version), blocked);
        assert!(!range.blocks("other.plugin", &version));
    }
}

#[test]
fn schema_mixing_ambiguous_rules_and_invalid_bounds_fail_closed() {
    let invalid = |value: &Value| {
        assert_eq!(
            super::Policy::parse(value.to_string().as_bytes()).err(),
            Some(INVALID)
        );
    };
    for field in ["publishers", "denyVersions"] {
        let mut legacy = policy();
        legacy[field] = json!([]);
        invalid(&legacy);
        legacy[field] = Value::Null;
        invalid(&legacy);
        let mut current = managed(false);
        current.as_object_mut().unwrap().remove(field);
        invalid(&current);
        current[field] = Value::Null;
        invalid(&current);
    }
    let mut current = managed(false);
    current["denyVersions"] = json!([vulnerability()]);
    for pointer in ["", "/publishers/0", "/allow/0", "/denyVersions/0"] {
        let mut value = current.clone();
        value.pointer_mut(pointer).unwrap()["unexpected"] = json!(false);
        invalid(&value);
    }
    for (field, limit) in [
        ("publishers", super::MAX_RELEASES),
        ("allow", super::MAX_RELEASES),
        ("denyVersions", super::MAX_DENIED_RANGES),
    ] {
        for count in [2, limit + 1] {
            let mut value = current.clone();
            value[field] = Value::Array(vec![current[field][0].clone(); count]);
            invalid(&value);
        }
    }
    for version in [
        "1",
        "*",
        "1.1.0",
        "2.0.0",
        "1.0.0+build",
        "18446744073709551616.0.0",
        &format!("1.0.0-{}", "a".repeat(super::MAX_VERSION_BYTES)),
    ] {
        current["denyVersions"][0]["from"] = json!(version);
        invalid(&current);
    }
}

#[test]
fn range_limit_is_inclusive_and_only_matching_approvals_are_blocked() {
    let mut value = managed(true);
    let mut rules: Vec<_> = (0..super::MAX_DENIED_RANGES)
        .map(|i| json!({"id":format!("other.p{i}"),"from":"1.0.0","until":"1.1.0"}))
        .collect();
    let evaluate = |rules: &[Value]| {
        let mut value = value.clone();
        value["denyVersions"] = json!(rules);
        super::Policy::parse(value.to_string().as_bytes())?.admit(&record())
    };
    assert_eq!(evaluate(&rules), Ok(()));
    rules.push(vulnerability());
    assert_eq!(evaluate(&rules), Err(INVALID));
    rules.remove(0);
    assert_eq!(evaluate(&rules), Err(VERSION));
    value["denyVersions"] = json!([vulnerability()]);
    let duplicate = value
        .to_string()
        .replace("\"from\":", "\"from\":\"0.1.0\",\"from\":");
    assert_eq!(
        super::Policy::parse(duplicate.as_bytes()).err(),
        Some(INVALID)
    );
}

#[test]
fn current_registration_pending_commit_and_development_reload_recheck_policy() {
    use crate::plugins::Store;
    use std::{env, process::Command};

    // Run the public Store API with process-local settings, without mutating
    // environment variables shared with other tests in the parent process.
    const CHILD: &str = "WORK_POLICY_FIXTURE_CHILD";
    if env::var_os(CHILD).is_none() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().canonicalize().unwrap();
        let result = Command::new(env::current_exe().unwrap())
            .args(["--exact", "plugins::policy::tests::current_registration_pending_commit_and_development_reload_recheck_policy"])
            .env(CHILD, "1").env("RPI_WORK_CONFIG_DIR", &path).current_dir(&path)
            .status().unwrap();
        assert!(result.success());
        assert!(path.join("fixture.tar").is_file());
        return;
    }
    let dir = env::current_dir().unwrap();
    assert_eq!(work_client::native_config_directory().unwrap(), dir);
    assert!(dir.read_dir().unwrap().next().is_none());
    let path = dir.join(FILE);
    let bytes = archive_bytes();
    let archive = Archive::parse(&bytes, "0.2.0").unwrap();
    let install = || Store::install(&archive, Some(INDEX.into()), None).unwrap();
    let publish = |value: &Value| fs::write(&path, value.to_string()).unwrap();
    let mut blocked = managed(true);
    blocked["denyVersions"] = json!([vulnerability()]);
    publish(&managed(false));
    let pending = install();
    publish(&blocked);
    assert_eq!(
        pending.commit_with_archive(&bytes).err(),
        Some(VERSION.into())
    );
    assert!(Store::load().unwrap().records().is_empty());
    publish(&policy());
    let installed = install().commit_with_archive(&bytes).unwrap();
    let visible = || Store::load().unwrap().desktop_snapshot().records()[0].enabled;
    assert!(visible());
    let mut stale = managed(true);
    stale["allow"] = policy()["allow"].clone();
    publish(&stale);
    assert!(!visible());
    assert_eq!(
        Store::change("example.plugin", Some(true), "0.2.0").err(),
        Some(SIGNATURE.into())
    );
    publish(&blocked);
    assert!(!visible());
    assert_eq!(
        Store::change("example.plugin", Some(true), "0.2.0").err(),
        Some(VERSION.into())
    );
    assert!(Store::load().unwrap().records()[0].enabled);
    publish(&managed(true));
    assert!(visible());
    assert!(
        Store::load().unwrap().records()[0]
            .inspector_grants
            .is_empty()
    );
    Store::remove(&installed.records()[0]).unwrap();
    fs::remove_file(&path).unwrap();
    let tar = dir.join("fixture.tar");
    fs::write(&tar, bytes).unwrap();
    let reload = || Store::reload_development_archive(&tar, "0.2.0");
    reload().unwrap();
    publish(&managed(true));
    assert_eq!(reload().err(), Some(DENIED.into()));
    assert!(!visible());
}

#[test]
fn named_policy_fields_are_required_at_every_level() {
    let mut valid = managed(false);
    valid["denyVersions"] = json!([vulnerability()]);
    for (pointer, fields) in [
        (
            "",
            &[
                "schemaVersion",
                "expiresAt",
                "deny",
                "allow",
                "publishers",
                "denyVersions",
            ][..],
        ),
        (
            "/publishers/0",
            &["id", "rootKey", "publicKey", "signature"],
        ),
        (
            "/allow/0",
            &[
                "id",
                "versions",
                "version",
                "source",
                "sha256",
                "publicKey",
                "signature",
            ],
        ),
        ("/denyVersions/0", &["id", "from", "until"]),
    ] {
        let mut malformed = valid.clone();
        let row = malformed.pointer_mut(pointer).unwrap();
        *row = Value::Array(fields.iter().map(|key| row[*key].clone()).collect());
        assert_eq!(
            super::Policy::parse(malformed.to_string().as_bytes()).err(),
            Some(INVALID),
            "{pointer}"
        );
    }
}
