use super::*;
use serde_json::json;

// The desktop crate has no TAR writer. Build regular POSIX ustar entries in
// memory so the same parser and platform checks run as for a local import.
fn archive() -> Archive {
    let path = format!("resources/example.{}", std::env::consts::DLL_EXTENSION);
    let manifest = json!({
        "schemaVersion":2, "id":"provider", "name":"Provider", "version":"2.0.0", "engines":{"work":"*"},
        "resources":[{"kind":"extension", "name":"example", "version":"2.0.0",
          "source":{"type":"prebuilt", "targets":{(work_plugin_api::target()):path}}}],
        "dependencies":[{"kind":"skill","name":"helper", "version":"^1.2", "sha256":"a".repeat(64)}],
        "background":{"activation":"startup","permissions":["background.run","background.hooks.observe"]}
    }).to_string();
    let mut bytes = Vec::new();
    for (name, contents) in [
        ("plugin.json", manifest.as_str()),
        (&path, "fixture"),
        ("background/main.js", "void 0;"),
    ] {
        let mut header = [0u8; 512];
        header[..name.len()].copy_from_slice(name.as_bytes());
        header[124..136].copy_from_slice(format!("{:011o}\0", contents.len()).as_bytes());
        header[148..156].fill(b' ');
        header[156] = b'0';
        header[257..265].copy_from_slice(b"ustar\x0000");
        let sum: u32 = header.iter().map(|n| u32::from(*n)).sum();
        header[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
        bytes.extend(header);
        bytes.extend_from_slice(contents.as_bytes());
        bytes.resize(bytes.len().next_multiple_of(512), 0);
    }
    bytes.resize(bytes.len() + 1024, 0);
    Archive::parse(&bytes, HOST_VERSION).unwrap()
}

fn record(manifest: &Manifest) -> Record {
    manifest.validate(HOST_VERSION).unwrap();
    serde_json::from_value(json!({"manifest":manifest,"enabled":true,"sha256":"c".repeat(64)}))
        .unwrap()
}

fn previous(archive: &Archive) -> Record {
    let mut manifest = archive.manifest().clone();
    manifest.version = "1.0.0".into();
    manifest.resources[0].version = "1.0.0".into();
    manifest.background.as_mut().unwrap().permissions[1] = "background.services.call".into();
    let mut prior = record(&manifest);
    prior
        .inspector_grants
        .extend(manifest.background.unwrap().permissions);
    prior
}

#[test]
fn grants_follow_the_registered_approval_and_parsed_panel_and_worker() {
    let incoming = archive();
    let mut prior = previous(&incoming);
    let diff = permissions(&incoming, Some(&prior));
    assert_eq!(diff.granted.len(), 2);
    assert_eq!(diff.added, ["background.hooks.observe"]);
    assert_eq!(diff.removed, ["background.services.call"]);
    prior.inspector_grants.clear();
    assert_eq!(
        permissions(&incoming, Some(&prior)).added,
        ["background.hooks.observe", "background.run"]
    );
    let panel = Archive::parse(
        include_bytes!("../../../../../examples/work-plugin-token-usage/token-usage-1.0.1.tar"),
        HOST_VERSION,
    )
    .unwrap();
    assert_eq!(
        permissions(&panel, None).added,
        ["desktop.queryUsage", "desktop.usageNodes"]
    );
}

#[test]
fn requirements_compare_versions_hashes_and_case_in_both_directions() {
    let incoming = archive();
    let mut provider = incoming.manifest().clone();
    provider.id = "other".into();
    provider.dependencies.clear();
    provider.resources[0] = serde_json::from_value(json!({"kind":"skill", "name":"helper", "version":"1.3.0", "source":{"type":"global", "sha256":"a".repeat(64)}})).unwrap();
    let issue = |manifest: &Manifest| {
        graph(incoming.manifest(), &[record(manifest)])
            .nth(1)
            .unwrap()
            .peers[0]
            .2
    };
    assert_eq!(issue(&provider), None);
    provider.resources[0].version = "2.0.0".into();
    assert_eq!(issue(&provider), Some(Conflict::Version));
    provider.resources[0].version = "1.3.0".into();
    provider.resources[0].source = Source::Global {
        sha256: "b".repeat(64),
    };
    assert_eq!(issue(&provider), Some(Conflict::Digest));
    provider.resources.clear();
    provider.dependencies = incoming.manifest().dependencies.clone();
    for (version, conflict) in [
        ("~1.2", false),
        (">1.2, <1.4", false),
        ("<1.2", true),
        ("^2", true),
        (">1", true),
        (">1.2.0, <1.2.2", false),
        (">=2.0.0-alpha", false), // Conservatively defer a prerelease range.
    ] {
        provider.dependencies[0].version = version.into();
        assert_eq!(
            issue(&provider),
            conflict.then_some(Conflict::Version),
            "{version}"
        );
    }
    provider.dependencies[0].name = "Helper".into();
    assert_eq!(issue(&provider), Some(Conflict::Case));
}

#[cfg(feature = "ui-tests")]
#[gpui::test]
fn preview_rechecks_enabled_consumers_and_allows_upgrade_and_reuse(cx: &mut gpui::TestAppContext) {
    let incoming = archive();
    let prior = previous(&incoming);
    let mut consumer = incoming.manifest().clone();
    consumer.id = "consumer".into();
    consumer.resources.clear();
    consumer.dependencies = vec![
        serde_json::from_value(json!({"kind":"extension", "name":"example", "version":"^1.0"}))
            .unwrap(),
    ];
    let mut peer = record(&consumer);
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::updates::Updates::initialize(vec![], cx);
        let view = cx.new(|cx| {
            Shell::new(
                crate::data::Snapshot::fixture(),
                None,
                gpui::WindowAppearance::Light,
                cx,
            )
        });
        view.update(cx, |shell, cx| {
            let mut check = |records: &[&Record], blocked| {
                let registry = serde_json::from_value(json!({"records":records})).unwrap();
                shell.desktop_plugins.set_archives(Store(registry));
                assert_eq!(shell.market_conflict(&incoming), blocked);
                let _preview = shell.market_inspection(&incoming, cx);
            };
            check(&[&prior], false);
            check(&[&prior, &peer], true);
            peer.enabled = false;
            check(&[&prior, &peer], false);
            peer.enabled = true;
            peer.manifest.dependencies[0].version = "^2.0".into();
            check(&[&peer], false);
            peer.manifest.resources = incoming.manifest().resources.clone();
            check(&[&peer], false);
            peer.manifest.resources[0].kind = NativeKind::Skill;
            peer.manifest.resources[0].version = "1.0.0".into();
            peer.manifest.resources[0].source = Source::Global {
                sha256: "b".repeat(64),
            };
            peer.manifest.validate(HOST_VERSION).unwrap();
            check(&[&peer], false);
        });
    });
}
