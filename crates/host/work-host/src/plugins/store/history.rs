//! Optional local TAR cache. Only registry predecessors can name a preview or deletion.
//! All operations run under the registry lock. No paths come from the caller.
use super::{
    Archive, BTreeSet, File, MAX_ARCHIVE_BYTES, MAX_PREDECESSORS, Path, PathBuf, Pending, Read,
    Record, Store, archive_path, canonical_plugin_id, fs, is_digest, lock, settings_directory,
    write_settings,
};
use crate::plugins::{Preferences, UpdatePolicy};

const HISTORY: &str = "gpui-plugin-history";
const MAX_PER_PLUGIN: usize = 3;
const MAX_FILES: usize = 12;
const MAX_TOTAL: u64 = 4 * MAX_ARCHIVE_BYTES as u64;
const UNAVAILABLE: &str = "plugin_archive_history_unavailable";

fn plain(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Windows FILE_ATTRIBUTE_REPARSE_POINT also covers directory junctions.
        if metadata.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    !metadata.is_symlink()
}

pub(super) fn plain_directory(path: &Path) -> bool {
    path.symlink_metadata()
        .is_ok_and(|m| plain(&m) && m.is_dir())
}

fn regular(path: &Path) -> Option<fs::Metadata> {
    let meta = path.symlink_metadata().ok()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.nlink() != 1 {
            return None;
        }
    }
    (meta.is_file() && plain(&meta)).then_some(meta)
}

