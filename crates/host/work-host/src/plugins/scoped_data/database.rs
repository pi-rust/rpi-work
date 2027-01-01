//! One bounded database per plugin. All SQL and paths belong to the host.
use super::{
    Archive, BACKUP_FORMAT, CONFLICT, Change, Commit, LIMIT, MAX_VERSION, Operation, Partition,
    Result, UNAVAILABLE, bounded, key_ok,
};
use rusqlite::{
    Connection, OpenFlags, OptionalExtension, TransactionBehavior, limits::Limit, params,
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, Weak},
    time::{Duration, Instant},
};

#[path = "cleanup.rs"]
mod cleanup;

const DOCUMENT: &str = "sealed";
const DIRECTORY: &str = "plugin-data-v1";
const MAX_RECORDS: usize = 2048;
const MAX_BYTES: usize = 4 * 1024 * 1024;
const MAX_FILE: u64 = 16 * 1024 * 1024;
const MAX_ROW: i32 = 32 * 1024;
const LOCK_TIMEOUT: Duration = Duration::from_millis(250);
const QUERY_BUDGET: Duration = Duration::from_secs(2);
const CHECK_INTERVAL: i32 = 1000;
const IDENTITY: &str =
    "CREATE TABLE identity(id INTEGER PRIMARY KEY CHECK(id=1), nonce TEXT NOT NULL)";
const REVISIONS: &str =
    "CREATE TABLE revisions(binding TEXT PRIMARY KEY, version INTEGER NOT NULL) WITHOUT ROWID";
const RECORDS: &str = "CREATE TABLE records(binding TEXT NOT NULL, key TEXT NOT NULL, value TEXT NOT NULL, PRIMARY KEY(binding,key)) WITHOUT ROWID";

fn plain(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // FILE_ATTRIBUTE_REPARSE_POINT includes junctions as well as symlinks.
        if meta.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    !meta.is_symlink()
}

pub(super) fn root(directory: &Path) -> Result<PathBuf> {
    if !directory.is_absolute()
        || !fs::symlink_metadata(directory).is_ok_and(|m| m.is_dir() && plain(&m))
    {
        return Err(UNAVAILABLE);
    }
    directory.canonicalize().map_err(|_| UNAVAILABLE)
}

fn check_file(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Ok(m) if m.is_file() && plain(&m) && m.len() <= MAX_FILE => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                if m.nlink() != 1 || m.mode() & 0o077 != 0 {
                    return Err(UNAVAILABLE);
                }
            }
            Ok(true)
        }
        _ => Err(UNAVAILABLE),
    }
}

fn open(root: &Path, plugin: &str, write: bool) -> Result<Connection> {
    open_database(root, plugin, write, write)
}

fn open_database(root: &Path, plugin: &str, write: bool, create: bool) -> Result<Connection> {
    let directory = root.join(DIRECTORY);
    if create {
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        match builder.create(&directory) {
            Ok(()) => (),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => (),
            Err(_) => return Err(UNAVAILABLE),
        }
    }
    match fs::symlink_metadata(&directory) {
        Ok(m) if m.is_dir() && plain(&m) => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                if m.mode() & 0o077 != 0 {
                    return Err(UNAVAILABLE);
                }
            }
        }
        Err(e) if !write && e.kind() == ErrorKind::NotFound => {
            return Connection::open_in_memory().map_err(|_| UNAVAILABLE);
        }
        _ => return Err(UNAVAILABLE),
    }
    let name = format!("{}.sqlite", Archive::digest(plugin.as_bytes()));
    let path = directory.join(&name);
    // Only rollback journals are supported. Reject orphan sidecars before
    // creating an empty file so they cannot participate in recovery.
    let exists = check_file(&path)?;
    for suffix in ["-journal", "-wal", "-shm"] {
        if check_file(&directory.join(format!("{name}{suffix}")))?
            && (!exists || suffix != "-journal")
        {
            return Err(UNAVAILABLE);
        }
    }
    if !exists {
        if !write {
            return Connection::open_in_memory().map_err(|_| UNAVAILABLE);
        }
        if !create {
            return Err(UNAVAILABLE);
        }
        let mut options = fs::OpenOptions::new();
        options.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        options.open(&path).map_err(|_| UNAVAILABLE)?;
    }
    let access = if write {
        OpenFlags::SQLITE_OPEN_READ_WRITE
    } else {
        OpenFlags::SQLITE_OPEN_READ_ONLY
    };
    Connection::open_with_flags(path, access | OpenFlags::SQLITE_OPEN_NOFOLLOW)
        .map_err(|_| UNAVAILABLE)
}

