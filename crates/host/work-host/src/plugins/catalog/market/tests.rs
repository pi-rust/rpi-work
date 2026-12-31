use super::*;
use serde_json::{Value, json};
use std::{fs, sync::Mutex, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
};

const TAR: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../examples/work-plugin-token-usage/token-usage-1.0.1.tar"
));
const FILE: &str = "token-usage-1.0.1.tar";
const HOST: &str = "0.1.91";

fn row(version: &str) -> Value {
    json!({"id":"token-usage","version":version,"size":TAR.len(),"sha256":Archive::digest(TAR)})
}

fn custom() -> Source {
    Source::https("https://mirror.example/repo").unwrap()
}

#[test]
fn explicit_preview_channel_and_stable_legacy_contract() {
    let mut doc = json!({"schemaVersion":1,"plugins":[row("1.0.1")]});
    assert!(super::super::Catalog::parse_stable(doc.to_string().as_bytes()).is_ok());
    doc["plugins"][0] = row("1.1.0-beta.1");
    assert!(super::super::Catalog::parse_stable(doc.to_string().as_bytes()).is_err());
    let doc = json!({"schemaVersion":2,"plugins":[row("1.2.1"),row("2.0.0-rc.1"),row("1.10.0")]})
        .to_string();
    let versions = |channel| {
        let listing = index::parse(&custom(), channel, doc.as_bytes()).unwrap();
        listing
            .versions("token-usage")
            .map(|release| release.metadata().version.to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(versions(Channel::default()), ["1.10.0", "1.2.1"]);
    assert_eq!(
        versions(Channel::IncludePreview),
        ["2.0.0-rc.1", "1.10.0", "1.2.1"]
    );
}

#[test]
fn rejects_untrusted_sources_and_excess_authority() {
    assert_eq!(
        custom().identity(),
        "https://mirror.example/repo/plugin-index.json"
    );
    for url in [
        "http://localhost/plugins",
        "file:///plugins",
        "https://user@mirror.example",
        "https://mirror.example/a?token",
        "https://mirror.example/#x",
        "https://mirror.example/a/../b",
        "https://mirror.example/a/%2e%2e/b",
    ] {
        assert!(Source::https(url).is_err());
    }
    assert!(Source::local(Path::new(".")).is_err());
    let reject = |plugins| {
        let doc = json!({"schemaVersion":2,"plugins":plugins}).to_string();
        assert!(matches!(
            index::parse(&custom(), Channel::IncludePreview, doc.as_bytes()),
            Err(Error::InvalidIndex)
        ));
    };
    let good = row("1.0.1");
    for (key, value) in [
        ("id", json!("../outside")),
        ("size", json!(work_plugin_api::MAX_ARCHIVE_BYTES + 1)),
        ("sha256", json!("A".repeat(64))),
        ("publisher", json!("official")),
        ("verified", json!(true)),
        ("signature", json!("self")),
        ("url", json!("https://other.example/archive")),
        ("releaseNotes", json!("\u{202e}")),
        ("tags", json!(["x".repeat(49)])),
        ("version", json!("1.0.0+rebuild")),
    ] {
        let mut invalid = good.clone();
        invalid[key] = value;
        reject(vec![invalid]);
    }
    reject(vec![good.clone(); 2]);
    reject(vec![good; 513]);
}

#[tokio::test]
async fn local_directory_verifies_archive_and_distrusts_index_claims() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join(INDEX_FILE);
    let tar = directory.path().join(FILE);
    let mut plugin = row("1.0.1");
    plugin["author"] = json!("pi-rust");
    plugin["tags"] = json!(["productivity"]);
    plugin["permissions"] = json!(["background.run"]);
    plugin["dependencies"] = json!(["skill:example"]);
    plugin["releaseNotes"] = json!("First line\nSecond line");
    let doc = json!({"schemaVersion":2,"plugins":[plugin]});
    fs::write(&path, doc.to_string()).unwrap();
    fs::write(&tar, TAR).unwrap();
    let network = NetworkSettings::direct();
    let source = Source::local(&path).unwrap();
    let listing = source.discover(Channel::Stable, &network).await.unwrap();
    let release = listing.versions("token-usage").next().unwrap();
    assert_eq!(release.source().identity(), source.identity());
    assert!(source.identity().starts_with("local:"));
    let metadata = release.metadata();
    assert_eq!(metadata.publisher, Publisher::Unverified);
    assert_eq!(metadata.author.as_deref(), Some("pi-rust"));
    assert_eq!(metadata.tags, ["productivity"]);
    assert_eq!(
        metadata.release_notes.as_deref(),
        Some("First line\nSecond line")
    );
    assert_eq!(metadata.permissions, ["background.run"]);
    assert_eq!(metadata.dependencies, ["skill:example"]);
    let events = Mutex::new(vec![]);
    let (archive, bytes) = release
        .archive_with_progress(&network, HOST, &|event| events.lock().unwrap().push(event))
        .await
        .unwrap();
    assert_eq!(bytes, TAR);
    assert_eq!(
        requirements(&archive).permissions,
        BTreeSet::from(["desktop.usageNodes", "desktop.queryUsage"])
    );
    assert!(requirements(&archive).dependencies.is_empty());
    assert_eq!(
        events.into_inner().unwrap(),
        [
            ArchiveProgress::Resolving,
            ArchiveProgress::Transferring {
                received: 0,
                total: TAR.len()
            },
            ArchiveProgress::Transferring {
                received: TAR.len(),
                total: TAR.len()
            },
            ArchiveProgress::Verifying
        ]
    );
    assert!(matches!(
        release
            .archive_with_progress(&network, "0.0.1", &|_| {})
            .await,
        Err(Error::InvalidArchive)
    ));
    let invalid = json!({"schemaVersion":1,"plugins":[{"sha256":"0".repeat(64),"id":"token-usage","version":"1.0.1","size":TAR.len()}]});
    fs::write(&path, invalid.to_string()).unwrap();
    let changed = source.discover(Channel::Stable, &network).await.unwrap();
    assert!(matches!(
        changed.releases[0]
            .archive_with_progress(&network, HOST, &|_| {})
            .await,
        Err(Error::InvalidArchive)
    ));
    // A stale selection may still preview the original pinned bytes, but may
    // not commit an installation after the authority changed the digest.
    assert_eq!(
        release.recheck_install(&network, HOST, &archive).await,
        Err(Error::InvalidIndex)
    );
    // A different index cannot mutate a previous selection.
    assert!(
        release
            .archive_with_progress(&network, HOST, &|_| {})
            .await
            .is_ok()
    );
}

#[cfg(unix)]
#[tokio::test]
async fn local_source_rejects_links_and_never_reopens_a_replaced_directory() {
    use std::os::unix::fs::symlink;
    let tmp = tempfile::tempdir().unwrap();
    let selected = tmp.path().join("selected");
    let outside = tmp.path().join("outside");
    fs::create_dir(&selected).unwrap();
    fs::create_dir(&outside).unwrap();
    let index = selected.join(INDEX_FILE);
    let external = outside.join(INDEX_FILE);
    fs::write(
        &external,
        json!({"schemaVersion":1,"plugins":[row("1.0.1")]}).to_string(),
    )
    .unwrap();
    symlink(&external, &index).unwrap();
    let source = Source::local(&selected).unwrap();
    let network = NetworkSettings::direct();
    assert!(source.discover(Channel::Stable, &network).await.is_err());
    fs::remove_file(&index).unwrap();
    fs::hard_link(&external, &index).unwrap();
    assert!(source.discover(Channel::Stable, &network).await.is_err());
    fs::remove_file(&index).unwrap();
    fs::copy(&external, &index).unwrap();
    fs::write(outside.join(FILE), TAR).unwrap();
    symlink(outside.join(FILE), selected.join(FILE)).unwrap();
    let listing = source.discover(Channel::Stable, &network).await.unwrap();
    fs::rename(&selected, tmp.path().join("moved")).unwrap();
    symlink(&outside, &selected).unwrap();
    assert!(Source::local(&selected).is_err());
    assert!(matches!(
        listing.releases[0]
            .archive_with_progress(&network, HOST, &|_| {})
            .await,
        Err(Error::Unavailable)
    ));
}

// Only private transport helpers receive loopback clients. Public constructors
// always enforce HTTPS and the selected network policy.
fn loopback() -> Client {
    without_redirects(Client::builder().no_proxy().timeout(Duration::from_secs(3))).unwrap()
}

async fn server(
    responses: Vec<(&'static str, &'static str, Vec<u8>)>,
) -> (Url, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = Url::parse(&format!("http://{}/", listener.local_addr().unwrap())).unwrap();
    let handler = tokio::spawn(async move {
        for (path, status, body) in responses {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = String::new();
            BufReader::new(&mut stream)
                .read_line(&mut request)
                .await
                .unwrap();
            assert_eq!(request.split_whitespace().nth(1), Some(path));
            stream
                .write_all(
                    format!(
                        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    )
                    .as_bytes(),
                )
                .await
                .unwrap();
            stream.write_all(&body).await.unwrap();
        }
    });
    (base, handler)
}

#[tokio::test]
async fn self_hosted_index_preserves_directory_and_fails_closed_on_redirect() {
    let doc = json!({"schemaVersion":2,"plugins":[row("1.0.1")]}).to_string();
    let (base, handler) = server(vec![
        ("/repo/plugin-index.json", "200 OK", doc.into_bytes()),
        ("/repo/token-usage-1.0.1.tar", "200 OK", TAR.to_vec()),
        (
            "/repo/plugin-index.json",
            "302 Found\r\nLocation: /outside",
            vec![],
        ),
        (
            "/repo/token-usage-1.0.1.tar",
            "307 Temporary Redirect\r\nLocation: /outside",
            vec![],
        ),
    ])
    .await;
    let index_url = base.join("repo/plugin-index.json").unwrap();
    let url = super::super::archive_url(&index_url, None, FILE).unwrap();
    let client = loopback();
    let bytes = download(&client, index_url.clone(), MAX_INDEX_BYTES, INDEX_FILE)
        .await
        .unwrap();
    let listing = index::parse(&custom(), Channel::Stable, &bytes).unwrap();
    let item = listing.releases[0].metadata();
    assert_eq!(item.publisher, Publisher::Unverified);
    let tar = download(&client, url.clone(), item.size, FILE)
        .await
        .unwrap();
    assert_eq!(item.sha256.as_ref(), Some(&Archive::digest(&tar)));
    assert!(
        download(&client, index_url, MAX_INDEX_BYTES, INDEX_FILE)
            .await
            .is_err()
    );
    assert!(download(&client, url, item.size, FILE).await.is_err());
    handler.await.unwrap();
}

fn record(version: &str, prerelease: bool, draft: bool) -> Value {
    json!({"tag_name":format!("token-usage-v{version}"), "draft":draft,"prerelease":prerelease,"body":"Notes", "author":{"login":"example"},"assets":[
        {"name":"plugin-index.json","size":256},
        {"name":format!("token-usage-{version}.tar"),"size":TAR.len(),"digest":format!("sha256:{}",Archive::digest(TAR)),"browser_download_url":"https://untrusted.example/other"}
    ]})
}

#[tokio::test]
async fn official_pages_bind_repository_account_and_tar_to_release_index() {
    const API: &str = "/api?per_page=100&page=1";
    const INDEX: &str = "/releases/download/token-usage-v1.0.1/plugin-index.json";
    let mut unverified = record("1.0.0", false, false);
    unverified["assets"][1]["digest"] = Value::Null;
    let doc = json!([
        record("1.0.1", false, false),
        record("2.0.0", true, false),
        record("2.1.0-rc.1", false, false),
        record("3.0.0", false, true),
        unverified
    ])
    .to_string();
    let mut index =
        json!({"schemaVersion":1,"releaseTag":"token-usage-v1.0.1","plugins":[row("1.0.1")]});
    let good = index.to_string();
    index["plugins"][0]["sha256"] = json!("0".repeat(64));
    let (base, handler) = server(vec![
        (API, "200 OK", doc.as_bytes().to_vec()),
        (API, "200 OK", doc.into_bytes()),
        (INDEX, "200 OK", good.into_bytes()),
        (
            "/releases/download/token-usage-v1.0.1/token-usage-1.0.1.tar",
            "200 OK",
            TAR.to_vec(),
        ),
        (INDEX, "200 OK", index.to_string().into_bytes()),
    ])
    .await;
    let client = loopback();
    let source = Source::official().unwrap();
    let api = base.join("api").unwrap();
    let root = base
        .join("releases/latest/download/plugin-index.json")
        .unwrap();
    let stable = official::pages(&source, Channel::Stable, &api, &client)
        .await
        .unwrap();
    assert_eq!(stable.releases.len(), 2);
    assert_eq!(
        stable.releases[1].metadata().publisher,
        Publisher::Unverified
    );
    let release = &stable.releases[0];
    assert_eq!(release.metadata().publisher, Publisher::OfficialRepository);
    assert_eq!(release.metadata().author.as_deref(), Some("example"));
    assert_eq!(release.metadata().release_notes.as_deref(), Some("Notes"));
    let preview = official::pages(&source, Channel::IncludePreview, &api, &client)
        .await
        .unwrap();
    assert_eq!(preview.releases.len(), 4);
    assert!(preview.releases[..2].iter().all(|r| r.metadata().preview));
    let (_, tar) = official::fetch(&client, release, &root, FILE, &|_| {})
        .await
        .unwrap();
    assert_eq!(tar, TAR);
    assert_eq!(
        official::fetch(&client, release, &root, FILE, &|_| {}).await,
        Err(Error::InvalidIndex)
    );
    handler.await.unwrap();
}

#[test]
fn only_github_asset_downloads_allow_one_pinned_https_hop() {
    let signed =
        Url::parse("https://release-assets.githubusercontent.com/path?sig=example").unwrap();
    assert!(official::allowed_asset_redirect(&signed, 1));
    assert!(!official::allowed_asset_redirect(&signed, 2));
    for url in [
        "http://release-assets.githubusercontent.com/path",
        "https://release-assets.githubusercontent.com.bad.example/",
        "https://name@release-assets.githubusercontent.com/",
        "https://release-assets.githubusercontent.com:9443/",
        "https://localhost/other",
    ] {
        assert!(!official::allowed_asset_redirect(
            &Url::parse(url).unwrap(),
            1
        ));
    }
}

#[test]
fn requirements_use_compiled_component_capabilities_and_typed_manifest_dependencies() {
    let mut manifest: Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../examples/work-plugin-rich-panel/plugin.json"
    )))
    .unwrap();
    manifest["dependencies"] = json!([{"kind":"skill","name":"example","version":"^1.0"}]);
    let mut component: Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../examples/work-plugin-rich-panel/panels/component.json"
    )))
    .unwrap();
    component["actions"] =
        json!({"inspect":{"capability":"desktop.capabilities.get","localOnly":true}});
    let mut tar = tar::Builder::new(Vec::new());
    for (path, contents) in [
        ("plugin.json", manifest.to_string()),
        ("panels/component.json", component.to_string()),
        ("panels/guide.html", "<p>Test</p>".to_owned()),
    ] {
        let mut header = tar::Header::new_ustar();
        header.set_mode(0o644);
        header.set_size(contents.len() as u64);
        tar.append_data(&mut header, path, contents.as_bytes())
            .unwrap();
    }
    let archive = Archive::parse(&tar.into_inner().unwrap(), HOST).unwrap();
    let actual = requirements(&archive);
    assert_eq!(
        actual.permissions,
        BTreeSet::from(["desktop.capabilities.get"])
    );
    assert_eq!(actual.dependencies[0].name, "example");
    assert_eq!(actual.dependencies[0].version, "^1.0");
}

