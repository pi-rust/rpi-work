//! Desktop discovery combines the public portal with verified release indexes.

use std::{collections::BTreeMap, time::Duration};

use futures_util::{StreamExt, stream};
use reqwest::Client;
use semver::Version;
use serde::Deserialize;
use work_downloads::{Url, append_path};
use work_plugin_api::{canonical_plugin_id, is_plugin_id};

use super::{
    Catalog, Entry, MAX_INDEX_BYTES, archive_url, cdn_indexes, download, fetch_preferred_index,
    source,
};

const RELEASES: &str = "RPI_WORK_PLUGIN_RELEASES_API_URL";
const OFFICIAL_REPOSITORY: &str = "https://github.com/pi-rust/rpi-plugins";
const PAGE_SIZE: usize = 48;

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
}

impl Release {
    fn plugin_version(&self) -> Option<(&str, Version)> {
        let (id, version) = self.tag_name.rsplit_once("-v")?;
        let version = Version::parse(version).ok()?;
        (!self.draft
            && !self.prerelease
            && is_plugin_id(id)
            && version.pre.is_empty()
            && version.build.is_empty()
            && self
                .assets
                .iter()
                .any(|asset| asset.name == "plugin-index.json"))
        .then_some((canonical_plugin_id(id), version))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PortalPlugin {
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub name_zh: String,
    #[serde(default)]
    pub name_en: String,
    #[serde(rename = "type")]
    kind: String,
    repository: String,
    #[serde(default)]
    official: bool,
    #[serde(skip)]
    pub page: Option<Url>,
}

#[derive(Deserialize)]
struct PortalPage {
    items: Vec<PortalPlugin>,
    meta: PageMeta,
}

#[derive(Deserialize)]
struct PageMeta {
    total: usize,
    page: usize,
    #[serde(alias = "perPage")]
    per_page: usize,
}

#[must_use]
pub fn is_official_source(value: &str) -> bool {
    ["github", "cdn"]
        .into_iter()
        .any(|kind| source(Some(kind), None).is_ok_and(|url| value == url.as_str()))
}

pub async fn desktop_index(client: &Client) -> Result<(Url, Catalog), String> {
    desktop_index_with_network(client, &work_downloads::NetworkSettings::default()).await
}

pub async fn desktop_index_with_network(
    client: &Client,
    network: &work_downloads::NetworkSettings,
) -> Result<(Url, Catalog), String> {
    let github = work_downloads::bundled_url("RPI_WORK_PLUGIN_INDEX_URL")?;
    let publisher = network
        .url("RPI_WORK_PLUGIN_INDEX_URL")?
        .unwrap_or_else(|| github.clone());
    let cdn = cdn_indexes(network)?;
    if (publisher != github || network.url_override("RPI_WORK_PLUGIN_INDEX_URL").is_some())
        && let Ok(catalog) = Catalog::fetch(client, &publisher).await
    {
        return Ok((publisher, catalog));
    }
    let (legacy, portal) = tokio::join!(
        fetch_preferred_index(client, cdn.clone(), github.clone()),
        tokio::time::timeout(Duration::from_secs(12), portal_plugins(client, network)),
    );
    let portal = portal.ok().and_then(Result::ok);
    let complete_locally =
        legacy
            .as_ref()
            .ok()
            .zip(portal.as_ref())
            .is_some_and(|((_, index), entries)| {
                !entries.is_empty()
                    && entries.iter().all(|plugin| {
                        index.plugins.iter().any(|entry| {
                            canonical_plugin_id(&entry.id) == canonical_plugin_id(&plugin.name)
                                && Version::parse(&entry.version).ok()
                                    >= Version::parse(&plugin.version).ok()
                        })
                    })
            });
    let (releases, complete) = if complete_locally && network.url_override(RELEASES).is_none() {
        (Vec::new(), true)
    } else {
        let release_api = network
            .url(RELEASES)?
            .ok_or("Missing plugin releases API")?;
        let (releases, complete) = release_indexes(client, &github, &cdn, &release_api).await;
        let fallback = work_downloads::bundled_url(RELEASES)?;
        if releases.is_empty() && !complete && fallback != release_api {
            release_indexes(client, &github, &cdn, &fallback).await
        } else {
            (releases, complete)
        }
    };
    let partial = legacy.is_err() || !complete || portal.is_none();
    let (url, mut catalog) = match legacy {
        Ok(value) => value,
        Err(error) if releases.is_empty() && portal.is_none() => return Err(error),
        Err(_) => (
            github,
            Catalog {
                schema_version: 1,
                release_tag: None,
                plugins: Vec::new(),
                portal_plugins: Vec::new(),
                desktop_partial: false,
            },
        ),
    };
    merge_entries(&mut catalog, releases, portal.unwrap_or_default());
    catalog.desktop_partial = partial;
    Ok((url, catalog))
}

async fn release_indexes(
    client: &Client,
    github: &Url,
    cdn: &[Url],
    api: &Url,
) -> (Vec<Entry>, bool) {
    let mut found = BTreeMap::new();
    let collect = async {
        let mut complete = true;
        for number in 1_usize.. {
            let mut url = api.clone();
            url.query_pairs_mut()
                .append_pair("per_page", "100")
                .append_pair("page", &number.to_string());
            let bytes = download(client, url, 4 * 1024 * 1024, "plugin releases").await?;
            let releases: Vec<Release> =
                serde_json::from_slice(&bytes).map_err(|_| "Invalid plugin release list")?;
            let last = releases.len() < 100;
            let mut groups = BTreeMap::<String, Vec<(Version, String)>>::new();
            for release in releases {
                let Some((id, version)) = release.plugin_version() else {
                    continue;
                };
                if found.get(id).is_none_or(|(current, _)| &version > current) {
                    groups
                        .entry(id.to_owned())
                        .or_default()
                        .push((version, release.tag_name));
                }
            }
            let mut jobs = stream::iter(groups)
                .map(|(id, mut versions)| async move {
                    versions.sort_unstable_by(|lhs, rhs| rhs.cmp(lhs));
                    let mut complete = true;
                    for (version, tag) in versions {
                        if let Some(entry) = release_entry(client, github, cdn, &tag).await {
                            return (id, Some((version, entry)), complete);
                        }
                        complete = false;
                    }
                    (id, None, complete)
                })
                .buffer_unordered(6);
            while let Some((id, entry, verified)) = jobs.next().await {
                complete &= verified;
                if let Some(entry) = entry {
                    found.insert(id, entry);
                }
            }
            if last {
                break;
            }
        }
        Ok::<_, String>(complete)
    };
    // Publish indexes as each plugin completes. A slow release must not erase the others.
    let complete = matches!(
        tokio::time::timeout(Duration::from_secs(12), collect).await,
        Ok(Ok(true))
    );
    (
        found.into_values().map(|(_, entry)| entry).collect(),
        complete,
    )
}

async fn release_entry(client: &Client, github: &Url, cdn: &[Url], tag: &str) -> Option<Entry> {
    let index = archive_url(github, Some(tag), "plugin-index.json").ok()?;
    let mirrors = cdn
        .iter()
        .filter_map(|base| archive_url(base, Some(tag), "plugin-index.json").ok());
    for url in mirrors.chain([index]) {
        let Ok(mut catalog) = Catalog::fetch(client, &url).await else {
            continue;
        };
        if catalog.release_tag.as_deref() != Some(tag) || catalog.plugins.len() != 1 {
            continue;
        }
        let mut entry = catalog.plugins.pop()?;
        if tag == format!("{}-v{}", entry.id, entry.version) {
            entry.desktop_release_tag = Some(tag.to_owned());
            return Some(entry);
        }
    }
    None
}

async fn portal_plugins(
    client: &Client,
    network: &work_downloads::NetworkSettings,
) -> Result<Vec<PortalPlugin>, String> {
    let root = network
        .url("RPI_PORTAL_URL")?
        .ok_or("Missing resource directory")?;
    let bundled = work_downloads::bundled_url("RPI_PORTAL_URL")?;
    if root != bundled
        && let Ok(plugins) = portal_plugins_from(client, root).await
    {
        return Ok(plugins);
    }
    portal_plugins_from(client, bundled).await
}

async fn portal_plugins_from(client: &Client, root: Url) -> Result<Vec<PortalPlugin>, String> {
    let endpoint = append_path(root.clone(), &["api", "packages"]);
    let mut plugins = Vec::new();
    for number in 1..=512_usize.div_ceil(PAGE_SIZE) {
        let mut url = endpoint.clone();
        url.query_pairs_mut()
            .append_pair("type", "plugin")
            .append_pair("perPage", &PAGE_SIZE.to_string())
            .append_pair("page", &number.to_string());
        let bytes = download(client, url, MAX_INDEX_BYTES, "official plugin portal").await?;
        let page: PortalPage =
            serde_json::from_slice(&bytes).map_err(|_| "Invalid plugin portal page")?;
        if page.meta.page != number
            || page.meta.per_page != PAGE_SIZE
            || page.items.len() > PAGE_SIZE
        {
            return Err("Invalid plugin portal pagination".into());
        }
        plugins.extend(page.items.into_iter().filter_map(|mut plugin| {
            if !plugin.official
                || plugin.kind != "plugin"
                || plugin.repository.trim_end_matches('/') != OFFICIAL_REPOSITORY
                || !is_plugin_id(&plugin.name)
                || Version::parse(&plugin.version).is_err()
            {
                return None;
            }
            let mut page = append_path(root.clone(), &["plugin.html"]);
            page.query_pairs_mut().append_pair("name", &plugin.name);
            plugin.page = Some(page);
            Some(plugin)
        }));
        if number * PAGE_SIZE >= page.meta.total {
            break;
        }
    }
    Ok(plugins)
}

fn merge_entries(catalog: &mut Catalog, releases: Vec<Entry>, portal: Vec<PortalPlugin>) {
    let mut indexed = BTreeMap::<String, Entry>::new();
    for entry in std::mem::take(&mut catalog.plugins)
        .into_iter()
        .chain(releases)
    {
        let key = canonical_plugin_id(&entry.id).to_owned();
        if indexed.get(&key).is_none_or(|previous| {
            Version::parse(&entry.version).ok() > Version::parse(&previous.version).ok()
        }) {
            indexed.insert(key, entry);
        }
    }
    let mut portal_only = BTreeMap::new();
    for plugin in portal {
        let key = canonical_plugin_id(&plugin.name).to_owned();
        if !indexed.contains_key(&key) {
            portal_only.entry(key).or_insert(plugin);
        }
    }
    catalog.plugins = indexed.into_values().collect();
    catalog.portal_plugins = portal_only.into_values().collect();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, version: &str, tag: Option<&str>) -> Entry {
        Entry {
            id: id.into(),
            version: version.into(),
            sha256: "a".repeat(64),
            size: 1024,
            desktop_release_tag: tag.map(str::to_owned),
        }
    }

    #[test]
    fn combines_stable_releases_and_portal_rows_without_duplicate_install_buttons() {
        let mut catalog = Catalog {
            schema_version: 1,
            release_tag: Some("v0.1.1".into()),
            plugins: vec![entry("pi-rust.review-workbench", "0.1.1", None)],
            portal_plugins: Vec::new(),
            desktop_partial: false,
        };
        let portal = ["agent-group-chat", "job-scheduler", "review-workbench"].map(|name| {
            serde_json::from_value(serde_json::json!({
                "name": name, "version": "0.3.0", "type": "plugin",
                "repository": OFFICIAL_REPOSITORY, "official": true
            }))
            .unwrap()
        });
        merge_entries(
            &mut catalog,
            vec![
                entry("agent-group-chat", "0.3.2", Some("agent-group-chat-v0.3.2")),
                entry("agent-group-chat", "0.3.1", Some("agent-group-chat-v0.3.1")),
            ],
            portal.into(),
        );
        let ids: Vec<_> = catalog
            .plugins
            .iter()
            .map(|entry| (entry.id.as_str(), entry.version.as_str()))
            .collect();
        assert_eq!(
            ids,
            [
                ("agent-group-chat", "0.3.2"),
                ("pi-rust.review-workbench", "0.1.1")
            ]
        );
        assert_eq!(catalog.portal_plugins.len(), 1);
        assert_eq!(catalog.portal_plugins[0].name, "job-scheduler");
        let root = Url::parse(
            "https://github.com/pi-rust/rpi-plugins/releases/latest/download/plugin-index.json",
        )
        .unwrap();
        assert_eq!(
            archive_url(
                &root,
                catalog.plugins[0].desktop_release_tag.as_deref(),
                "agent-group-chat-0.3.2.tar"
            )
            .unwrap()
            .path(),
            "/pi-rust/rpi-plugins/releases/download/agent-group-chat-v0.3.2/agent-group-chat-0.3.2.tar"
        );
    }

    #[tokio::test]
    async fn paginates_releases_and_keeps_verified_plugins_when_one_index_fails() {
        use serde_json::json;
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = Url::parse(&format!("http://{}/", listener.local_addr().unwrap())).unwrap();
        let api = base.join("api").unwrap();
        let github = base
            .join("releases/latest/download/plugin-index.json")
            .unwrap();
        let requests = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let log = requests.clone();
        let server = tokio::spawn(async move {
            let release = |tag: String| json!({"tag_name":tag,"draft":false,"prerelease":false,"assets":[{"name":"plugin-index.json"}]});
            loop {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut line = String::new();
                BufReader::new(&mut stream)
                    .read_line(&mut line)
                    .await
                    .unwrap();
                let path = line.split_whitespace().nth(1).unwrap();
                log.lock().unwrap().push(path.to_owned());
                let body = match path {
                    "/api?per_page=100&page=1" => json!((0..100).map(|n| release(format!("alpha-v1.0.{n}"))).collect::<Vec<_>>()),
                    "/api?per_page=100&page=2" => json!([release("beta-v2.0.0".into()), release("broken-v1.0.0".into())]),
                    "/releases/download/alpha-v1.0.99/plugin-index.json" |
                    "/releases/download/beta-v2.0.0/plugin-index.json" => {
                        let tag = path.split('/').nth(3).unwrap();
                        let (id, version) = tag.rsplit_once("-v").unwrap();
                        json!({"schemaVersion":1,"releaseTag":tag,"plugins":[{"id":id,"version":version,"size":512,"sha256":"a".repeat(64)}]})
                    }
                    _ => json!({}),
                }.to_string();
                stream.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).as_bytes()).await.unwrap();
            }
        });
        let client = Client::builder().no_proxy().build().unwrap();
        let (entries, complete) = release_indexes(&client, &github, &[], &api).await;
        server.abort();
        assert!(!complete);
        assert_eq!(requests.lock().unwrap().len(), 5);
        assert_eq!(
            entries
                .iter()
                .map(|e| (&*e.id, &*e.version))
                .collect::<Vec<_>>(),
            [("alpha", "1.0.99"), ("beta", "2.0.0")]
        );
    }

    #[test]
    fn release_discovery_excludes_previews_and_non_plugin_tags() {
        for (tag, draft, prerelease, expected) in [
            ("agent-group-chat-v0.3.2", false, false, true),
            ("job-scheduler-v0.2.2-preview", false, true, false),
            ("session-trace-v0.2.0", true, false, false),
            ("v0.1.1", false, false, false),
            ("some/path-v1.0.0", false, false, false),
        ] {
            let release = Release {
                tag_name: tag.into(),
                draft,
                prerelease,
                assets: vec![Asset {
                    name: "plugin-index.json".into(),
                }],
            };
            assert_eq!(release.plugin_version().is_some(), expected, "{tag}");
        }
    }
}
