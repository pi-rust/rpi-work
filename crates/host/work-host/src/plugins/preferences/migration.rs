//! Allowlisted, offline preference exchange. Archive identities are comparison
//! data only. Never pass an imported row to installation or authorization APIs.
use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use work_plugin_api::{canonical_plugin_id, is_digest, is_plugin_id};

use super::{
    Preferences, UpdatePolicy,
    layout::{Entry, Layout, MAX_ENTRIES},
    market::MAX_MARKET_IDS,
};
use crate::plugins::Store;

// File schema limits are independent of how many plugins can be installed locally.
const FORMAT: &str = "workrpi.plugin-preferences.v1";
const MAX_VERSION_BYTES: usize = 64;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Migration {
    format: String,
    plugins: Vec<Plugin>,
    layout: Vec<Entry>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Plugin {
    id: String,
    // Explicit null represents a favorite or policy without an installed archive.
    #[serde(deserialize_with = "Deserialize::deserialize")]
    archive: Option<Identity>,
    favorite: bool,
    policy: UpdatePolicy,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Identity {
    version: String,
    sha256: String,
}

/// An immutable review tied to both local revisions and the validated input.
#[derive(Clone, Debug)]
pub struct MigrationReview {
    revision: u64,
    registration: u64,
    host: String,
    file: Migration,
    items: Vec<MigrationItem>,
}

impl MigrationReview {
    /// Present all rows, including skipped and pending plugins, before confirmation.
    #[must_use]
    pub fn items(&self) -> &[MigrationItem] {
        &self.items
    }
}

/// Proposed values and effective differences for one plugin.
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "Independent flags in a read-only display row"
)]
pub struct MigrationItem {
    /// Plugin ID in the file.
    pub id: String,
    /// Claimed version, absent for an uninstalled favorite or policy.
    pub version: Option<String>,
    /// Claimed digest, never a download or trust decision.
    pub sha256: Option<String>,
    /// False means pending installation. No preferences will be applied.
    pub installed: bool,
    /// Exact manifest ID, version and digest match on this device.
    pub exact: bool,
    /// Requested favorite state.
    pub favorite: bool,
    /// Requested policy. Pinning refers to this device's installed version.
    pub policy: UpdatePolicy,
    /// Whether confirmation will change the favorite state.
    pub favorite_changed: bool,
    /// Whether confirmation will change the policy.
    pub policy_changed: bool,
    /// Number of changed layout entries eligible for import.
    pub layout_changes: usize,
    /// Number of entries ignored due to missing or incompatible targets.
    pub layout_skipped: usize,
}

impl Migration {
    fn valid(&self) -> bool {
        if self.format != FORMAT
            || self.plugins.is_empty()
            || self.plugins.len() > MAX_MARKET_IDS
            || self.layout.len() > MAX_ENTRIES
        {
            return false;
        }
        let mut ids = BTreeSet::new();
        let mut archives = BTreeSet::new();
        for plugin in &self.plugins {
            if !is_plugin_id(&plugin.id) || !ids.insert(canonical_plugin_id(&plugin.id)) {
                return false;
            }
            if let Some(identity) = &plugin.archive {
                if !is_digest(&identity.sha256)
                    || identity.version.len() > MAX_VERSION_BYTES
                    || semver::Version::parse(&identity.version).is_err()
                {
                    return false;
                }
                archives.insert(plugin.id.as_str());
            } else if !plugin.favorite && plugin.policy == UpdatePolicy::Manual {
                return false;
            }
        }
        let mut keys = BTreeSet::new();
        self.layout.iter().all(|entry| {
            let (plugin, id) = entry.key();
            archives.contains(plugin)
                && keys.insert((plugin, id))
                && entry.valid_order()
                && (entry.target().is_none() || (is_plugin_id(id) && !id.contains('.')))
        })
    }