#[tokio::test]
async fn preview_tag_keeps_the_package_version_and_pins_both_assets() {
    const API: &str = "/api?per_page=100&page=1";
    const TAG: &str = "token-usage-v1.0.1-preview";
    let mut candidate = record("1.0.1", true, false);
    candidate["tag_name"] = json!(TAG);
    let doc = json!([candidate, record("1.0.1", false, false)]).to_string();
    let index = json!({"schemaVersion":1,"releaseTag":TAG,"plugins":[row("1.0.1")]}).to_string();
    let (base, handler) = server(vec![
        (API, "200 OK", doc.as_bytes().to_vec()),
        (API, "200 OK", doc.into_bytes()),
        (
            "/releases/download/token-usage-v1.0.1-preview/plugin-index.json",
            "200 OK",
            index.as_bytes().to_vec(),
        ),
        (
            "/releases/download/token-usage-v1.0.1-preview/token-usage-1.0.1.tar",
            "200 OK",
            TAR.to_vec(),
        ),
    ])
    .await;
    let client = loopback();
    let source = Source::official().unwrap();
    let api = base.join("api").unwrap();
    let root = base
        .join("releases/latest/download/plugin-index.json")
        .unwrap();
    let stable = official::pages(&source, Channel::Stable, &api, &client)
        .await
        .unwrap();
    assert_eq!(stable.releases.len(), 1);
    assert!(!stable.releases[0].metadata().preview);
    let both = official::pages(&source, Channel::IncludePreview, &api, &client)
        .await
        .unwrap();
    assert_eq!(both.releases.len(), 2);
    let release = &both.releases[1];
    assert!(release.metadata().preview);
    assert_eq!(release.metadata().version.to_string(), "1.0.1");
    assert_eq!(
        official::fetch(&client, release, &root, FILE, &|_| {})
            .await
            .unwrap()
            .1,
        TAR
    );
    assert!(index::tagged(index.as_bytes(), "token-usage-v1.0.1").is_err());
    assert_eq!(
        index::parse(&source, Channel::Stable, index.as_bytes())
            .unwrap()
            .releases
            .len(),
        0
    );
    handler.await.unwrap();
}

