//! Local keyboard choices are intentionally absent from layout imports and presets.
use super::Preferences;
use crate::plugins::Store;
use serde::{Deserialize, Serialize};
use work_plugin_api::{Contribution, UiSlot};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Binding {
    digest: String,
    key: String,
}

impl Preferences {
    /// Conservative choices that do not replace editing or workbench commands.
    /// Existing manifests may still declare any valid mod-shift-letter default.
    pub const SHORTCUTS: [&'static str; 3] = ["mod-shift-j", "mod-shift-k", "mod-shift-u"];

    /// Look up a local key override for this exact archive and contribution.
    #[must_use]
    pub fn shortcut<'a>(&'a self, store: &Store, plugin: &str, id: &str) -> Option<&'a str> {
        let binding = self.contribution(plugin, id)?.shortcut.as_ref()?;
        let record = store
            .records()
            .iter()
            .find(|r| r.manifest.id == plugin && r.enabled)?;
        (binding.digest == record.sha256 && Self::SHORTCUTS.contains(&binding.key.as_str()))
            .then_some(binding.key.as_str())
    }

    /// Set a local key or restore the manifest shortcut. Both revisions are
    /// checked under the device locks. `None` in the result means a conflict.
    pub fn set_shortcut(
        revision: u64,
        registration: u64,
        plugin: &str,
        id: &str,
        key: Option<&str>,
    ) -> Result<Option<Self>, String> {
        Self::with_registry(revision, registration, |prefs, store| {
            prefs.choose_shortcut(store, plugin, id, key)
        })
    }

    fn choose_shortcut(
        &mut self,
        store: &Store,
        plugin: &str,
        id: &str,
        key: Option<&str>,
    ) -> bool {
        if self.safe_mode() || key.is_some_and(|k| !Self::SHORTCUTS.contains(&k)) {
            return false;
        }
        let mut next = None;
        for record in store.records().iter().filter(|r| r.enabled) {
            let owner = &record.manifest.id;
            for item in &record.manifest.contributions {
                let Contribution::Ui {
                    slot: UiSlot::CommandShortcuts,
                    id: other,
                    title,
                    ..
                } = item
                else {
                    continue;
                };
                if owner == plugin && other == id {
                    next = Some(key.map(|k| Binding {
                        digest: record.sha256.clone(),
                        key: k.to_owned(),
                    }));
                } else if key
                    .is_some_and(|k| self.shortcut(store, owner, other).unwrap_or(title) == k)
                {
                    return false;
                }
            }
        }
        let Some(change) = next else { return false };
        self.contribution_mut(plugin, id).shortcut = change;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn shortcut_rejects_conflicts_and_does_not_transfer_to_an_update() {
        let registry = |digest: &str| -> Store {
            serde_json::from_value(json!({"revision":7,"records":[{
            "enabled":true,"sha256":digest.repeat(64),"manifest":{"schemaVersion":2,"id":"keys","name":"Keys","version":"1.0.0","engines":{"work":"*"},"contributions":[
            {"type":"ui","id":"open","title":"mod-shift-j","slot":"command.shortcuts","action":{"type":"openSettings","target":"prefs"}},
            {"type":"ui","id":"other","title":"mod-shift-u","slot":"command.shortcuts","action":{"type":"openSettings","target":"prefs"}}]}
        }]})).unwrap()
        };
        let store = registry("a");
        let dir = tempfile::tempdir().unwrap();
        let write = |version, registration, key| {
            Preferences::edit_layout_at(
                dir.path(),
                version,
                registration,
                &store,
                |prefs, store| prefs.choose_shortcut(store, "keys", "open", key),
            )
            .unwrap()
        };
        for key in ["mod-shift-u", "mod-shift-z", "ctrl-s"] {
            assert!(write(0, 7, Some(key)).is_none());
        }
        assert!(write(0, 8, Some("mod-shift-k")).is_none());
        let saved = write(0, 7, Some("mod-shift-k")).unwrap();
        assert_eq!(saved.revision(), 1);
        assert!(write(0, 7, None).is_none());
        let loaded = Preferences::load_at(dir.path()).unwrap();
        assert_eq!(loaded.shortcut(&store, "keys", "open"), Some("mod-shift-k"));
        assert_eq!(loaded.shortcut(&registry("b"), "keys", "open"), None);
        assert_eq!(
            write(1, 7, None).unwrap().shortcut(&store, "keys", "open"),
            None
        );
    }
}
