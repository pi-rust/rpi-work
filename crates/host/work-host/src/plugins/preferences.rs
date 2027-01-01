//! Local device preferences for archive plugin contributions.
use std::{collections::BTreeMap, fs::File, io::ErrorKind, path::Path};

use fs2::FileExt;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use work_plugin_api::canonical_plugin_id;

use super::{open_lock, settings_directory, write_settings};

mod layout;
mod market;
mod migration;
mod shortcut;

pub use market::{MarketChange, MarketSource, UpdatePolicy};
pub use migration::{MigrationItem, MigrationReview};

const PREFERENCES_FILE: &str = "gpui-plugin-preferences.json";

/// A snapshot of this device's plugin contribution settings.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct Preferences {
    #[serde(default)]
    revision: u64,
    #[serde(default)]
    market: market::Market,
    #[serde(default)]
    plugins: BTreeMap<String, BTreeMap<String, ContributionPreferences>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    layout_presets: BTreeMap<String, layout::Layout>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
struct ContributionPreferences {
    #[serde(default)]
    hidden: bool,
    #[serde(default)]
    pinned: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    order: Option<i32>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    values: BTreeMap<String, Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    shortcut: Option<shortcut::Binding>,
}

impl Preferences {
    pub fn load() -> Result<Self, String> {
        Self::load_at(&settings_directory()?)
    }

    #[must_use]
    pub fn revision(&self) -> u64 {
        self.revision
    }

    #[must_use]
    pub fn value(&self, plugin: &str, contribution: &str, field: &str) -> Option<&Value> {
        self.contribution(plugin, contribution)?.values.get(field)
    }

    #[must_use]
    pub fn is_hidden(&self, plugin: &str, contribution: &str) -> bool {
        self.contribution(plugin, contribution)
            .is_some_and(|preferences| preferences.hidden)
    }

    /// Pinned entries precede ordinary entries in the same outlet.
    #[must_use]
    pub fn is_pinned(&self, plugin: &str, contribution: &str) -> bool {
        self.contribution(plugin, contribution)
            .is_some_and(|p| p.pinned)
    }

    /// Shared sort key for the layout editor and live outlets.
    #[must_use]
    pub fn layout_key<'a>(
        &self,
        plugin: &'a str,
        contribution: &'a str,
        default: i32,
    ) -> (bool, i32, &'a str, &'a str) {
        let item = self.contribution(plugin, contribution);
        (
            !item.is_some_and(|p| p.pinned),
            item.and_then(|p| p.order).unwrap_or(default),
            plugin,
            contribution,
        )
    }

    #[must_use]
    pub fn order(&self, plugin: &str, contribution: &str) -> Option<i32> {
        self.contribution(plugin, contribution)?.order
    }

    /// Save a field value and return the updated snapshot. This call blocks.
    pub fn set_value(
        plugin: &str,
        contribution: &str,
        field: &str,
        value: Value,
    ) -> Result<Self, String> {
        Self::update_at(
            &settings_directory()?,
            plugin,
            contribution,
            |preferences| {
                preferences.values.insert(field.into(), value);
            },
        )
    }

    /// Save contribution visibility and return the updated snapshot. This call blocks.
    pub fn set_hidden(plugin: &str, contribution: &str, hidden: bool) -> Result<Self, String> {
        Self::update_at(
            &settings_directory()?,
            plugin,
            contribution,
            |preferences| {
                preferences.hidden = hidden;
            },
        )
    }

    /// Set or clear the contribution's order and return the updated snapshot. This call blocks.
    pub fn set_order(plugin: &str, contribution: &str, order: Option<i32>) -> Result<Self, String> {
        Self::update_at(
            &settings_directory()?,
            plugin,
            contribution,
            |preferences| {
                preferences.order = order;
            },
        )
    }

    /// Pin or unpin one entry without changing its visibility or manual order.
    pub fn set_pinned(plugin: &str, contribution: &str, pinned: bool) -> Result<Self, String> {
        Self::update_at(&settings_directory()?, plugin, contribution, |item| {
            item.pinned = pinned;
        })
    }

    /// Restore one entry's manifest layout, preserving all plugin field values.
    pub fn reset_layout(plugin: &str, contribution: &str) -> Result<Self, String> {
        Self::update_at(
            &settings_directory()?,
            plugin,
            contribution,
            ContributionPreferences::reset_layout,
        )
    }

    /// Commit a single outlet's reordered entries under one lock. A stale drag
    /// returns `None` so the caller can report a conflict instead of overwriting edits.
    pub fn set_orders(
        revision: u64,
        orders: &[(String, String, i32)],
    ) -> Result<Option<Self>, String> {
        Self::set_orders_at(&settings_directory()?, revision, orders)
    }

    fn set_orders_at(
        directory: &Path,
        revision: u64,
        orders: &[(String, String, i32)],
    ) -> Result<Option<Self>, String> {
        Self::edit_at(directory, |snapshot| {
            if revision != snapshot.revision || orders.is_empty() {
                return false;
            }
            for (plugin, contribution, order) in orders {
                snapshot.contribution_mut(plugin, contribution).order = Some(*order);
            }
            true
        })
    }

    fn contribution_mut(
        &mut self,
        plugin: &str,
        contribution: &str,
    ) -> &mut ContributionPreferences {
        self.plugins
            .entry(canonical_plugin_id(plugin).into())
            .or_default()
            .entry(contribution.into())
            .or_default()
    }

    fn contribution(&self, plugin: &str, contribution: &str) -> Option<&ContributionPreferences> {
        self.plugins
            .get(canonical_plugin_id(plugin))?
            .get(contribution)
    }

    pub(super) fn load_at(directory: &Path) -> Result<Self, String> {
        match File::open(directory.join(PREFERENCES_FILE)) {
            Ok(file) => serde_json::from_reader(file).map_err(|error| error.to_string()),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error.to_string()),
        }
    }

    fn update_at(
        directory: &Path,
        plugin: &str,
        contribution: &str,
        edit: impl FnOnce(&mut ContributionPreferences),
    ) -> Result<Self, String> {
        Self::edit_at(directory, |snapshot| {
            edit(snapshot.contribution_mut(plugin, contribution));
            true
        })?
        .ok_or_else(|| "Plugin preference update cancelled".into())
    }

    fn edit_at(
        directory: &Path,
        edit: impl FnOnce(&mut Self) -> bool,
    ) -> Result<Option<Self>, String> {
        let lock = open_lock(&directory.join("gpui-plugin-preferences.lock"))?;
        FileExt::lock_exclusive(&lock)
            .map_err(|error| format!("Plugin preferences lock unavailable: {error}"))?;
        let mut snapshot = Self::load_at(directory)?;
        if !edit(&mut snapshot) {
            return Ok(None);
        }
        snapshot.revision = snapshot
            .revision
            .checked_add(1)
            .ok_or("Plugin preferences revision exhausted")?;
        let bytes = serde_json::to_vec(&snapshot).map_err(|error| error.to_string())?;
        write_settings(&directory.join(PREFERENCES_FILE), &bytes)?;
        Ok(Some(snapshot))
    }
}