#[tokio::test]
async fn promotion_requires_paired_official_tags_and_exact_digests() {
    let source = Source::official().unwrap();
    let archive = Archive::parse(TAR, HOST).unwrap();
    let prior_hash = "c".repeat(64);
    let mut old = record("1.0.1", true, false);
    old["tag_name"] = json!("token-usage-v1.0.1-preview");
    old["assets"][1]["digest"] = json!(format!("sha256:{prior_hash}"));
    let releases = json!([old, record("1.0.1", false, false)]).to_string();
    let (base, handler) = server(vec![(
        "/api?per_page=100&page=1",
        "200 OK",
        releases.into_bytes(),
    )])
    .await;
    let mut listing = official::pages(
        &source,
        Channel::IncludePreview,
        &base.join("api").unwrap(),
        &loopback(),
    )
    .await
    .unwrap();
    handler.await.unwrap();
    let mut installed:crate::plugins::Record=serde_json::from_value(json!({"manifest":archive.manifest(),"sha256":prior_hash,"source":source.identity(),"enabled":true})).unwrap();
    let proof = listing.promotion(0, &installed, &archive).unwrap();
    assert!(proof.matches(&installed, &archive));
    assert!(listing.promotion(1, &installed, &archive).is_none());
    installed.sha256 = "a".repeat(64);
    assert!(!proof.matches(&installed, &archive));
    assert!(listing.promotion(0, &installed, &archive).is_none());
    installed.sha256 = prior_hash;
    listing.releases[1].source = custom();
    assert!(listing.promotion(0, &installed, &archive).is_none());
    listing.releases[1].source = source;
    listing.releases[0].metadata.publisher = Publisher::Unverified;
    assert!(listing.promotion(0, &installed, &archive).is_none());
}