    fn diff(
        &self,
        prefs: &Preferences,
        store: &Store,
        host: &str,
    ) -> Option<(Vec<MigrationItem>, Vec<Entry>)> {
        let mut items = BTreeMap::new();
        let mut compatible = BTreeSet::new();
        let mut market = prefs.market.clone();
        for plugin in &self.plugins {
            let id = &plugin.id;
            let local = store
                .records()
                .iter()
                .find(|r| canonical_plugin_id(&r.manifest.id) == canonical_plugin_id(id));
            let installed = local.is_some();
            let exact = local.zip(plugin.archive.as_ref()).is_some_and(|(r, a)| {
                r.manifest.id == *id && r.sha256 == a.sha256 && r.manifest.version == a.version
            });
            if exact && local.is_some_and(|r| r.enabled && r.manifest.validate(host).is_ok()) {
                compatible.insert(id.as_str());
            }
            if installed {
                market.favorite(id, plugin.favorite);
                market.policy(id, plugin.policy);
            }
            items.insert(
                id.as_str(),
                MigrationItem {
                    id: id.clone(),
                    version: plugin.archive.as_ref().map(|a| a.version.clone()),
                    sha256: plugin.archive.as_ref().map(|a| a.sha256.clone()),
                    installed,
                    exact,
                    favorite: plugin.favorite,
                    policy: plugin.policy,
                    favorite_changed: installed && prefs.is_favorite(id) != plugin.favorite,
                    policy_changed: installed && prefs.update_policy(id) != plugin.policy,
                    layout_changes: 0,
                    layout_skipped: 0,
                },
            );
        }
        if !market.valid() {
            return None;
        }
        let Layout::Device { entries } = Layout::capture(prefs, store, host);
        let current: BTreeMap<_, _> = entries.iter().map(|entry| (entry.key(), entry)).collect();
        let mut changes = Vec::new();
        for entry in &self.layout {
            let item = items.get_mut(entry.key().0)?;
            if !compatible.contains(entry.key().0) {
                item.layout_skipped += 1;
                continue;
            }
            // On an exact, enabled archive an unknown target is malformed.
            let existing = *current.get(&entry.key())?;
            if existing.target() != entry.target() {
                return None;
            }
            if existing != entry {
                item.layout_changes += 1;
                changes.push(entry.clone());
            }
        }
        Some((items.into_values().collect(), changes))
    }
}

impl Preferences {
    /// Hard JSON file limit. Read at most this many bytes plus one to detect overflow.
    pub const MAX_MIGRATION_BYTES: usize = Self::MAX_LAYOUT_BYTES;

    /// Export installed archive identities, favorites, policies and compatible UI
    /// layout. Excludes all plugin fields, grants, presets and device choices.
    #[must_use]
    pub fn export_migration(&self, store: &Store, host: &str) -> Option<Vec<u8>> {
        let mut ids = self.market.ids();
        let mut plugins = Vec::new();
        let row = |id: &str, archive| Plugin {
            id: id.to_owned(),
            archive,
            favorite: self.is_favorite(id),
            policy: self.update_policy(id),
        };
        for record in store.records() {
            let id = &record.manifest.id;
            ids.remove(canonical_plugin_id(id));
            plugins.push(row(
                id,
                Some(Identity {
                    version: record.manifest.version.clone(),
                    sha256: record.sha256.clone(),
                }),
            ));
        }
        plugins.extend(ids.into_iter().map(|id| row(id, None)));
        let Layout::Device { entries } = Layout::capture(self, store, host);
        let file = Migration {
            format: FORMAT.into(),
            plugins,
            layout: entries,
        };
        if !file.valid() {
            return None;
        }
        serde_json::to_vec(&file)
            .ok()
            .filter(|bytes| bytes.len() <= Self::MAX_MIGRATION_BYTES)
    }

    /// Validate the entire file without changing local state. Unknown plugins
    /// stay pending and only exact, enabled, compatible UI targets can change.
    #[must_use]
    pub fn preview_migration(
        &self,
        bytes: &[u8],
        store: &Store,
        host: &str,
    ) -> Option<MigrationReview> {
        if bytes.len() > Self::MAX_MIGRATION_BYTES {
            return None;
        }
        let file: Migration = serde_json::from_slice(bytes).ok()?;
        if !file.valid() {
            return None;
        }
        let (items, _) = file.diff(self, store, host)?;
        Some(MigrationReview {
            revision: self.revision,
            registration: store.revision,
            host: host.into(),
            file,
            items,
        })
    }

    /// Call only on explicit confirmation of this review. Recheck under both
    /// locks. Stale or empty changes return `None`. Only preferences are written.
    pub fn apply_migration(review: &MigrationReview) -> Result<Option<Self>, String> {
        Self::with_registry(review.revision, review.registration, |prefs, store| {
            prefs.merge_migration(review, store)
        })
    }

