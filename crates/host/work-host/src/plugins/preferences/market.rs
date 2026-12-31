//! Local discovery choices. No change here initiates discovery or installation.
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};
use work_plugin_api::{canonical_plugin_id, is_plugin_id};

use super::{Preferences, settings_directory};
use crate::plugins::catalog::market::{Error, Source};

// Bound the union of all remembered IDs, including uninstalled favorites.
pub(super) const MAX_MARKET_IDS: usize = 512;
const MAX_PATH_BYTES: usize = 4096;

/// Device-local selection. Resolve again before discovery on a background thread.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub enum MarketSource {
    /// Bundled release endpoint.
    #[default]
    Official,
    /// Public HTTPS directory or index without credentials, query or fragment.
    Https(String),
    /// Directory or index selected through the local picker.
    Local(PathBuf),
}

impl MarketSource {
    /// Validate this selection without a network request. If a directory vanished,
    /// offer an explicit switch to `Official` before attempting another source.
    pub fn resolve(&self) -> Result<Source, Error> {
        match self {
            Self::Official => Source::official(),
            Self::Https(url) => Source::https(url),
            Self::Local(path) => {
                if !path
                    .to_str()
                    .is_some_and(|s| s.len() <= MAX_PATH_BYTES && !s.chars().any(char::is_control))
                {
                    return Err(Error::InvalidSource);
                }
                Source::local(path)
            }
        }
    }
}

/// Discovery policy. Installation always requires a separate user action.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum UpdatePolicy {
    /// Only check on request.
    #[default]
    Manual,
    /// Permit checks and notifications only.
    CheckOnly,
    /// Keep the locally installed version.
    Pinned,
}

/// A single user-initiated preference change.
#[derive(Clone, Debug)]
pub enum MarketChange {
    /// Include preview releases.
    Preview(bool),
    /// Retain verified earlier TARs on this device for manual rollback.
    ArchiveHistory(bool),
    /// Request safe mode on this device.
    SafeMode(bool),
    /// Add or remove a favorite by plugin ID.
    Favorite(String, bool),
    /// Set the discovery policy for a plugin ID.
    Policy(String, UpdatePolicy),
    /// Replace the selected source after validation.
    Source(MarketSource),
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Market {
    preview: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    archive_history: bool,
    safe_mode: bool,
    safe_epoch: u64,
    source: MarketSource,
    favorites: BTreeSet<String>,
    policies: BTreeMap<String, UpdatePolicy>,
}

impl Market {
    pub(super) fn ids(&self) -> BTreeSet<&str> {
        self.favorites
            .iter()
            .chain(self.policies.keys())
            .map(String::as_str)
            .collect()
    }

    pub(super) fn valid(&self) -> bool {
        let ids = self.ids();
        ids.len() <= MAX_MARKET_IDS
            && ids
                .into_iter()
                .all(|id| is_plugin_id(id) && canonical_plugin_id(id) == id)
    }

    pub(super) fn favorite(&mut self, id: &str, value: bool) {
        if value {
            self.favorites.insert(canonical_plugin_id(id).into());
        } else {
            self.favorites.remove(canonical_plugin_id(id));
        }
    }

    pub(super) fn policy(&mut self, id: &str, value: UpdatePolicy) {
        if value == UpdatePolicy::Manual {
            self.policies.remove(canonical_plugin_id(id));
        } else {
            self.policies.insert(canonical_plugin_id(id).into(), value);
        }
    }
}

impl Preferences {
    /// Whether the user opted into preview releases.
    #[must_use]
    pub fn preview(&self) -> bool {
        self.market.preview
    }

    /// Whether to retain and preview earlier TARs. Disabling leaves existing files
    /// available for explicit deletion, without allowing further reads or writes.
    #[must_use]
    pub fn archive_history(&self) -> bool {
        self.market.archive_history
    }

    /// Device safe-mode choice. The caller enforces it when loading plugins.
    #[must_use]
    pub fn safe_mode(&self) -> bool {
        self.market.safe_mode
    }

    /// Changes at each safe-mode transition, even if a supervisor missed both edges.
    #[must_use]
    pub fn safe_epoch(&self) -> u64 {
        self.market.safe_epoch
    }

    /// The last explicit selection. A missing directory never prevents resetting it.
    #[must_use]
    pub fn market_source(&self) -> &MarketSource {
        &self.market.source
    }

    /// Canonical favorite IDs, including entries not yet installed.
    #[must_use]
    pub fn favorites(&self) -> &BTreeSet<String> {
        &self.market.favorites
    }

    /// Look up a favorite, accounting for published ID migrations.
    #[must_use]
    pub fn is_favorite(&self, id: &str) -> bool {
        self.favorites().contains(canonical_plugin_id(id))
    }

    /// Unconfigured plugins default to manual checks.
    #[must_use]
    pub fn update_policy(&self, id: &str) -> UpdatePolicy {
        self.market
            .policies
            .get(canonical_plugin_id(id))
            .copied()
            .unwrap_or_default()
    }

    /// Blocking atomic write. Invalid choices or a stale revision return `None`.
    pub fn set_market(revision: u64, change: MarketChange) -> Result<Option<Self>, String> {
        Self::set_market_at(&settings_directory()?, revision, change)
    }