fn configure(db: &Connection, write: bool) -> rusqlite::Result<()> {
    db.busy_timeout(LOCK_TIMEOUT)?;
    let start = Instant::now();
    db.progress_handler(CHECK_INTERVAL, Some(move || start.elapsed() > QUERY_BUDGET));
    db.set_limit(Limit::SQLITE_LIMIT_LENGTH, MAX_ROW);
    db.execute_batch(
        "PRAGMA trusted_schema=OFF; PRAGMA temp_store=MEMORY; PRAGMA secure_delete=ON;",
    )?;
    if write {
        let page_size: u64 = db.query_row("PRAGMA page_size", [], |r| r.get(0))?;
        let pages = MAX_FILE
            .checked_div(page_size)
            .ok_or(rusqlite::Error::InvalidQuery)?;
        db.pragma_update(None, "max_page_count", pages)?;
    }
    Ok(())
}

// A pre-existing database must have exactly this schema. In particular, no
// triggers, views or virtual tables can redirect a mutation to another scope.
fn schema(db: &Connection, write: bool) -> Result<bool> {
    let mut query = db
        .prepare("SELECT sql FROM sqlite_schema ORDER BY name LIMIT 4")
        .map_err(|_| UNAVAILABLE)?;
    let definitions = query
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(|_| UNAVAILABLE)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|_| UNAVAILABLE)?;
    if definitions.is_empty() {
        if !write {
            return Ok(false);
        }
        for table in [IDENTITY, RECORDS, REVISIONS] {
            db.execute(table, []).map_err(|_| UNAVAILABLE)?;
        }
        db.execute(
            "INSERT INTO identity VALUES(1,lower(hex(randomblob(32))))",
            [],
        )
        .map_err(|_| UNAVAILABLE)?;
    } else if definitions != [IDENTITY, RECORDS, REVISIONS] {
        return Err(UNAVAILABLE);
    }
    Ok(true)
}

// A fresh database at the same absolute path must reject earlier exports.
fn backup_binding(db: &Connection, partition: &Partition<'_>) -> Result<String> {
    let nonce: String = db
        .query_row("SELECT nonce FROM identity WHERE id=1", [], |r| r.get(0))
        .map_err(|_| UNAVAILABLE)?;
    if !work_plugin_api::is_digest(&nonce) {
        return Err(UNAVAILABLE);
    }
    Ok(Archive::digest(
        format!("{nonce}{}", partition.binding).as_bytes(),
    ))
}

// SQLite serializes transactions, but the create-new check and journal
// validation happen before a connection exists. Serialize that whole lifetime
// for one local plugin only. Dead entries must not retain plugin registrations.
fn database_lock(root: &Path, plugin: &str) -> Result<Arc<Mutex<()>>> {
    type Locks = BTreeMap<(PathBuf, String), Weak<Mutex<()>>>;
    static LOCKS: Mutex<Locks> = Mutex::new(BTreeMap::new());
    let mut locks = LOCKS.lock().map_err(|_| UNAVAILABLE)?;
    locks.retain(|_, weak| weak.strong_count() != 0);
    let slot = locks
        .entry((root.to_owned(), plugin.to_owned()))
        .or_default();
    if let Some(lock) = slot.upgrade() {
        return Ok(lock);
    }
    let lock = Arc::new(Mutex::new(()));
    *slot = Arc::downgrade(&lock);
    Ok(lock)
}

fn revision(tx: &Connection, binding: &str) -> Result<u64> {
    let version: u64 = tx
        .query_row(
            "SELECT version FROM revisions WHERE binding=?1",
            [binding],
            |r| r.get(0),
        )
        .optional()
        .map_err(|_| UNAVAILABLE)?
        .unwrap_or(0);
    if version > MAX_VERSION {
        return Err(UNAVAILABLE);
    }
    Ok(version)
}