    fn merge_migration(&mut self, review: &MigrationReview, store: &Store) -> bool {
        let Some((items, layout)) = review.file.diff(self, store, &review.host) else {
            return false;
        };
        if items != review.items {
            return false;
        }
        let mut changed = !layout.is_empty();
        for item in items {
            if item.favorite_changed {
                self.market.favorite(&item.id, item.favorite);
                changed = true;
            }
            if item.policy_changed {
                self.market.policy(&item.id, item.policy);
                changed = true;
            }
        }
        self.apply_entries(layout);
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::preferences::{
        MarketChange, MarketSource, PREFERENCES_FILE, layout::VISIBILITY,
    };
    use serde_json::{Value, json};
    use std::path::Path;

    const HOST: &str = "0.2.0";
    const ID: &str = "review-workbench";

    fn registry(id: &str, enabled: bool) -> Store {
        serde_json::from_value(json!({"revision": 5, "records": [{
            "manifest": {"schemaVersion":2, "id":id, "version":"1.0.0", "name":"Example",
                "engines":{"work":"*"}, "contributions":[{"type":"ui", "id":"card", "title":"Card", "slot":"home.cards"}]},
            "source":"local:device-specific", "enabled":enabled, "sha256":"a".repeat(64)
        }]})).unwrap()
    }

    fn exported() -> Vec<u8> {
        let dir = tempfile::tempdir().unwrap();
        let mut prefs = Preferences::set_market_at(
            dir.path(),
            0,
            MarketChange::Source(MarketSource::Https("https://example.org/private".into())),
        )
        .unwrap()
        .unwrap();
        prefs.market.favorite(ID, true);
        prefs.market.policy(ID, UpdatePolicy::Pinned);
        prefs.market.favorite("pending", true);
        prefs.market.policy("pending", UpdatePolicy::CheckOnly);
        prefs.contribution_mut(ID, VISIBILITY).hidden = true;
        let card = prefs.contribution_mut(ID, "card");
        card.hidden = true;
        card.pinned = true;
        card.order = Some(-5);
        card.values.insert("token".into(), json!("device-only"));
        prefs.export_migration(&registry(ID, true), HOST).unwrap()
    }

    fn apply(root: &Path, store: &Store, review: &MigrationReview) -> Option<Preferences> {
        Preferences::edit_layout_at(
            root,
            review.revision,
            review.registration,
            store,
            |prefs, store| prefs.merge_migration(review, store),
        )
        .unwrap()
    }

    #[test]
    fn review_and_confirm_only_safe_changes_under_both_revision_guards() {
        let bytes = exported();
        let text = std::str::from_utf8(&bytes).unwrap();
        for excluded in [
            "token",
            "device-only",
            "values",
            "enabled",
            "source",
            "device-specific",
            "example.org",
            "grants",
            "preview",
            "safe_mode",
            "revision",
        ] {
            assert!(!text.contains(excluded));
        }
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let store = registry(ID, true);
        let prefs = Preferences::default();
        let review = prefs.preview_migration(&bytes, &store, HOST).unwrap();
        let item = review.items().iter().find(|item| item.id == ID).unwrap();
        assert!(item.installed && item.exact && item.favorite_changed && item.policy_changed);
        assert_eq!(item.layout_changes, 2);
        assert_eq!(item.version.as_deref(), Some("1.0.0"));
        assert_eq!(item.sha256, Some("a".repeat(64)));
        let pending = review
            .items()
            .iter()
            .find(|item| item.id == "pending")
            .unwrap();
        assert!(!pending.installed && !pending.favorite_changed && !pending.policy_changed);
        assert!(!root.join(PREFERENCES_FILE).exists());
        let mut newer = store.clone();
        newer.revision += 1;
        assert!(apply(root, &newer, &review).is_none());
        assert!(apply(root, &registry("other", true), &review).is_none());
        assert!(!root.join(PREFERENCES_FILE).exists());
        Preferences::set_market_at(root, 0, MarketChange::SafeMode(true))
            .unwrap()
            .unwrap();
        assert!(apply(root, &store, &review).is_none());
        Preferences::set_market_at(root, 1, MarketChange::Preview(true))
            .unwrap()
            .unwrap();
        let prefs = Preferences::update_at(root, ID, "card", |card| {
            card.values.insert("field".into(), json!("local"));
        })
        .unwrap();
        let review = prefs.preview_migration(&bytes, &store, HOST).unwrap();
        assert!(apply(root, &store, &review).is_some());
        assert!(apply(root, &store, &review).is_none());
        let saved = Preferences::load_at(root).unwrap();
        assert_eq!(saved.revision(), prefs.revision() + 1);
        assert!(saved.preview() && saved.safe_mode());
        assert_eq!(saved.market_source(), &MarketSource::Official);
        assert_eq!(saved.value(ID, "card", "field"), Some(&json!("local")));
        assert!(saved.is_favorite(ID) && !saved.is_favorite("pending"));
        assert_eq!(saved.update_policy(ID), UpdatePolicy::Pinned);
        assert_eq!(saved.update_policy("pending"), UpdatePolicy::Manual);
        assert!(
            saved.is_hidden(ID, VISIBILITY)
                && saved.is_hidden(ID, "card")
                && saved.is_pinned(ID, "card")
        );
        assert_eq!(saved.order(ID, "card"), Some(-5));
        let unchanged = saved.preview_migration(&bytes, &store, HOST).unwrap();
        assert!(apply(root, &store, &unchanged).is_none());
    }

    #[test]
    fn pending_disabled_and_replaced_archives_never_receive_layout() {
        let bytes = exported();
        let mut changed: Value = serde_json::from_slice(&bytes).unwrap();
        changed["plugins"][0]["archive"]["sha256"] = json!("b".repeat(64));
        for (store, file) in [
            (registry("other", true), bytes.clone()),
            (registry(ID, false), bytes),
            (registry(ID, true), serde_json::to_vec(&changed).unwrap()),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let review = Preferences::default()
                .preview_migration(&file, &store, HOST)
                .unwrap();
            let item = review.items().iter().find(|item| item.id == ID).unwrap();
            assert_eq!((item.layout_changes, item.layout_skipped), (0, 2));
            assert_eq!(apply(dir.path(), &store, &review).is_some(), item.installed);
            let saved = Preferences::load_at(dir.path()).unwrap();
            assert!(saved.plugins.is_empty());
            assert_eq!(saved.is_favorite(ID), item.installed);
        }
    }

    #[test]
    fn reject_ambiguous_malformed_oversized_and_privileged_inputs_before_review() {
        let prefs = Preferences::default();
        let store = registry(ID, true);
        let mut bytes = exported();
        let file: Value = serde_json::from_slice(&bytes).unwrap();
        let reject = |bad: &Value| {
            assert!(
                prefs
                    .preview_migration(&serde_json::to_vec(bad).unwrap(), &store, HOST)
                    .is_none()
            );
        };
        bytes.resize(Preferences::MAX_MIGRATION_BYTES, b' ');
        assert!(prefs.preview_migration(&bytes, &store, HOST).is_some());
        bytes.push(b' ');
        assert!(prefs.preview_migration(&bytes, &store, HOST).is_none());
        for field in [
            "source",
            "preview",
            "safe_mode",
            "grants",
            "enabled",
            "install",
            "values",
        ] {
            for path in ["", "/plugins/0", "/plugins/0/archive", "/layout/1"] {
                let mut bad = file.clone();
                bad.pointer_mut(path).unwrap()[field] = json!(true);
                reject(&bad);
            }
        }
        for (path, value) in [
            ("/format", json!("future")),
            ("/plugins/0/id", json!("../unsafe")),
            ("/plugins/1/id", json!("pi-rust.review-workbench")),
            ("/plugins/0/archive/version", json!("latest")),
            ("/plugins/0/archive/sha256", json!("z".repeat(64))),
            ("/plugins/0/policy", json!("autoInstall")),
            ("/layout/1/id", json!("@ui")),
            ("/layout/1/id", json!("nonexistent")),
            ("/layout/1/slot", json!("sidebar.entries")),
            ("/layout/1/plugin", json!("pending")),
            ("/layout/1", file["layout"][0].clone()),
            ("/layout/1/order", json!(2_147_483_648_i64)),
        ] {
            let mut bad = file.clone();
            *bad.pointer_mut(path).unwrap() = value;
            reject(&bad);
        }
        let mut bad = file;
        bad["plugins"] = Value::Array((0..=MAX_MARKET_IDS).map(|index| {
            json!({"id":format!("id-{index}"),"archive":null,"favorite":true,"policy":"manual"})
        }).collect());
        bad["layout"] = json!([]);
        reject(&bad);
    }
}
