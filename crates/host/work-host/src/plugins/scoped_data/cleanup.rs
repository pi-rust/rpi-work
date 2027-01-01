//! Native management only. No panel action accepts a cleanup request or a binding.
use super::super::{DataScope, INVALID, InspectorAdmission, Record, Store, partition, vault};
use super::{
    Archive, CONFLICT, Connection, DOCUMENT, MAX_BYTES, MAX_RECORDS, MAX_VERSION, Partition,
    Result, UNAVAILABLE, backup_binding, configure, database_lock, open_database, params, revision,
    root, schema,
};
use crate::plugins::{Preferences, settings_directory};
use serde_json::Value;
use std::path::{Path, PathBuf};
use work_plugin_api::{Contribution, UiScope};

struct Target {
    directory: PathBuf,
    registration: u64,
    plugin: String,
    digest: String,
    scope: DataScope,
    capability: String,
    epoch: u64,
}

#[derive(PartialEq, Eq)]
struct Snapshot {
    database: String,
    version: u64,
    count: usize,
    fingerprint: String,
}

/// Single-use local preview. Only counts and the partition version are displayable.
pub struct CleanupPreview {
    target: Target,
    snapshot: Snapshot,
}

/// Uncommitted cleanup. Dropping the connection rolls back both records and version
/// before releasing the shared registration lease. Never hold across a user prompt.
#[must_use]
pub struct PendingCleanup {
    db: Connection,
    target: Target,
    _lease: InspectorAdmission,
}

impl Store {
    /// Preview one current local partition for native management. Only the existing
    /// record/settings commit or vault clear grant can select its own partition.
    pub fn preview_scoped_cleanup(
        record: &Record,
        registration: u64,
        scope: DataScope,
        capability: &str,
    ) -> Result<CleanupPreview> {
        Self::preview_cleanup_at(
            &settings_directory().map_err(|_| UNAVAILABLE)?,
            record,
            registration,
            scope,
            capability,
        )
    }

    pub(in crate::plugins) fn preview_cleanup_at(
        directory: &Path,
        record: &Record,
        registration: u64,
        scope: DataScope,
        capability: &str,
    ) -> Result<CleanupPreview> {
        if !record.enabled || record.development || !record.inspector_grants.contains(capability) {
            return Err(UNAVAILABLE);
        }
        let path = root(directory)?;
        let target = Target {
            directory: directory.to_owned(),
            registration,
            plugin: record.manifest.id.clone(),
            digest: record.sha256.clone(),
            scope,
            capability: capability.to_owned(),
            epoch: Preferences::load_at(directory)
                .map_err(|_| UNAVAILABLE)?
                .safe_epoch(),
        };
        let (_lease, current) = target.admit()?;
        let part = target.partition(&path, &current)?;
        let lock = database_lock(&path, &target.plugin)?;
        let _guard = lock.lock().map_err(|_| UNAVAILABLE)?;
        let mut db = open_database(&path, &target.plugin, false, false)?;
        configure(&db, false).map_err(|_| UNAVAILABLE)?;
        let tx = db.transaction().map_err(|_| UNAVAILABLE)?;
        let snapshot = if schema(&tx, false)? {
            snapshot(&tx, &part, target.encrypted())?
        } else {
            Snapshot {
                database: String::new(),
                version: 0,
                count: 0,
                fingerprint: String::new(),
            }
        };
        Ok(CleanupPreview { target, snapshot })
    }
}

impl Target {
    fn encrypted(&self) -> bool {
        self.capability == "desktop.vault.clear"
    }

    fn admit(&self) -> Result<(InspectorAdmission, Record)> {
        let guard = Store::admit_inspector_call_at(
            &self.directory,
            self.registration,
            &self.plugin,
            &self.digest,
            &self.capability,
        )
        .map_err(|_| UNAVAILABLE)?;
        let record = self.current()?;
        let bundle = record
            .inspector_bundle_at(&self.directory)
            .map_err(|_| UNAVAILABLE)?
            .ok_or(UNAVAILABLE)?;
        let scope = match self.scope {
            DataScope::Project(_) => UiScope::Project,
            DataScope::Session(..) => UiScope::Session,
        };
        let supported = record.manifest.contributions.iter().any(|item| {
            matches!(item, Contribution::Ui { id, scope: declared, slot, .. }
                if *declared == scope && slot.is_panel() && bundle.html(id).is_some())
        });
        if !supported {
            return Err(UNAVAILABLE);
        }
        Ok((guard, record))
    }