fn reviewed(review: Value) -> Value {
    let mut item = row("1.0.1");
    item["author"] = json!("example");
    item["review"] = review;
    json!({"schemaVersion":2, "plugins":[item]})
}

#[test]
fn source_hints_are_bounded_and_cannot_mint_a_publisher_or_feedback_url() {
    let parse = |review| {
        index::parse(
            &custom(),
            Channel::Stable,
            reviewed(review).to_string().as_bytes(),
        )
    };
    for invalid in [
        json!({"publisher":"official"}),
        json!({"verified":true}),
        json!({"risk":"standard"}),
        json!({"issueUrl":"https://untrusted.invalid"}),
        json!({"withdrawn":"true"}),
        json!({"withdrawn":null}),
        json!({"advisory":"bad\u{202e}id"}),
        json!({"advisory":"x".repeat(1025)}),
        json!({"advisory":"line\nbreak"}),
        json!({"work":"=bad"}),
        json!({"platforms":["linux"]}),
        json!({"platforms":["linux-x86_64","linux-x86_64"]}),
        json!({"platforms":["../outside"]}),
        json!({"collections":["a","a"]}),
        json!({"collections":[" a"]}),
        json!({"collections":vec!["a";9]}),
    ] {
        assert!(matches!(parse(invalid), Err(Error::InvalidIndex)));
    }
    let platform = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
    let listing = parse(json!({"work":">=0.1.90, <1.0.0","platforms":[platform],"collections":["Tools"],"advisory":"[help](file:///tmp/demo) <b>text</b>"})).unwrap();
    let release = &listing.releases[0];
    assert_eq!(release.collections(), ["Tools"]);
    assert_eq!(release.metadata().publisher, Publisher::Unverified);
    assert_eq!(release.issue_page(), None);
    assert_eq!(release.compatibility(HOST), Compatibility::Matches);
    assert_eq!(release.compatibility("1.0.0"), Compatibility::Incompatible);
    assert!(!release.can_review("invalid"));
    assert_eq!(release.declared_risk(), Risk::High);
    assert_eq!(
        release.advisory(),
        Some("[help](file:///tmp/demo) <b>text</b>")
    );
    let no_claims = parse(json!({})).unwrap();
    assert_eq!(no_claims.releases[0].declared_risk(), Risk::Unknown);
    assert_eq!(
        no_claims.releases[0].compatibility(HOST),
        Compatibility::Unknown
    );
    let unsupported = parse(json!({"platforms":["other-unknown"]})).unwrap();
    assert!(!unsupported.releases[0].can_review(HOST));
    let mut legacy = reviewed(json!({"withdrawn":true}));
    legacy["schemaVersion"] = json!(1);
    assert!(index::parse(&custom(), Channel::Stable, legacy.to_string().as_bytes()).is_err());
}

