//! Portable device layout. The wire type deliberately has no field values, grants or paths.
use super::{Preferences, open_lock, settings_directory};
use crate::plugins::Store;
use fs2::FileExt;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};
use work_plugin_api::{Contribution, UiScope, UiSlot};

pub(super) const MAX_ENTRIES: usize = 2048;
// Reserved by the desktop catalog for whole-plugin visibility, never a UI contribution ID.
pub(super) const VISIBILITY: &str = "@ui";

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "format", deny_unknown_fields)]
pub(super) enum Layout {
    #[serde(rename = "workrpi.device-layout.v1")]
    Device { entries: Vec<Entry> },
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(super) enum Entry {
    Plugin {
        plugin: String,
        hidden: bool,
    },
    Ui {
        plugin: String,
        id: String,
        slot: UiSlot,
        scope: UiScope,
        hidden: bool,
        pinned: bool,
        // Require an explicit null when the manifest order should be restored.
        #[serde(deserialize_with = "Deserialize::deserialize")]
        order: Option<i32>,
    },
}

impl Entry {
    pub(super) fn target(&self) -> Option<(UiSlot, UiScope)> {
        match self {
            Self::Plugin { .. } => None,
            Self::Ui { slot, scope, .. } => Some((*slot, *scope)),
        }
    }

    pub(super) fn valid_order(&self) -> bool {
        match self {
            Self::Ui {
                slot: UiSlot::NestedComponents,
                pinned,
                order,
                ..
            } => !pinned && order.is_none(),
            _ => true,
        }
    }

    pub(super) fn key(&self) -> (&str, &str) {
        match self {
            Self::Plugin { plugin, .. } => (plugin, VISIBILITY),
            Self::Ui { plugin, id, .. } => (plugin, id),
        }
    }
}

type Targets<'a> = BTreeMap<(&'a str, &'a str), Option<(UiSlot, UiScope)>>;

fn targets<'a>(store: &'a Store, host: &str) -> Targets<'a> {
    let mut targets = BTreeMap::new();
    for record in store.records() {
        let manifest = &record.manifest;
        if !record.enabled || manifest.validate(host).is_err() {
            continue;
        }
        let plugin = manifest.id.as_str();
        let mut visible = manifest.navigation_icons.is_some();
        for item in &manifest.contributions {
            if let Contribution::Ui {
                id, slot, scope, ..
            } = item
            {
                targets.insert((plugin, id.as_str()), Some((*slot, *scope)));
                visible = true;
            }
        }
        if visible {
            targets.insert((plugin, VISIBILITY), None);
        }
    }
    targets
}

impl Layout {
    pub(super) fn capture(prefs: &Preferences, store: &Store, host: &str) -> Self {
        let entries = targets(store, host)
            .into_iter()
            .map(|((plugin, id), target)| {
                let hidden = prefs.is_hidden(plugin, id);
                match target {
                    None => Entry::Plugin {
                        plugin: plugin.into(),
                        hidden,
                    },
                    Some((slot, scope)) => {
                        let sortable = slot != UiSlot::NestedComponents;
                        Entry::Ui {
                            plugin: plugin.into(),
                            id: id.into(),
                            slot,
                            scope,
                            hidden,
                            pinned: sortable && prefs.is_pinned(plugin, id),
                            order: if sortable {
                                prefs.order(plugin, id)
                            } else {
                                None
                            },
                        }
                    }
                }
            })
            .collect();
        Self::Device { entries }
    }

    fn encode(&self) -> Option<Vec<u8>> {
        let Self::Device { entries } = self;
        if entries.is_empty() || entries.len() > MAX_ENTRIES {
            return None;
        }
        serde_json::to_vec(self)
            .ok()
            .filter(|b| b.len() <= Preferences::MAX_LAYOUT_BYTES)
    }

    fn checked(bytes: &[u8], store: &Store, host: &str) -> Option<Vec<Entry>> {
        if bytes.len() > Preferences::MAX_LAYOUT_BYTES {
            return None;
        }
        let Self::Device { entries } = serde_json::from_slice(bytes).ok()?;
        if entries.is_empty() || entries.len() > MAX_ENTRIES {
            return None;
        }
        // Exact manifest IDs, never catalog aliases. Removing each key rejects duplicates.
        let mut allowed = targets(store, host);
        for entry in &entries {
            let target = allowed.remove(&entry.key())?;
            if entry.target() != target || !entry.valid_order() {
                return None;
            }
        }
        Some(entries)
    }
}

