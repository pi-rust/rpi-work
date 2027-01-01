//! The operator selects one JSON file. Its only file references are adjacent TAR basenames.
use super::{Archive, HOST_VERSION, Version, canonical_plugin_id, is_plugin_id};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs::File,
    io::{self, Read},
    path::{Component, Path, PathBuf},
};
use work_plugin_api::{MAX_MANIFEST_BYTES, is_digest};

// Kit v1 limits bound the graph and the entire in-memory batch, including TAR padding.
pub(super) const MAX_PACKAGES: usize = 24;
const MAX_TAR: usize = 1024 * 1024;
const MAX_NAME: usize = 128;
const INVALID: &str = "plugin_kit_invalid_lock";
const PATH: &str = "plugin_kit_local_file_required";

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Lock {
    schema_version: u8,
    pub packages: Vec<Pin>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Pin {
    pub id: String,
    pub archive: String,
    pub version: String,
    pub sha256: String,
    pub stage: u8,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    requires: Vec<String>,
}

impl Lock {
    pub fn read(path: &Path) -> Result<Self, &'static str> {
        let bytes = read_file(path, MAX_MANIFEST_BYTES).map_err(|_| PATH)?;
        // Derived struct decoders also accept positional arrays. Decode the original
        // bytes directly for duplicate-field detection, then enforce object shapes.
        let lock: Self = serde_json::from_slice(&bytes).map_err(|_| INVALID)?;
        let value: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_| INVALID)?;
        if !value["packages"]
            .as_array()
            .is_some_and(|rows| rows.iter().all(serde_json::Value::is_object))
            || lock.schema_version != 1
            || !(1..=MAX_PACKAGES).contains(&lock.packages.len())
        {
            return Err(INVALID);
        }
        let mut ids = BTreeSet::new();
        let mut names = BTreeSet::new();
        let mut hashes = BTreeSet::new();
        let mut stages = BTreeSet::new();
        for pin in &lock.packages {
            if !is_plugin_id(&pin.id)
                || Version::parse(&pin.version).is_err()
                || !is_digest(&pin.sha256)
                || pin.stage == 0
                || !archive_name(&pin.archive)
            {
                return Err(INVALID);
            }
            if !ids.insert(canonical_plugin_id(&pin.id))
                || !names.insert(pin.archive.to_ascii_lowercase())
                || !hashes.insert(&pin.sha256)
            {
                return Err("plugin_kit_duplicate_choose_one_pin");
            }
            stages.insert(pin.stage);
            let mut required = BTreeSet::new();
            for id in &pin.requires {
                if !required.insert(id)
                    || !lock
                        .packages
                        .iter()
                        .any(|other| other.id == *id && other.stage < pin.stage)
                {
                    return Err("plugin_kit_pin_dependency_in_earlier_stage");
                }
            }
        }
        if stages.len() != usize::from(*stages.last().ok_or(INVALID)?) {
            return Err("plugin_kit_use_consecutive_stages");
        }
        Ok(lock)
    }
}

fn archive_name(name: &str) -> bool {
    let Some(base) = name.strip_suffix(".tar") else {
        return false;
    };
    let stem = base
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    name.len() <= MAX_NAME
        && base.starts_with(|c: char| c.is_ascii_alphanumeric())
        && !base.ends_with('.')
        && !base.contains("..")
        && base
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b))
        && !matches!(stem.as_str(), "CON" | "AUX" | "PRN" | "NUL")
        && !matches!(
            stem.as_bytes(),
            [b'C', b'O', b'M', b'0'..=b'9'] | [b'L', b'P', b'T', b'0'..=b'9']
        )
}

impl Pin {
    pub fn load(&self, path: &Path) -> Result<(Archive, Vec<u8>), &'static str> {
        let bytes =
            read_file(&path.with_file_name(&self.archive), MAX_TAR).map_err(|_| "localArchive")?;
        if Archive::digest(&bytes) != self.sha256 {
            return Err("digestMismatch");
        }
        let archive =
            Archive::parse(&bytes, HOST_VERSION).map_err(|_| "invalidOrIncompatibleArchive")?;
        let manifest = archive.manifest();
        if manifest.id != self.id || manifest.version != self.version {
            return Err("identityMismatch");
        }
        Ok((archive, bytes))
    }
}