#[tokio::test]
async fn withdrawal_before_or_during_transfer_blocks_preview_and_export() {
    let dir = tempfile::tempdir().unwrap();
    let source = Source::local(dir.path()).unwrap();
    let network = NetworkSettings::direct();
    let write =
        |review| fs::write(dir.path().join(INDEX_FILE), reviewed(review).to_string()).unwrap();
    write(json!({}));
    let original = source
        .discover(Channel::Stable, &network)
        .await
        .unwrap()
        .releases
        .remove(0);
    write(json!({"withdrawn":true}));
    let withdrawn = source
        .discover(Channel::Stable, &network)
        .await
        .unwrap()
        .releases
        .remove(0);
    assert!(withdrawn.withdrawn());
    assert!(matches!(
        withdrawn
            .archive_with_progress(&network, HOST, &|_| panic!("must not start"))
            .await,
        Err(Error::InvalidIndex)
    ));
    assert!(matches!(
        withdrawn.offline_package(&network, HOST).await,
        Err(Error::InvalidIndex)
    ));
    assert!(matches!(
        original
            .archive_with_progress(&network, HOST, &|event| assert!(matches!(
                event,
                ArchiveProgress::Resolving
            )))
            .await,
        Err(Error::InvalidIndex)
    ));
    write(json!({"work":">=100.0.0"}));
    let incompatible = source
        .discover(Channel::Stable, &network)
        .await
        .unwrap()
        .releases
        .remove(0);
    assert!(matches!(
        incompatible
            .archive_with_progress(&network, HOST, &|_| panic!("no TAR access"))
            .await,
        Err(Error::InvalidIndex)
    ));
    write(json!({}));
    fs::write(dir.path().join(FILE), TAR).unwrap();
    assert!(matches!(
        original
            .archive_with_progress(&network, HOST, &|event| {
                if matches!(event, ArchiveProgress::Verifying) {
                    write(json!({"withdrawn":true}));
                }
            })
            .await,
        Err(Error::InvalidIndex)
    ));
    fs::remove_file(dir.path().join(INDEX_FILE)).unwrap();
    assert!(matches!(
        original
            .archive_with_progress(&network, HOST, &|_| {})
            .await,
        Err(Error::Unavailable)
    ));
}