    // A temporary grant or device policy can expire even under a registry lease.
    fn current(&self) -> Result<Record> {
        let prefs = Preferences::load_at(&self.directory).map_err(|_| UNAVAILABLE)?;
        if prefs.safe_mode() || prefs.safe_epoch() != self.epoch {
            return Err(UNAVAILABLE);
        }
        let store = Store::admitted_snapshot(&self.directory).map_err(|_| UNAVAILABLE)?;
        if store.revision != self.registration {
            return Err(CONFLICT);
        }
        let record = store
            .records()
            .iter()
            .find(|record| {
                record.enabled
                    && !record.development
                    && record.manifest.id == self.plugin
                    && record.sha256 == self.digest
                    && record.inspector_grants.contains(&self.capability)
            })
            .ok_or(UNAVAILABLE)?;
        crate::plugins::policy::check(&self.directory, record).map_err(|_| UNAVAILABLE)?;
        Ok(record.clone())
    }

    fn partition<'a>(&self, path: &Path, record: &'a Record) -> Result<Partition<'a>> {
        let category = match self.capability.as_str() {
            "desktop.data.commit" => Value::Bool(false),
            "desktop.scopedConfig.commit" => Value::Bool(true),
            "desktop.vault.clear" => Value::from(vault::CATEGORY),
            _ => return Err(INVALID),
        };
        partition(path, record, self.scope.clone(), &category)
    }
}

// Hash only selected rows. Length prefixes distinguish key/value boundaries and
// the database nonce rejects a replacement with the same version and count.
fn snapshot(db: &Connection, part: &Partition<'_>, encrypted: bool) -> Result<Snapshot> {
    let version = revision(db, &part.binding)?;
    let mut stmt = db
        .prepare("SELECT key,value FROM records WHERE binding=?1 ORDER BY key")
        .map_err(|_| UNAVAILABLE)?;
    let mut rows = stmt.query([&part.binding]).map_err(|_| UNAVAILABLE)?;
    let mut bytes = Vec::new();
    let mut count = 0;
    while let Some(row) = rows.next().map_err(|_| UNAVAILABLE)? {
        count += 1;
        let key: String = row.get(0).map_err(|_| UNAVAILABLE)?;
        let value: String = row.get(1).map_err(|_| UNAVAILABLE)?;
        if count > MAX_RECORDS || version == 0 || (encrypted && key != DOCUMENT) {
            return Err(UNAVAILABLE);
        }
        for text in [key, value] {
            bytes.extend_from_slice(&text.len().to_le_bytes());
            bytes.extend_from_slice(text.as_bytes());
        }
        if bytes.len() > MAX_BYTES + 2 * count * size_of::<usize>() {
            return Err(UNAVAILABLE);
        }
    }
    Ok(Snapshot {
        database: backup_binding(db, part)?,
        version,
        count,
        fingerprint: Archive::digest(&bytes),
    })
}

impl CleanupPreview {
    /// Number of stored rows in the selected partition. Zero cannot be committed.
    #[must_use]
    pub fn count(&self) -> usize {
        self.snapshot.count
    }
    /// Partition version reviewed by the user.
    #[must_use]
    pub fn version(&self) -> u64 {
        self.snapshot.version
    }

