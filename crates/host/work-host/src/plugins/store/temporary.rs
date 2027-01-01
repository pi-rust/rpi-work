//! A one-way conversion of existing local panel grants. The persistent registry
//! has *no* grants after conversion, including for older clients and new processes.
use super::{Record, Store, lock, settings_directory};
use crate::plugins::{Preferences, policy};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant, SystemTime},
};

/// Maximum time an existing local document panel can retain its grants after conversion.
pub const TEMPORARY_MINUTES: u64 = 15;
const LIFETIME: Duration = Duration::from_secs(TEMPORARY_MINUTES * 60);
const CHANGED: &str = "plugin_grants_changed";
const UNAVAILABLE: &str = "plugin_grants_unavailable";

// Only the current registry revision may have a temporary grant. A later write,
// safe-mode transition or process exit invalidates it without a cleanup job.
struct Lease {
    id: String,
    digest: String,
    revision: u64,
    epoch: u64,
    start: Instant,
    wall: SystemTime,
    grants: BTreeSet<String>,
}
static ACTIVE: Mutex<BTreeMap<PathBuf, Lease>> = Mutex::new(BTreeMap::new());
impl Lease {
    fn live(&self) -> bool {
        self.start.elapsed() < LIFETIME
            && self.wall.elapsed().is_ok_and(|elapsed| elapsed < LIFETIME)
    }
}
impl Record {
    /// Only local scoped records and configuration are eligible. Long-lived
    /// subscriptions, remote actions and scripts need separate retirement rules.
    #[must_use]
    pub fn can_limit_grants(&self) -> bool {
        self.enabled
            && !self.development
            && self.manifest.background.is_none()
            && !self.inspector_grants.is_empty()
            && self
                .inspector_grants
                .iter()
                .all(|g| work_plugin_api::SCOPED_DATA_OPERATIONS.contains(&g.as_str()))
    }
}

impl Store {
    /// After user confirmation, remove persistent grants and keep them briefly in
    /// this host only. Never extends an existing lease. Returns the raw registry.
    pub fn limit_panel_grants(previous: &Record, revision: u64) -> Result<Self, String> {
        Self::limit_at(&settings_directory()?, previous, revision)
    }
    fn limit_at(directory: &Path, previous: &Record, revision: u64) -> Result<Self, String> {
        let _write = lock(directory)?;
        let prefs = Preferences::load_at(directory)?;
        if prefs.safe_mode() {
            return Err(UNAVAILABLE.into());
        }
        let mut store = Self::load_at(directory)?;
        if revision != store.revision {
            return Err(CHANGED.into());
        }
        let active = store
            .records
            .iter_mut()
            .find(|r| {
                r.manifest.id == previous.manifest.id
                    && r.sha256 == previous.sha256
                    && r.inspector_grants == previous.inspector_grants
                    && r.can_limit_grants()
            })
            .ok_or(CHANGED)?;
        policy::check(directory, active)?;
        active.inspector_bundle_at(directory)?.ok_or(UNAVAILABLE)?;
        let grants = std::mem::take(&mut active.inspector_grants);
        store.bump_revision()?;
        let mut leases = ACTIVE.lock().map_err(|_| UNAVAILABLE)?;
        leases.retain(|_, lease| lease.live());
        store.save_at(directory)?;
        leases.insert(
            directory.to_owned(),
            Lease {
                id: previous.manifest.id.clone(),
                digest: previous.sha256.clone(),
                revision: store.revision,
                epoch: prefs.safe_epoch(),
                start: Instant::now(),
                wall: SystemTime::now(),
                grants,
            },
        );
        Ok(store)
    }

    /// Whether this registration is using an in-process grant. Use normal
    /// admission for actual operations, including delivery after a confirmation.
    #[must_use]
    pub fn has_temporary_grants(&self, record: &Record) -> bool {
        let Ok(dir) = settings_directory() else {
            return false;
        };
        ACTIVE.lock().is_ok_and(|active| {
            active.get(&dir).is_some_and(|lease| {
                lease.live()
                    && lease.revision == self.revision
                    && lease.id == record.manifest.id
                    && lease.digest == record.sha256
            })
        })
    }