#[tokio::test]
async fn official_advisories_use_only_exact_repository_assets_and_recheck_the_tag() {
    let mut current = record("1.0.1", false, false);
    current["body"] = json!("workrpi-withdrawn [click](https://untrusted.invalid)");
    current["assets"]
        .as_array_mut()
        .unwrap()
        .push(json!({"name":"workrpi-advisory","label":"Update required","size":1}));
    let (base, handler) = server(vec![(
        "/api?per_page=100&page=1",
        "200 OK",
        json!([current]).to_string().into_bytes(),
    )])
    .await;
    let listing = official::pages(
        &Source::official().unwrap(),
        Channel::Stable,
        &base.join("api").unwrap(),
        &loopback(),
    )
    .await
    .unwrap();
    handler.await.unwrap();
    let release = &listing.releases[0];
    assert!(!release.withdrawn());
    assert_eq!(release.metadata().publisher, Publisher::OfficialRepository);
    assert_eq!(
        release.issue_page().as_deref(),
        Some("https://github.com/pi-rust/rpi-plugins/issues/new")
    );
    assert_eq!(release.advisory(), Some("Update required"));
    let check = |data: &Value| official::check_record(release, data.to_string().as_bytes());
    assert!(check(&current).is_ok());
    let mut changed = current.clone();
    changed["author"]["login"] = json!("other");
    assert_eq!(check(&changed), Err(Error::InvalidIndex));
    current["assets"]
        .as_array_mut()
        .unwrap()
        .push(json!({"name":"workrpi-withdrawn","size":1}));
    assert_eq!(check(&current), Err(Error::InvalidIndex));
}