// A single encrypted object hides user-supplied keys as well as values. Its
// partition is separate from both the public JSON records and configuration.
pub(super) fn vault(
    root: &Path,
    partition: &Partition<'_>,
    request: super::vault::Request,
    cipher: &dyn super::VaultCipher,
) -> Result<Value> {
    use super::vault::Request;
    let id = &partition.record.manifest.id;
    let write = !matches!(request, Request::Read);
    let lock = database_lock(root, id)?;
    let _guard = lock.lock().map_err(|_| UNAVAILABLE)?;
    let mut db = open(root, id, write)?;
    configure(&db, write).map_err(|_| UNAVAILABLE)?;
    let mode = if write {
        TransactionBehavior::Immediate
    } else {
        TransactionBehavior::Deferred
    };
    let tx = db
        .transaction_with_behavior(mode)
        .map_err(|_| UNAVAILABLE)?;
    let empty = json!({"version":0,"found":false,"value":null});
    if !schema(&tx, write)? {
        return Ok(empty);
    }
    let version = revision(&tx, &partition.binding)?;
    let stored = tx
        .query_row(
            "SELECT value FROM records WHERE binding=?1 AND key=?2",
            params![partition.binding, DOCUMENT],
            |row| row.get::<_, String>(0),
        )
        .optional()
        .map_err(|_| UNAVAILABLE)?;
    if version == 0 && stored.is_some() {
        return Err(UNAVAILABLE);
    }
    let binding = backup_binding(&tx, partition)?;
    // A missing key must never be regenerated under another scope's account.
    let account = Archive::digest(format!("vault-v1/{binding}").as_bytes());
    let unlock = |text: &str| {
        let encrypted: String = serde_json::from_str(text).map_err(|_| UNAVAILABLE)?;
        cipher
            .open(&account, &binding, version, &encrypted)
            .filter(super::vault::valid)
            .ok_or(UNAVAILABLE)
    };
    let output = match request {
        Request::Read => {
            let value = stored.as_deref().map(unlock).transpose()?;
            json!({"version":version,"found":value.is_some(),"value":value})
        }
        Request::Write(expected, value) => {
            if version != expected {
                return Err(CONFLICT);
            }
            if let Some(existing) = stored.as_deref() {
                unlock(existing)?;
            }
            let encrypted = cipher
                .seal(&account, &binding, version + 1, &value, stored.is_none())
                .filter(|s| !s.is_empty() && s.len() < MAX_ROW as usize)
                .ok_or(UNAVAILABLE)?;
            apply(
                &tx,
                &partition.binding,
                version,
                Commit {
                    expected_version: expected,
                    changes: vec![Change::Put {
                        key: DOCUMENT.into(),
                        value: Value::String(encrypted),
                    }],
                },
            )?
        }
        Request::Clear(expected) => {
            if stored.is_none() {
                return Err(CONFLICT);
            }
            apply(
                &tx,
                &partition.binding,
                version,
                Commit {
                    expected_version: expected,
                    changes: vec![Change::Remove {
                        key: DOCUMENT.into(),
                        delete: true,
                    }],
                },
            )?
        }
    };
    tx.commit().map_err(|_| UNAVAILABLE)?;
    Ok(output)
}

pub(super) fn dispatch(
    root: &Path,
    partition: &Partition<'_>,
    operation: Operation,
) -> Result<Value> {
    let write = matches!(operation, Operation::Write(..) | Operation::Export(_));
    let id = &partition.record.manifest.id;
    let lock = database_lock(root, id)?;
    let _guard = lock.lock().map_err(|_| UNAVAILABLE)?;
    let mut db = open(root, id, write)?;
    configure(&db, write).map_err(|_| UNAVAILABLE)?;
    let mode = if write {
        TransactionBehavior::Immediate
    } else {
        TransactionBehavior::Deferred
    };
    let tx = db
        .transaction_with_behavior(mode)
        .map_err(|_| UNAVAILABLE)?;
    let ready = schema(&tx, write)?;
    let version = if ready {
        revision(&tx, &partition.binding)?
    } else {
        0
    };
    let reader = ready.then_some(&*tx);
    let reply = match operation {
        Operation::List { after, limit } => {
            list(reader, &partition.binding, version, &after, limit)?
        }
        Operation::Get(key) => {
            let (found, value) = get(reader, partition, &key)?;
            json!({"version":version,"found":found,"value":value})
        }
        Operation::Export(keys) => {
            let mut values = Vec::new();
            for key in keys {
                let (_, value) = get(reader, partition, &key)?;
                values.push(json!({"key":key,"value":value}));
            }
            json!({"version":version,"backup":{"format":BACKUP_FORMAT,"binding":backup_binding(&tx, partition)?,"values":values}})
        }
        Operation::Write(commit, source) => {
            if let Some(source) = source {
                if source != backup_binding(&tx, partition)? {
                    return Err(super::INVALID);
                }
            }
            apply(&tx, &partition.binding, version, commit)?
        }
    };
    tx.commit().map_err(|_| UNAVAILABLE)?;
    Ok(reply)
}