    /// After explicit confirmation, re-admit and stage a deletion on a worker.
    /// The caller must still validate the live UI binding before committing.
    pub fn prepare(self) -> Result<PendingCleanup> {
        if self.count() == 0 || self.version() >= MAX_VERSION {
            return Err(CONFLICT);
        }
        let target = self.target;
        let (lease, record) = target.admit()?;
        let path = root(&target.directory)?;
        let part = target.partition(&path, &record)?;
        let lock = database_lock(&path, &target.plugin)?;
        let _guard = lock.lock().map_err(|_| UNAVAILABLE)?;
        let db = open_database(&path, &target.plugin, true, false)?;
        configure(&db, true).map_err(|_| UNAVAILABLE)?;
        // Own the connection across the final GPUI handoff. No borrowed transaction
        // or registry write lock spans the earlier confirmation dialog.
        db.execute_batch("BEGIN IMMEDIATE")
            .map_err(|_| UNAVAILABLE)?;
        if !schema(&db, false)? || snapshot(&db, &part, target.encrypted())? != self.snapshot {
            return Err(CONFLICT);
        }
        let next = self.snapshot.version + 1;
        if db
            .execute("DELETE FROM records WHERE binding=?1", [&part.binding])
            .map_err(|_| UNAVAILABLE)?
            != self.snapshot.count
            || db
                .execute(
                    "UPDATE revisions SET version=?1 WHERE binding=?2 AND version=?3",
                    params![next, part.binding, self.snapshot.version],
                )
                .map_err(|_| UNAVAILABLE)?
                != 1
        {
            return Err(CONFLICT);
        }
        let after = snapshot(&db, &part, target.encrypted())?;
        if after.count != 0 || after.version != next || after.database != self.snapshot.database {
            return Err(UNAVAILABLE);
        }
        Ok(PendingCleanup {
            db,
            target,
            _lease: lease,
        })
    }
}

impl PendingCleanup {
    /// Commit immediately after checking the original local connection and selection.
    pub fn commit(self) -> Result<()> {
        self.target.current()?;
        self.db.execute_batch("COMMIT").map_err(|_| UNAVAILABLE)
    }
}

#[cfg(feature = "test-fixtures")]
impl Store {
    /// Build a private GPUI test registry with one real stored panel and data row.
    #[doc(hidden)]
    pub fn scoped_cleanup_fixture(scope: DataScope) -> (tempfile::TempDir, Self) {
        use crate::plugins::store::{inspector_path, save_artifact};
        use serde_json::json;
        let dir = tempfile::tempdir().unwrap();
        let manifest = serde_json::from_str(include_str!(
            "../../../../../../examples/work-plugin-rich-panel/plugin.json"
        ))
        .unwrap();
        // Stored component wire order, including the ordered map of HTML files.
        let component = r#"{"schemaVersion":1,"id":"review-workbench-panel","version":"1.0.0","title":"Fixture","description":"Fixture","panels":[{"id":"review-guide","title":"Review guide","slot":"inspector.tabs","entry":"guide.html","protocol":1}],"actions":{"save":{"capability":"desktop.data.commit","localOnly":true}}}"#;
        let files = r#"{"guide.html":"<p>Fixture</p>"}"#;
        let digest = Archive::digest(format!("[{component},{files}]").as_bytes());
        let bytes = format!(r#"{{"manifest":{component},"files":{files},"sha256":"{digest}"}}"#);
        let bundle =
            work_plugin_api::InspectorBundle::from_stored(bytes.as_bytes(), &manifest).unwrap();
        let mut store = Store::default();
        let record: Record = serde_json::from_value(json!({
            "manifest": manifest,
            "sha256": Archive::digest(bytes.as_bytes()),
            "enabled": true,
            "inspector_grants": ["desktop.data.commit"],
            "inspector_bundle_sha256": bundle.sha256()
        }))
        .unwrap();
        save_artifact(
            &inspector_path(dir.path(), &record.sha256).unwrap(),
            bytes.as_bytes(),
        )
        .unwrap();
        store.records.push(record);
        store.bump_revision().unwrap();
        store.save_at(dir.path()).unwrap();
        let record = &store.records[0];
        Store::admit_inspector_call_at(
            dir.path(),
            store.revision,
            &record.manifest.id,
            &record.sha256,
            "desktop.data.commit",
        )
        .unwrap()
        .scoped_data(
            scope,
            json!({"expectedVersion":0,"changes":[{"key":"item","value":true}]}),
        )
        .unwrap();
        (dir, store)
    }

    /// Use the normal preview and commit path against an isolated GPUI fixture.
    #[doc(hidden)]
    pub fn preview_cleanup_fixture(
        dir: &tempfile::TempDir,
        record: &Record,
        registration: u64,
        scope: DataScope,
        capability: &str,
    ) -> Result<CleanupPreview> {
        Self::preview_cleanup_at(dir.path(), record, registration, scope, capability)
    }
}