#[tokio::test]
async fn offline_directory_roundtrips_verified_bytes_and_never_exports_authority() {
    let input = tempfile::tempdir().unwrap();
    let dest = tempfile::tempdir().unwrap();
    let network = NetworkSettings::direct();
    let mut doc = reviewed(json!({"collections":["Tools"],"advisory":"Read before use"}));
    doc["plugins"][0]["releaseNotes"] = json!("private notes");
    fs::write(input.path().join(FILE), TAR).unwrap();
    fs::write(input.path().join(INDEX_FILE), doc.to_string()).unwrap();
    fs::write(dest.path().join(FILE), b"existing").unwrap();
    let source = Source::local(input.path()).unwrap();
    let release = source
        .discover(Channel::Stable, &network)
        .await
        .unwrap()
        .releases
        .remove(0);
    let folder = release
        .offline_package(&network, HOST)
        .await
        .unwrap()
        .save(dest.path())
        .unwrap();
    assert_eq!(folder.parent(), Some(dest.path()));
    assert_eq!(fs::read(dest.path().join(FILE)).unwrap(), b"existing");
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 2);
    let new_doc = fs::read_to_string(folder.join(INDEX_FILE)).unwrap();
    assert!(
        !new_doc.contains("private notes")
            && !new_doc.contains("example")
            && !new_doc.contains(source.identity())
    );
    let offline = Source::local(&folder)
        .unwrap()
        .discover(Channel::Stable, &network)
        .await
        .unwrap()
        .releases
        .remove(0);
    assert_eq!(offline.advisory(), Some("Read before use"));
    assert_eq!(offline.metadata().publisher, Publisher::Unverified);
    assert_eq!(offline.collections(), ["Tools"]);
    let (checked, bytes) = offline
        .archive_with_progress(&network, HOST, &|_| {})
        .await
        .unwrap();
    assert_eq!(bytes, TAR);
    assert_eq!(archive_risk(&checked), Risk::Elevated);
    fs::write(folder.join(FILE), vec![0; TAR.len()]).unwrap();
    assert!(matches!(
        offline.archive_with_progress(&network, HOST, &|_| {}).await,
        Err(Error::InvalidArchive)
    ));
}