pub(super) fn selected(name: &str) -> Result<PathBuf, &'static str> {
    let path = Path::new(name);
    if name.starts_with(['-', '\\'])
        || name.starts_with("//")
        || path.extension() != Some(std::ffi::OsStr::new("json"))
        || name.contains("://")
        || name.chars().any(char::is_control)
        || path.components().any(|part| {
            part == Component::ParentDir
                || matches!(part, Component::Normal(s) if s.to_string_lossy().contains(':'))
        })
    {
        return Err(PATH);
    }
    #[cfg(windows)]
    if path.has_root() != path.is_absolute() || (!path.is_absolute() && name.contains(':')) {
        return Err(PATH);
    }
    #[cfg(not(windows))]
    if name.contains('\\') {
        return Err(PATH);
    }
    let path = std::env::current_dir().map_err(|_| PATH)?.join(path);
    Ok(path.components().collect())
}

fn read_file(path: &Path, limit: usize) -> io::Result<Vec<u8>> {
    let file = open(path)?;
    let meta = file.metadata()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.nlink() != 1 {
            return Err(io::ErrorKind::InvalidData.into());
        }
    }
    if !meta.is_file() || meta.len() > limit as u64 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut bytes = Vec::new();
    file.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 != meta.len() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(bytes)
}

#[cfg(target_os = "macos")]
fn open(path: &Path) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    // Darwin fcntl.h, O_NOFOLLOW_ANY refuses symlinks in every component.
    const NOFOLLOW_ANY: i32 = 0x2000_0000;
    const NONBLOCK: i32 = 0x0004;
    const NOCTTY: i32 = 0x0002_0000;
    File::options()
        .read(true)
        .custom_flags(NOFOLLOW_ANY | NONBLOCK | NOCTTY)
        .open(path)
}

#[cfg(target_os = "linux")]
fn open(path: &Path) -> io::Result<File> {
    use std::os::{fd::AsRawFd, unix::fs::OpenOptionsExt};
    // Linux fcntl.h. Keep the parent open while selecting each single component.
    const NOFOLLOW: i32 = 0o400_000;
    const NONBLOCK: i32 = 0o4000;
    const NOCTTY: i32 = 0o400;
    const DIRECTORY: i32 = 0o200_000;
    let mut parent = File::open("/")?;
    let mut parts = path.components().skip(1).peekable();
    while let Some(part) = parts.next() {
        let Component::Normal(name) = part else {
            return Err(io::ErrorKind::InvalidInput.into());
        };
        let child = PathBuf::from(format!("/proc/self/fd/{}", parent.as_raw_fd())).join(name);
        let flags = if parts.peek().is_some() {
            DIRECTORY
        } else {
            NONBLOCK | NOCTTY
        };
        parent = File::options()
            .read(true)
            .custom_flags(NOFOLLOW | flags)
            .open(child)?;
    }
    Ok(parent)
}

#[cfg(windows)]
fn open(path: &Path) -> io::Result<File> {
    use std::{
        os::windows::fs::{MetadataExt, OpenOptionsExt},
        path::Prefix,
    };
    // CreateFileW opens reparse points themselves and denies parent rename/delete.
    const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    const BACKUP_SEMANTICS: u32 = 0x0200_0000;
    const REPARSE_POINT: u32 = 0x400;
    const SHARE_READ_WRITE: u32 = 3;
    if !matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut handles = Vec::new();
    for part in path.ancestors().collect::<Vec<_>>().into_iter().rev() {
        let handle = File::options()
            .read(true)
            .share_mode(SHARE_READ_WRITE)
            .custom_flags(OPEN_REPARSE_POINT | BACKUP_SEMANTICS)
            .open(part)?;
        let meta = handle.metadata()?;
        if meta.file_attributes() & REPARSE_POINT != 0 || meta.is_dir() != (part != path) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        handles.push(handle);
    }
    handles
        .pop()
        .ok_or_else(|| io::ErrorKind::InvalidInput.into())
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
fn open(_: &Path) -> io::Result<File> {
    Err(io::ErrorKind::Unsupported.into())
}