fn get(db: Option<&Connection>, partition: &Partition<'_>, key: &str) -> Result<(bool, Value)> {
    let stored = match db {
        None => None,
        Some(db) => db
            .query_row(
                "SELECT value FROM records WHERE binding=?1 AND key=?2",
                params![partition.binding, key],
                |r| r.get::<_, String>(0),
            )
            .optional()
            .map_err(|_| UNAVAILABLE)?,
    };
    let found = stored.is_some();
    let value = match stored {
        Some(text) => serde_json::from_str(&text).map_err(|_| UNAVAILABLE)?,
        None if partition.config => partition.setting(key)?.initial(),
        None => Value::Null,
    };
    if !bounded(&value, super::MAX_DEPTH) {
        return Err(UNAVAILABLE);
    }
    partition.validate(key, &value)?;
    Ok((found, value))
}

fn list(
    db: Option<&Connection>,
    binding: &str,
    version: u64,
    after: &str,
    limit: usize,
) -> Result<Value> {
    let mut keys = Vec::new();
    if let Some(db) = db {
        let mut query = db
            .prepare("SELECT key FROM records WHERE binding=?1 AND key>?2 ORDER BY key LIMIT ?3")
            .map_err(|_| UNAVAILABLE)?;
        keys = query
            .query_map(params![binding, after, limit + 1], |r| {
                r.get::<_, String>(0)
            })
            .map_err(|_| UNAVAILABLE)?
            .collect::<rusqlite::Result<_>>()
            .map_err(|_| UNAVAILABLE)?;
        if !keys.iter().all(|k| key_ok(k)) {
            return Err(UNAVAILABLE);
        }
    }
    let next = if keys.len() > limit {
        keys.truncate(limit);
        keys.last()
    } else {
        None
    };
    Ok(json!({"version":version,"keys":keys,"next":next}))
}

fn apply(db: &Connection, binding: &str, version: u64, commit: Commit) -> Result<Value> {
    if version != commit.expected_version {
        return Err(CONFLICT);
    }
    for change in commit.changes {
        match change {
            Change::Put { key, value } => db.execute(
                "INSERT OR REPLACE INTO records(binding,key,value) VALUES(?1,?2,?3)",
                params![binding, key, value.to_string()],
            ),
            Change::Remove { key, .. } => db.execute(
                "DELETE FROM records WHERE binding=?1 AND key=?2",
                params![binding, key],
            ),
        }
        .map_err(|_| UNAVAILABLE)?;
    }
    let (count, bytes): (usize, usize) = db
        .query_row(
            "SELECT count(*), coalesce(sum(length(CAST(key AS BLOB)) +
                    length(CAST(value AS BLOB))), 0) FROM records",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(|_| UNAVAILABLE)?;
    if count > MAX_RECORDS || bytes > MAX_BYTES {
        return Err(LIMIT);
    }
    let next = version + 1;
    db.execute(
        "INSERT OR REPLACE INTO revisions(binding,version) VALUES(?1,?2)",
        params![binding, next],
    )
    .map_err(|_| UNAVAILABLE)?;
    Ok(json!({"version":next}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quota_failure_rolls_back_every_change_across_partitions() {
        let mut db = Connection::open_in_memory().unwrap();
        configure(&db, true).unwrap();
        schema(&db, true).unwrap();
        db.execute(
            "WITH RECURSIVE seq(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM seq WHERE n<?1)
                    INSERT INTO records SELECT 'another',cast(n AS TEXT),'true' FROM seq",
            [MAX_RECORDS - 1],
        )
        .unwrap();
        let commit = Commit {
            expected_version: 0,
            changes: vec![
                Change::Put {
                    key: "a".into(),
                    value: json!(true),
                },
                Change::Put {
                    key: "b".into(),
                    value: json!(true),
                },
            ],
        };
        {
            let tx = db.transaction().unwrap();
            assert_eq!(apply(&tx, "current", 0, commit).unwrap_err(), LIMIT);
        }
        let count: usize = db
            .query_row(
                "SELECT count(*) FROM records WHERE binding='current'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(count, 0);
        assert!(schema(&db, false).unwrap());
    }
}