    // Only display snapshots and read-only admission paths call this. An edit
    // always reads the raw registry and cannot serialize a projected grant.
    pub(super) fn project_grants(&mut self, dir: &Path) {
        let Ok(mut leases) = ACTIVE.lock() else {
            return;
        };
        let Some(lease) = leases.get(dir) else { return };
        if self.revision != lease.revision {
            return;
        }
        if !lease.live()
            || !Preferences::load_at(dir)
                .is_ok_and(|p| !p.safe_mode() && p.safe_epoch() == lease.epoch)
        {
            leases.remove(dir);
            return;
        }
        if let Some(r) = self.records.iter_mut().find(|r| {
            r.enabled
                && r.manifest.id == lease.id
                && r.sha256 == lease.digest
                && r.inspector_grants.is_empty()
        }) {
            if policy::check(dir, r).is_err() {
                leases.remove(dir);
                return;
            }
            r.inspector_grants.clone_from(&lease.grants);
        }
    }
    pub(super) fn admitted_snapshot(directory: &Path) -> Result<Self, String> {
        let mut store = Self::load_at(directory)?;
        store.project_grants(directory);
        Ok(store)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::MarketChange;
    use serde_json::json;
    const READ: &str = "desktop.vault.get";
    fn ready(directory: &Path) -> Store {
        let archive = super::super::tests::inspector_archive(
            "1.0.0",
            "<p>Review</p>",
            json!({"read":{"capability":READ,"localOnly":true}}),
        );
        Store::install_archive_at(
            directory,
            &archive,
            None,
            None,
            BTreeSet::from([READ.into()]),
        )
        .unwrap()
        .commit()
        .unwrap()
    }
    #[test]
    fn conversion_is_one_way_scoped_and_expires_before_late_delivery() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let initial = ready(dir);
        let record = &initial.records[0];
        assert!(Store::limit_at(dir, record, initial.revision + 1).is_err());
        let raw = Store::limit_at(dir, record, initial.revision).unwrap();
        let admit = |revision, capability| {
            Store::admit_inspector_call_at(
                dir,
                revision,
                &record.manifest.id,
                &record.sha256,
                capability,
            )
        };
        assert!(raw.records[0].inspector_grants.is_empty());
        assert!(
            Store::load_at(dir).unwrap().records[0]
                .inspector_grants
                .is_empty()
        );
        assert!(Store::limit_at(dir, record, raw.revision).is_err());
        assert!(admit(initial.revision, READ).is_err());
        assert!(admit(raw.revision, "desktop.vault.set").is_err());
        let response = admit(raw.revision, READ)
            .unwrap()
            .vault_data(
                crate::plugins::DataScope::Project("project".into()),
                json!({}),
                &NoKey,
            )
            .unwrap();
        assert_eq!(response["found"], false);
        ACTIVE.lock().unwrap().get_mut(dir).unwrap().start -= LIFETIME;
        assert!(admit(raw.revision, READ).is_err());
        assert!(
            Store::admitted_snapshot(dir).unwrap().records[0]
                .inspector_grants
                .is_empty()
        );
    }
    #[test]
    fn cleanup_aborts_when_the_grant_expires_after_prepare() {
        use crate::plugins::DataScope;
        const WRITE: &str = "desktop.data.commit";
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let archive = super::super::tests::inspector_archive(
            "1.0.0",
            "<p>Fixture</p>",
            json!({"save":{"capability":WRITE,"localOnly":true}}),
        );
        let install = |previous: Option<&Record>| {
            Store::install_archive_at(
                dir,
                &archive,
                None,
                previous,
                BTreeSet::from([WRITE.into()]),
            )
            .unwrap()
            .commit()
            .unwrap()
        };
        let initial = install(None);
        let record = &initial.records[0];
        let scope = DataScope::Project("project".into());
        Store::admit_inspector_call_at(
            dir,
            initial.revision,
            &record.manifest.id,
            &record.sha256,
            WRITE,
        )
        .unwrap()
        .scoped_data(
            scope.clone(),
            json!({"expectedVersion":0,"changes":[{"key":"example","value":true}]}),
        )
        .unwrap();
        let raw = Store::limit_at(dir, record, initial.revision).unwrap();
        let preview = |store: &Store| {
            Store::preview_cleanup_at(dir, &store.records[0], store.revision, scope.clone(), WRITE)
        };
        let pending = preview(&Store::admitted_snapshot(dir).unwrap())
            .unwrap()
            .prepare()
            .unwrap();
        ACTIVE.lock().unwrap().get_mut(dir).unwrap().start -= LIFETIME;
        assert!(pending.commit().is_err());
        assert!(preview(&Store::admitted_snapshot(dir).unwrap()).is_err());
        let restored = install(Some(&raw.records[0]));
        let after = preview(&restored).unwrap();
        assert_eq!((after.count(), after.version()), (1, 1));
    }
    struct NoKey;
    impl crate::plugins::VaultCipher for NoKey {
        fn seal(&self, _: &str, _: &str, _: u64, _: &serde_json::Value, _: bool) -> Option<String> {
            panic!("unexpected write")
        }
        fn open(&self, _: &str, _: &str, _: u64, _: &str) -> Option<serde_json::Value> {
            panic!("unexpected key lookup")
        }
    }
    #[test]
    fn safety_transitions_and_other_writes_never_persist_a_short_grant() {
        for safe in [true, false] {
            let tmp = tempfile::tempdir().unwrap();
            let dir = tmp.path();
            let initial = ready(dir);
            let record = &initial.records[0];
            let raw = Store::limit_at(dir, record, initial.revision).unwrap();
            assert!(
                Store::admitted_snapshot(dir).unwrap().records[0]
                    .inspector_grants
                    .contains(READ)
            );
            if safe {
                let p = Preferences::set_market_at(dir, 0, MarketChange::SafeMode(true))
                    .unwrap()
                    .unwrap();
                Preferences::set_market_at(dir, p.revision(), MarketChange::SafeMode(false))
                    .unwrap();
            } else {
                Store::change_at(dir, &record.manifest.id, Some(false), "0.1.94").unwrap();
                Store::change_at(dir, &record.manifest.id, Some(true), "0.1.94").unwrap();
            }
            assert!(
                Store::admit_inspector_call_at(
                    dir,
                    raw.revision,
                    &record.manifest.id,
                    &record.sha256,
                    READ
                )
                .is_err()
            );
            assert!(
                Store::admitted_snapshot(dir).unwrap().records[0]
                    .inspector_grants
                    .is_empty()
            );
        }
    }
}