impl ContributionPreferences {
    fn reset_layout(&mut self) {
        self.hidden = false;
        self.pinned = false;
        self.order = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn layout_updates_are_atomic_and_reset_preserves_fields_and_neighboring_entries() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let plugin = "review-workbench";
        let old = json!({"plugins": {plugin: {"card": {"hidden": true,"values":{"enabled":false}}, "@ui":{"hidden":true}}, "other":{"card":{"order":-1}}}});
        write_settings(
            &root.join(PREFERENCES_FILE),
            &serde_json::to_vec(&old).unwrap(),
        )
        .unwrap();
        let initial = Preferences::load_at(root).unwrap();
        assert!(!initial.is_pinned(plugin, "card"));
        let pinned = Preferences::update_at(root, "pi-rust.review-workbench", "card", |item| {
            item.pinned = true;
        })
        .unwrap();
        assert!(
            pinned.layout_key(plugin, "card", i32::MAX)
                < pinned.layout_key("other", "card", i32::MIN)
        );
        let orders = [
            (plugin.into(), "card".into(), -3),
            ("other".into(), "card".into(), 2),
        ];
        assert!(
            Preferences::set_orders_at(root, initial.revision(), &orders)
                .unwrap()
                .is_none()
        );
        assert_eq!(
            Preferences::load_at(root).unwrap().order("other", "card"),
            Some(-1)
        );
        Preferences::set_orders_at(root, pinned.revision(), &orders)
            .unwrap()
            .unwrap();
        let stored = Preferences::load_at(root).unwrap();
        assert_eq!(stored.revision(), pinned.revision() + 1);
        assert!(stored.is_pinned(plugin, "card") && stored.is_hidden(plugin, "card"));
        assert_eq!(stored.order(plugin, "card"), Some(-3));
        assert!(!stored.is_pinned("other", "card"));
        Preferences::update_at(root, plugin, "card", ContributionPreferences::reset_layout)
            .unwrap();
        let restored = Preferences::load_at(root).unwrap();
        assert!(!restored.is_pinned(plugin, "card") && !restored.is_hidden(plugin, "card"));
        assert_eq!(restored.order(plugin, "card"), None);
        assert_eq!(
            restored.value(plugin, "card", "enabled"),
            Some(&json!(false))
        );
        assert!(restored.is_hidden(plugin, "@ui"));
        assert_eq!(restored.order("other", "card"), Some(2));
    }
}