impl Preferences {
    /// Upper bound for saved device layouts in the shared preferences file.
    pub const MAX_LAYOUT_PRESETS: usize = 16;
    /// Unicode scalar limit for one device-local preset name.
    pub const MAX_LAYOUT_NAME_CHARS: usize = 48;
    /// File picker read limit. The parser independently enforces this bound.
    pub const MAX_LAYOUT_BYTES: usize = 256 * 1024;

    /// Export only enabled, compatible UI entries and whole-plugin visibility.
    #[must_use]
    pub fn export_layout(&self, store: &Store, host: &str) -> Option<Vec<u8>> {
        Layout::capture(self, store, host).encode()
    }

    /// Validate before confirmation and return plugin IDs, entry count and hidden count.
    #[must_use]
    pub fn preview_layout(
        bytes: &[u8],
        store: &Store,
        host: &str,
    ) -> Option<(Vec<String>, usize, usize)> {
        let entries = Layout::checked(bytes, store, host)?;
        let plugins = entries.iter().map(|e| e.key().0).collect::<BTreeSet<_>>();
        let hidden = entries
            .iter()
            .filter(|e| match e {
                Entry::Plugin { hidden, .. } | Entry::Ui { hidden, .. } => *hidden,
            })
            .count();
        Some((
            plugins.into_iter().map(str::to_owned).collect(),
            entries.len(),
            hidden,
        ))
    }

    /// User-visible names on this device. Names never enter an exported layout.
    pub fn layout_presets(&self) -> impl Iterator<Item = &str> {
        self.layout_presets
            .keys()
            .map(String::as_str)
            .filter(|name| Self::valid_layout_name(name))
    }

    /// Obtain an immutable preset for the same review and validation as a file.
    #[must_use]
    pub fn layout_preset(&self, name: &str) -> Option<Vec<u8>> {
        self.layout_presets.get(name)?.encode()
    }

    /// Device preset names accept letters, numbers, spaces and common separators.
    #[must_use]
    pub fn valid_layout_name(name: &str) -> bool {
        !name.is_empty()
            && name.trim() == name
            && name.chars().count() <= Self::MAX_LAYOUT_NAME_CHARS
            && name
                .chars()
                .all(|ch| ch.is_alphanumeric() || matches!(ch, ' ' | '-' | '_' | '.'))
    }

    /// Create a named snapshot without replacing an existing preset. Stale revisions return `None`.
    pub fn save_layout_preset(
        revision: u64,
        registration: u64,
        host: &str,
        name: &str,
    ) -> Result<Option<Self>, String> {
        Self::with_registry(revision, registration, |prefs, store| {
            prefs.insert_preset(name, store, host)
        })
    }

    fn insert_preset(&mut self, name: &str, store: &Store, host: &str) -> bool {
        if !Self::valid_layout_name(name)
            || self.layout_presets.len() >= Self::MAX_LAYOUT_PRESETS
            || self.layout_presets.contains_key(name)
        {
            return false;
        }
        let layout = Layout::capture(self, store, host);
        if layout.encode().is_none() {
            return false;
        }
        self.layout_presets.insert(name.to_owned(), layout);
        true
    }

    /// Remove one named snapshot without altering the active layout.
    pub fn delete_layout_preset(revision: u64, name: &str) -> Result<Option<Self>, String> {
        Self::delete_preset_at(&settings_directory()?, revision, name)
    }

    fn delete_preset_at(
        directory: &Path,
        revision: u64,
        name: &str,
    ) -> Result<Option<Self>, String> {
        Self::edit_at(directory, |prefs| {
            prefs.revision == revision && prefs.layout_presets.remove(name).is_some()
        })
    }

    /// Apply exactly the reviewed bytes. Missing entries and all field values stay untouched.
    pub fn apply_layout(
        revision: u64,
        registration: u64,
        host: &str,
        bytes: &[u8],
    ) -> Result<Option<Self>, String> {
        Self::with_registry(revision, registration, |prefs, store| {
            prefs.merge_layout(bytes, store, host)
        })
    }

    fn merge_layout(&mut self, bytes: &[u8], store: &Store, host: &str) -> bool {
        let Some(entries) = Layout::checked(bytes, store, host) else {
            return false;
        };
        self.apply_entries(entries);
        true
    }