fn read_verified(path: &Path, digest: &str) -> Option<Vec<u8>> {
    if !plain_directory(path.parent()?) || regular(path)?.len() > MAX_ARCHIVE_BYTES as u64 {
        return None;
    }
    let mut options = File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let file = options.open(path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || !plain(&meta) || meta.len() > MAX_ARCHIVE_BYTES as u64 {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(MAX_ARCHIVE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() <= MAX_ARCHIVE_BYTES && Archive::digest(&bytes) == digest).then_some(bytes)
}

fn owner(id: &str) -> String {
    Archive::digest(canonical_plugin_id(id).as_bytes())
}

fn name(record: &Record, digest: &str) -> Option<String> {
    if !is_digest(digest) || record.development || digest == record.sha256 {
        return None;
    }
    // Hash the optional source including the None/Some distinction. No local
    // paths, index URLs or plugin-supplied identifiers appear in filenames.
    let source = Archive::digest(&serde_json::to_vec(&record.source).ok()?);
    Some(format!(
        "{}-{source}-{digest}.tar",
        owner(&record.manifest.id)
    ))
}

fn candidates(record: &Record) -> impl Iterator<Item = (&str, String)> {
    let current = semver::Version::parse(&record.manifest.version).ok();
    record
        .data_predecessors
        .iter()
        .take(MAX_PREDECESSORS)
        .filter_map(move |(v, digest)| {
            let version = semver::Version::parse(v).ok()?;
            if !version.cmp_precedence(current.as_ref()?).is_lt() {
                return None;
            }
            Some((digest.as_str(), name(record, digest)?))
        })
}

struct Entry {
    owner: String,
    path: PathBuf,
    size: u64,
    modified: std::time::SystemTime,
}

// Never traverse subdirectories or delete unknown files in the cache directory.
fn entries(root: &Path) -> Option<Vec<Entry>> {
    if !plain_directory(root) {
        return None;
    }
    let mut found = Vec::new();
    for item in fs::read_dir(root).ok()? {
        let path = item.ok()?.path();
        let Some(stem) = path
            .file_name()?
            .to_str()
            .and_then(|s| s.strip_suffix(".tar"))
        else {
            continue;
        };
        let mut parts = stem.split('-');
        let Some(id) = parts.next().filter(|s| is_digest(s)) else {
            continue;
        };
        if !parts.next().is_some_and(is_digest)
            || !parts.next().is_some_and(is_digest)
            || parts.next().is_some()
        {
            continue;
        }
        let Some(meta) = regular(&path) else { continue };
        if found.len() >= MAX_FILES {
            return None;
        }
        found.push(Entry {
            owner: id.into(),
            path,
            size: meta.len(),
            modified: meta.modified().ok()?,
        });
    }
    found.sort_by_key(|entry| entry.modified);
    Some(found)
}

pub(super) fn purge(directory: &Path, id: &str) {
    let owner = owner(id);
    if let Some(files) = entries(&directory.join(HISTORY)) {
        for file in files.into_iter().filter(|f| f.owner == owner) {
            let _ = fs::remove_file(file.path);
        }
    }
}

fn save(root: &Path, id: &str, path: &Path, bytes: &[u8]) -> Option<()> {
    if !plain_directory(root) {
        fs::create_dir(root).ok()?;
    }
    let mut files = entries(root)?;
    if bytes.is_empty() || bytes.len() > MAX_ARCHIVE_BYTES || path.symlink_metadata().is_ok() {
        return None;
    }
    let owner = owner(id);
    let mut total = files
        .iter()
        .try_fold(bytes.len() as u64, |sum, e| sum.checked_add(e.size))?;
    loop {
        let mut own = files.iter().enumerate().filter(|(_, f)| f.owner == owner);
        let index = if own.clone().count() >= MAX_PER_PLUGIN {
            own.next()?.0
        } else if total > MAX_TOTAL || files.len() >= MAX_FILES {
            0
        } else {
            break;
        };
        let old = files.remove(index);
        fs::remove_file(old.path).ok()?;
        total -= old.size;
    }
    write_settings(path, bytes).ok()
}

pub(super) fn after_commit(directory: &Path, pending: &Pending) {
    let Some(previous) = &pending.prior else {
        // A fresh registration must never inherit remnants of an earlier install.
        purge(directory, &pending.plugin_id);
        return;
    };
    if previous.development {
        return;
    }
    let Some(current) = pending
        .store
        .records
        .iter()
        .find(|r| r.sha256 == pending.sha256)
    else {
        return;
    };
    if previous.source != current.source
        || previous.manifest.id != current.manifest.id
        || (current.data_predecessors.is_empty() && !previous.data_predecessors.is_empty())
    {
        purge(directory, &previous.manifest.id);
        return;
    }
    if pending.retired.is_none() {
        return;
    }
    // Rollback retires the cached copy of the now active TAR, never the active
    // path itself. A subsequent installation cannot reuse an unrelated history.
    let root = directory.join(HISTORY);
    let eligible: Vec<_> = candidates(current).collect();
    if let Some(files) = entries(&root) {
        let key = owner(&pending.plugin_id);
        for file in files.into_iter().filter(|f| f.owner == key) {
            if !eligible
                .iter()
                .any(|(_, name)| root.join(name) == file.path)
            {
                let _ = fs::remove_file(file.path);
            }
        }
    }
    let Some((_, target)) = eligible.iter().find(|(hash, _)| *hash == previous.sha256) else {
        return;
    };
    if Preferences::load_at(directory).is_ok_and(|prefs| prefs.archive_history())
        && let Ok(path) = archive_path(directory, &previous.sha256)
        && let Some(bytes) = read_verified(&path, &previous.sha256)
    {
        // Only bytes matching the prior validated registration may be retained.
        let _ = save(&root, &pending.plugin_id, &root.join(target), &bytes);
    }
}

impl Store {
    /// Blocking metadata-only scan. Never opens a TAR. Missing caches are empty.
    pub fn cached_archive_digests(revision: u64) -> Result<BTreeSet<String>, String> {
        Self::cached_archive_digests_at(&settings_directory()?, revision)
    }

    fn cached_archive_digests_at(
        directory: &Path,
        revision: u64,
    ) -> Result<BTreeSet<String>, String> {
        let _lock = lock(directory)?;
        let store = Self::load_at(directory)?;
        if store.revision != revision {
            return Err(UNAVAILABLE.into());
        }
        let root = directory.join(HISTORY);
        if root
            .symlink_metadata()
            .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
        {
            return Ok(BTreeSet::new());
        }
        let files = entries(&root).ok_or(UNAVAILABLE)?;
        Ok(store
            .records
            .iter()
            .flat_map(candidates)
            .filter(|(_, name)| {
                files.iter().any(|e| {
                    e.path == root.join(name) && e.size > 0 && e.size <= MAX_ARCHIVE_BYTES as u64
                })
            })
            .map(|(digest, _)| digest.to_owned())
            .collect())
    }

    fn history_target(
        &self,
        directory: &Path,
        previous: &Record,
        revision: u64,
        digest: &str,
    ) -> Result<PathBuf, String> {
        let current = self
            .records
            .iter()
            .find(|r| r.manifest.id == previous.manifest.id)
            .ok_or(UNAVAILABLE)?;
        if self.revision != revision
            || previous.development
            || current.source != previous.source
            || current.sha256 != previous.sha256
            || current.data_predecessors != previous.data_predecessors
            || current.enabled != previous.enabled
            || current.inspector_grants != previous.inspector_grants
            || current.manifest.version != previous.manifest.version
        {
            return Err(UNAVAILABLE.into());
        }
        let (_, filename) = candidates(current)
            .find(|(hash, _)| *hash == digest)
            .ok_or(UNAVAILABLE)?;
        let root = directory.join(HISTORY);
        if !plain_directory(&root) {
            return Err(UNAVAILABLE.into());
        }
        Ok(root.join(filename))
    }

    /// Load one previous registration for review only. The caller must still
    /// request new grants and confirm through `Store::rollback_archive`.
    pub fn read_cached_archive(
        previous: &Record,
        revision: u64,
        preference_revision: u64,
        digest: &str,
        host_version: &str,
    ) -> Result<(Archive, Vec<u8>), String> {
        Self::read_cached_archive_at(
            &settings_directory()?,
            previous,
            revision,
            preference_revision,
            digest,
            host_version,
        )
    }

    fn read_cached_archive_at(
        directory: &Path,
        previous: &Record,
        revision: u64,
        preference_revision: u64,
        digest: &str,
        host_version: &str,
    ) -> Result<(Archive, Vec<u8>), String> {
        let _lock = lock(directory)?;
        let prefs = Preferences::load_at(directory)?;
        if !previous.enabled
            || prefs.revision() != preference_revision
            || !prefs.archive_history()
            || prefs.safe_mode()
            || prefs.update_policy(&previous.manifest.id) == UpdatePolicy::Pinned
        {
            return Err(UNAVAILABLE.into());
        }
        let path =
            Self::load_at(directory)?.history_target(directory, previous, revision, digest)?;
        let bytes = read_verified(&path, digest).ok_or(UNAVAILABLE)?;
        let archive = Archive::parse(&bytes, host_version).map_err(|_| UNAVAILABLE)?;
        if !previous.permits_rollback(&archive) {
            return Err(UNAVAILABLE.into());
        }
        Ok((archive, bytes))
    }

    /// Forget only the selected predecessor, even if retention has since been
    /// disabled. The active registration, TAR, grants and plugin data stay intact.
    pub fn forget_cached_archive(
        previous: &Record,
        revision: u64,
        digest: &str,
    ) -> Result<(), String> {
        Self::forget_cached_archive_at(&settings_directory()?, previous, revision, digest)
    }

    fn forget_cached_archive_at(
        directory: &Path,
        previous: &Record,
        revision: u64,
        digest: &str,
    ) -> Result<(), String> {
        let _lock = lock(directory)?;
        let path =
            Self::load_at(directory)?.history_target(directory, previous, revision, digest)?;
        regular(&path).ok_or(UNAVAILABLE)?;
        fs::remove_file(path).map_err(|_| UNAVAILABLE.into())
    }
}

#[cfg(test)]
#[path = "history_tests.rs"]
mod tests;