#[tokio::test]
async fn policies_never_cross_sources_or_convert_a_preview_to_stable() {
    let network = NetworkSettings::direct();
    let mut active = reviewed(json!({}));
    active["plugins"][0]["permissions"] = json!(["background.run"]);
    active["plugins"]
        .as_array_mut()
        .unwrap()
        .push(row("1.1.0-rc.1"));
    let primary = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    fs::write(primary.path().join(INDEX_FILE), active.to_string()).unwrap();
    fs::write(primary.path().join(FILE), TAR).unwrap();
    fs::write(
        other.path().join(INDEX_FILE),
        reviewed(json!({"withdrawn":true})).to_string(),
    )
    .unwrap();
    let listing = Source::local(primary.path())
        .unwrap()
        .discover(Channel::IncludePreview, &network)
        .await
        .unwrap();
    let withdrawn = Source::local(other.path())
        .unwrap()
        .discover(Channel::Stable, &network)
        .await
        .unwrap();
    assert!(withdrawn.releases[0].withdrawn());
    assert!(listing.releases[0].metadata().preview);
    assert!(matches!(
        listing.releases[0].offline_package(&network, HOST).await,
        Err(Error::InvalidIndex)
    ));
    let stable = &listing.releases[1];
    assert_eq!(stable.declared_risk(), Risk::High);
    let (archive, _) = stable
        .archive_with_progress(&network, HOST, &|_| {})
        .await
        .unwrap();
    assert_eq!(archive_risk(&archive), Risk::Elevated);
    let mut manifest = archive.manifest().clone();
    assert_eq!(manifest_risk(&manifest, false), Risk::Standard);
    manifest.dependencies.push(
        serde_json::from_value(json!({"name":"example","version":"^1.0.0","kind":"extension"}))
            .unwrap(),
    );
    assert_eq!(manifest_risk(&manifest, false), Risk::High);
    fs::write(
        primary.path().join(INDEX_FILE),
        reviewed(json!({"advisory":"New warning"})).to_string(),
    )
    .unwrap();
    assert!(matches!(
        stable.archive_with_progress(&network, HOST, &|_| {}).await,
        Err(Error::InvalidIndex)
    ));
}