    pub(in crate::plugins) fn set_market_at(
        directory: &Path,
        revision: u64,
        change: MarketChange,
    ) -> Result<Option<Self>, String> {
        match &change {
            MarketChange::Source(source) if source.resolve().is_err() => return Ok(None),
            MarketChange::Favorite(id, _) | MarketChange::Policy(id, _) if !is_plugin_id(id) => {
                return Ok(None);
            }
            _ => {}
        }
        // Serialize safe mode with admission and pins with installation. Both
        // paths acquire the registration lock before the preferences lock.
        let _guard = matches!(
            change,
            MarketChange::SafeMode(_) | MarketChange::Policy(..) | MarketChange::ArchiveHistory(_)
        )
        .then(|| crate::plugins::store::lock(directory))
        .transpose()?;
        Self::edit_at(directory, |prefs| {
            if prefs.revision != revision {
                return false;
            }
            let market = &mut prefs.market;
            match change {
                MarketChange::Preview(value) => market.preview = value,
                MarketChange::ArchiveHistory(value) => market.archive_history = value,
                MarketChange::SafeMode(value) => {
                    if market.safe_mode != value {
                        market.safe_epoch = revision.saturating_add(1);
                    }
                    market.safe_mode = value;
                }
                MarketChange::Source(source) => market.source = source,
                MarketChange::Favorite(id, value) => market.favorite(&id, value),
                MarketChange::Policy(id, value) => market.policy(&id, value),
            }
            market.valid()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::preferences::PREFERENCES_FILE;

    #[test]
    fn old_preferences_default_to_manual_and_market_edits_preserve_fields() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        std::fs::write(
            root.join(PREFERENCES_FILE),
            br#"{"revision":5,"plugins":{"other":{"card":{"hidden":true}}}}"#,
        )
        .unwrap();
        let prefs = Preferences::load_at(root).unwrap();
        assert!(!prefs.preview() && !prefs.safe_mode() && prefs.favorites().is_empty());
        assert_eq!(prefs.market_source(), &MarketSource::Official);
        let id = "review-workbench";
        assert_eq!(prefs.update_policy(id), UpdatePolicy::Manual);
        let mut revision = prefs.revision();
        for change in [
            MarketChange::Preview(true),
            MarketChange::SafeMode(true),
            MarketChange::Favorite("pi-rust.review-workbench".into(), true),
            MarketChange::Policy(id.into(), UpdatePolicy::CheckOnly),
            MarketChange::Source(MarketSource::Https("https://example.org/addons".into())),
        ] {
            let saved = Preferences::set_market_at(root, revision, change)
                .unwrap()
                .unwrap();
            revision += 1;
            assert_eq!(saved.revision(), revision);
        }
        assert!(
            Preferences::set_market_at(root, 5, MarketChange::SafeMode(false))
                .unwrap()
                .is_none()
        );
        let saved = Preferences::load_at(root).unwrap();
        assert!(saved.is_hidden("other", "card") && saved.preview() && saved.safe_mode());
        assert!(saved.is_favorite(id));
        assert_eq!(saved.favorites().len(), 1);
        assert_eq!(
            saved.update_policy("pi-rust.review-workbench"),
            UpdatePolicy::CheckOnly
        );
        assert_eq!(
            saved.market_source().resolve().unwrap().identity(),
            "https://example.org/addons/plugin-index.json"
        );
        let saved = Preferences::set_market_at(
            root,
            revision,
            MarketChange::Policy(id.into(), UpdatePolicy::Manual),
        )
        .unwrap()
        .unwrap();
        assert_eq!(saved.update_policy(id), UpdatePolicy::Manual);
    }

    #[test]
    fn reject_unsafe_sources_and_allow_explicit_recovery_from_a_missing_directory() {
        let root = tempfile::tempdir().unwrap();
        let set =
            |revision, change| Preferences::set_market_at(root.path(), revision, change).unwrap();
        for url in [
            "http://example.org/",
            "https://user@example.org/",
            "https://example.org/?name=value",
            "https://example.org/#fragment",
        ] {
            assert!(set(0, MarketChange::Source(MarketSource::Https(url.into()))).is_none());
        }
        assert!(set(0, MarketChange::Favorite("../bad".into(), false)).is_none());
        assert!(
            set(
                0,
                MarketChange::Policy(String::new(), UpdatePolicy::CheckOnly)
            )
            .is_none()
        );
        assert!(
            set(
                0,
                MarketChange::Source(MarketSource::Local("relative".into()))
            )
            .is_none()
        );
        assert!(!root.path().join(PREFERENCES_FILE).exists());
        let source = tempfile::tempdir().unwrap();
        let selected = MarketSource::Local(source.path().to_owned());
        assert!(set(0, MarketChange::Source(selected.clone())).is_some());
        source.close().unwrap();
        let prefs = Preferences::load_at(root.path()).unwrap();
        assert_eq!(prefs.market_source(), &selected);
        assert!(prefs.market_source().resolve().is_err());
        let prefs = set(1, MarketChange::Source(MarketSource::Official)).unwrap();
        assert_eq!(prefs.market_source(), &MarketSource::Official);
        assert!(prefs.market_source().resolve().is_ok());
    }

    #[test]
    fn cap_union_of_ids_and_never_accept_automatic_installation() {
        let mut market = Market::default();
        for index in 0..MAX_MARKET_IDS {
            market.favorite(&format!("id-{index}"), true);
        }
        market.policy("id-0", UpdatePolicy::Pinned);
        assert!(market.valid());
        market.policy("extra", UpdatePolicy::CheckOnly);
        assert!(!market.valid());
        assert!(serde_json::from_str::<UpdatePolicy>(r#""automatic""#).is_err());
    }
}