    pub(super) fn apply_entries(&mut self, entries: Vec<Entry>) {
        for entry in entries {
            let (plugin, id) = entry.key();
            let item = self.contribution_mut(plugin, id);
            match entry {
                Entry::Plugin { hidden, .. } => item.hidden = hidden,
                Entry::Ui {
                    hidden,
                    pinned,
                    order,
                    ..
                } => {
                    item.hidden = hidden;
                    item.pinned = pinned;
                    item.order = order;
                }
            }
        }
    }

    pub(super) fn with_registry(
        revision: u64,
        registration: u64,
        edit: impl FnOnce(&mut Self, &Store) -> bool,
    ) -> Result<Option<Self>, String> {
        let directory = settings_directory()?;
        // Same registration guard as Store::admit_data_copy, held through atomic preference replacement.
        let lock = open_lock(&directory.join("gpui-plugin-archives.lock"))?;
        FileExt::try_lock_shared(&lock).map_err(|_| "Plugin registry unavailable")?;
        let store = Store::load()?;
        Self::edit_layout_at(&directory, revision, registration, &store, edit)
    }

    pub(super) fn edit_layout_at(
        directory: &Path,
        revision: u64,
        registration: u64,
        store: &Store,
        edit: impl FnOnce(&mut Self, &Store) -> bool,
    ) -> Result<Option<Self>, String> {
        Self::edit_at(directory, |prefs| {
            prefs.revision == revision && store.revision == registration && edit(prefs, store)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    const HOST: &str = "0.2.0";
    const ID: &str = "review-workbench";

    fn store() -> Store {
        let record = |plugin, id, enabled| {
            json!({
                "manifest": {"schemaVersion":2, "id":plugin, "version":"1.0.0", "name":"Example",
                    "engines":{"work":"*"}, "contributions":[{"type":"ui", "id":id, "title":"Card", "slot":"home.cards"}]},
                "enabled":enabled, "sha256":"a".repeat(64)
            })
        };
        serde_json::from_value(json!({"revision":5,"records":[record(ID,"card",true),record("second","other",true),record("disabled","card",false)]})).unwrap()
    }

    #[test]
    fn presets_and_import_are_revision_guarded_and_keep_field_values_local() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let store = store();
        let prefs = Preferences::update_at(root, ID, "card", |item| {
            item.hidden = true;
            item.pinned = true;
            item.order = Some(i32::MIN);
            item.values.insert("token".into(), json!("unexportable"));
        })
        .unwrap();
        let bytes = prefs.export_layout(&store, HOST).unwrap();
        assert_eq!(
            Preferences::preview_layout(&bytes, &store, HOST),
            Some((vec![ID.to_owned(), "second".to_owned()], 4, 1))
        );
        let text = std::str::from_utf8(&bytes).unwrap();
        for excluded in [
            "unexportable",
            "token",
            "disabled",
            "values",
            "revision",
            "sha256",
        ] {
            assert!(!text.contains(excluded));
        }
        let save = |revision, registration, name: &str| {
            Preferences::edit_layout_at(root, revision, registration, &store, |prefs, store| {
                prefs.insert_preset(name, store, HOST)
            })
            .unwrap()
        };
        assert!(save(0, 5, "old").is_none());
        assert!(save(1, 4, "old").is_none());
        let first = save(1, 5, "工作").unwrap();
        assert!(save(2, 5, "工作").is_none());
        assert_eq!(first.layout_preset("工作").unwrap(), bytes);
        Preferences::update_at(root, ID, "card", |item| {
            item.reset_layout();
            item.values.insert("token".into(), json!("changed"));
        })
        .unwrap();
        let second = save(3, 5, "Default").unwrap();
        assert_eq!(
            second.layout_presets().collect::<Vec<_>>(),
            ["Default", "工作"]
        );
        assert_ne!(second.layout_preset("Default").unwrap(), bytes);
        let apply = |revision, registration| {
            Preferences::edit_layout_at(root, revision, registration, &store, |prefs, store| {
                prefs.merge_layout(&bytes, store, HOST)
            })
            .unwrap()
        };
        assert!(apply(3, 5).is_none());
        assert!(apply(4, 6).is_none());
        assert!(apply(4, 5).is_some());
        let restored = Preferences::load_at(root).unwrap();
        assert_eq!(restored.revision(), 5);
        assert!(restored.is_hidden(ID, "card") && restored.is_pinned(ID, "card"));
        assert_eq!(restored.order(ID, "card"), Some(i32::MIN));
        assert_eq!(restored.value(ID, "card", "token"), Some(&json!("changed")));
        assert_eq!(restored.layout_presets().count(), 2);
        assert!(
            Preferences::delete_preset_at(root, 4, "工作")
                .unwrap()
                .is_none()
        );
        let after = Preferences::delete_preset_at(root, 5, "工作")
            .unwrap()
            .unwrap();
        assert_eq!(after.layout_presets().collect::<Vec<_>>(), ["Default"]);
        assert_eq!(after.export_layout(&store, HOST).unwrap(), bytes);
    }

    #[test]
    fn reject_invalid_or_misbound_entries_without_partial_writes() {
        let store = store();
        let mut prefs = Preferences::default();
        let bytes = prefs.export_layout(&store, HOST).unwrap();
        let layout: Value = serde_json::from_slice(&bytes).unwrap();
        let mut oversized = bytes;
        oversized.resize(Preferences::MAX_LAYOUT_BYTES, b' ');
        assert!(Preferences::preview_layout(&oversized, &store, HOST).is_some());
        oversized.push(b' ');
        assert!(Preferences::preview_layout(&oversized, &store, HOST).is_none());
        for (key, bad) in [
            ("id", json!("other")),
            ("plugin", json!("disabled")),
            ("plugin", json!("pi-rust.review-workbench")),
            ("id", json!("@ui")),
            ("slot", json!("sidebar.entries")),
            ("scope", json!("session")),
            ("order", json!(2_147_483_648_i64)),
            ("hidden", json!(1)),
            ("values", json!({})),
        ] {
            let mut invalid = layout.clone();
            invalid["entries"][0]["hidden"] = json!(true);
            invalid["entries"][1][key] = bad;
            assert!(!prefs.merge_layout(&serde_json::to_vec(&invalid).unwrap(), &store, HOST));
            assert!(!prefs.is_hidden(ID, VISIBILITY));
        }
        let mut invalid = layout.clone();
        invalid["entries"][1] = layout["entries"][0].clone();
        assert!(!prefs.merge_layout(&serde_json::to_vec(&invalid).unwrap(), &store, HOST));
        for (key, value) in [
            ("format", json!("future")),
            ("entries", json!([])),
            ("grants", json!([])),
        ] {
            let mut invalid = layout.clone();
            invalid[key] = value;
            assert!(!prefs.merge_layout(&serde_json::to_vec(&invalid).unwrap(), &store, HOST));
        }
        assert!(prefs.plugins.is_empty());
    }

    #[test]
    fn partial_layout_changes_only_listed_switches() {
        let store = store();
        let mut prefs = Preferences::default();
        prefs.contribution_mut(ID, "card").pinned = true;
        prefs.contribution_mut("second", "other").order = Some(7);
        let bytes = prefs.export_layout(&store, HOST).unwrap();
        let mut layout: Value = serde_json::from_slice(&bytes).unwrap();
        layout["entries"].as_array_mut().unwrap().truncate(1);
        layout["entries"][0]["hidden"] = json!(true);
        assert!(prefs.merge_layout(&serde_json::to_vec(&layout).unwrap(), &store, HOST));
        assert!(prefs.is_hidden(ID, VISIBILITY));
        assert!(prefs.is_pinned(ID, "card"));
        assert_eq!(prefs.order("second", "other"), Some(7));
        layout["entries"][0]["pinned"] = json!(true);
        assert!(!prefs.merge_layout(&serde_json::to_vec(&layout).unwrap(), &store, HOST));
    }

    #[test]
    fn bound_preset_names_and_storage() {
        let store = store();
        let mut prefs = Preferences::default();
        for name in [
            "",
            " ",
            " a",
            "a/b",
            "a\nb",
            "a\u{202e}b",
            &"a".repeat(Preferences::MAX_LAYOUT_NAME_CHARS + 1),
        ] {
            assert!(!prefs.insert_preset(name, &store, HOST));
        }
        for index in 0..Preferences::MAX_LAYOUT_PRESETS {
            assert!(prefs.insert_preset(&format!("layout {index}"), &store, HOST));
        }
        assert!(!prefs.insert_preset("overflow", &store, HOST));
    }
}
