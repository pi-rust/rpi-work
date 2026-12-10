//! Desktop discovery combines the public portal with verified release indexes.

use std::collections::BTreeMap;

use futures_util::{StreamExt, stream};
use work_plugin_api::canonical_plugin_id;

use super::*;

const RELEASES: &str = "https://api.github.com/repos/pi-rust/rpi-plugins/releases?per_page=100";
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
    fn plugin_tag(&self) -> Option<&str> {
        let (id, version) = self.tag_name.rsplit_once("-v")?;
        (!self.draft
            && !self.prerelease
            && is_plugin_id(id)
            && stable_version(version)
            && self
                .assets
                .iter()
                .any(|asset| asset.name == "plugin-index.json"))
        .then_some(self.tag_name.as_str())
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
    let cdn = source(Some("cdn"), None).ok();
    let github = source(Some("github"), None)?;
    let release_api = Url::parse(RELEASES).expect("official GitHub API URL");
    let (legacy, releases, portal) = tokio::join!(
        fetch_preferred_index(client, cdn, github.clone()),
        tokio::time::timeout(
            Duration::from_secs(12),
            release_indexes(client, &github, release_api)
        ),
        tokio::time::timeout(Duration::from_secs(12), portal_plugins(client)),
    );
    let releases = releases.ok().and_then(Result::ok);
    let portal = portal.ok().and_then(Result::ok);
    let partial = legacy.is_err() || releases.is_none() || portal.is_none();
    let releases = releases.unwrap_or_default();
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

async fn release_indexes(client: &Client, github: &Url, api: Url) -> Result<Vec<Entry>, String> {
    let bytes = download(client, api, 4 * 1024 * 1024, "plugin releases").await?;
    let releases: Vec<Release> =
        serde_json::from_slice(&bytes).map_err(|_| "Invalid plugin release list")?;
    // Releases are newest first. A successfully validated index is still pinned to
    // its own tag rather than the legacy `latest` alias shared by other entries.
    let indexes = stream::iter(releases.iter().filter_map(Release::plugin_tag))
        .map(|tag| async move {
            let index = archive_url(github, Some(tag), "plugin-index.json").ok()?;
            let mut catalog = Catalog::fetch(client, &index).await.ok()?;
            if catalog.release_tag.as_deref() != Some(tag) {
                return None;
            }
            let [entry] = catalog.plugins.as_mut_slice() else {
                return None;
            };
            if tag != format!("{}-v{}", entry.id, entry.version) {
                return None;
            }
            entry.desktop_release_tag = Some(tag.to_owned());
            catalog.plugins.pop()
        })
        .buffered(6)
        .filter_map(std::future::ready)
        .collect()
        .await;
    Ok(indexes)
}

async fn portal_plugins(client: &Client) -> Result<Vec<PortalPlugin>, String> {
    let root = required_url("RPI_PORTAL_URL")?;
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
            assert_eq!(release.plugin_tag().is_some(), expected, "{tag}");
        }
    }
}
