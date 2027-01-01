//! Offline distribution for a single workspace. Only the reviewed inner TAR
//! enters the plugin registry. Companion files are never executed on import.
use super::{MAX_BYTES, MAX_FILES, Spec, config_dir, location, verify};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{self, BufReader, Read, Seek, SeekFrom},
    os::unix::{fs::OpenOptionsExt, fs::PermissionsExt},
    path::{Path, PathBuf},
};
use tempfile::TempDir;
use work_host::plugins::catalog::market::WorkspaceDownload;
use work_plugin_api::{Archive, Contribution, LAUNCH_WORKSPACE, MAX_ARCHIVE_BYTES, UiSlot};
use zip::ZipArchive;

// One standard ZIP, bounded independently of the TAR parser and runtime budget.
// The producer writes no ZIP64, comments, directory entries, or extra volumes.
const MAX_ZIP: u64 = 512 * 1024 * 1024;
const MAX_EXTRA: usize = 16;
const MAX_DOCUMENT: u64 = 1024 * 1024;
const END_RECORD: i64 = 22;
const INVALID: &str = "workspace_zip_invalid";
const CHANGED: &str = "workspace_zip_changed";
const MISMATCH: &str = "workspace_runtime_mismatch";
const IO: &str = "workspace_runtime_io";

type Bundle = ZipArchive<BufReader<File>>;

pub(in crate::shell) struct WorkspaceZip {
    path: PathBuf,
    digest: String,
    // Keeps a downloaded temporary ZIP alive for exactly the preview lifetime.
    download: Option<WorkspaceDownload>,
    id: String,
    runtime: String,
    pub(in crate::shell) size: u64,
    pub(in crate::shell) files: usize,
}

pub(in crate::shell) struct Prepared {
    _dir: TempDir,
    payload: PathBuf,
    config: PathBuf,
    id: String,
    runtime: String,
}

fn invalid<T>(_: T) -> &'static str {
    INVALID
}

fn open_zip(path: &Path) -> Result<(Bundle, String), &'static str> {
    let mut file = File::options()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .map_err(invalid)?;
    let meta = file.metadata().map_err(invalid)?;
    if !meta.is_file() || meta.len() > MAX_ZIP {
        return Err(INVALID);
    }
    // Bound the entry count before the ZIP decoder allocates its index.
    file.seek(SeekFrom::End(-END_RECORD)).map_err(invalid)?;
    let mut end = [0; END_RECORD as usize];
    file.read_exact(&mut end).map_err(invalid)?;
    let count = usize::from(u16::from_le_bytes([end[10], end[11]]));
    if &end[..8] != b"PK\x05\x06\0\0\0\0"
        || end[8..10] != end[10..12]
        || end[20..] != [0, 0]
        || !(1..=MAX_FILES + MAX_EXTRA).contains(&count)
    {
        return Err(INVALID);
    }
    file.rewind().map_err(invalid)?;
    let mut sha = Sha256::new();
    if io::copy(&mut Read::by_ref(&mut file).take(MAX_ZIP + 1), &mut sha).map_err(invalid)?
        != meta.len()
    {
        return Err(CHANGED);
    }
    file.rewind().map_err(invalid)?;
    let mut zip = ZipArchive::new(BufReader::new(file)).map_err(invalid)?;
    if zip.offset() != 0 || zip.len() != count || zip.has_duplicate_names() {
        return Err(INVALID);
    }
    zip.validate_header_consistency().map_err(invalid)?;
    Ok((zip, format!("{:x}", sha.finalize())))
}

fn valid_name(name: &str) -> bool {
    name.len() <= 4096
        && !name.contains(['\\', ':'])
        && !name.contains(char::is_control)
        && name
            .split('/')
            .all(|part| !part.is_empty() && part.len() <= 255 && !part.ends_with(['.', ' ']))
}

fn read_entry(zip: &mut Bundle, index: usize, limit: usize) -> Result<Vec<u8>, &'static str> {
    let entry = zip.by_index(index).map_err(invalid)?;
    let size = entry.size();
    if size > limit as u64 {
        return Err(INVALID);
    }
    let mut bytes = Vec::new();
    entry
        .take(size + 1)
        .read_to_end(&mut bytes)
        .map_err(invalid)?;
    if bytes.len() as u64 != size {
        return Err(INVALID);
    }
    Ok(bytes)
}

impl WorkspaceZip {
    pub(in crate::shell) fn runtime_digest(archive: &Archive) -> Result<String, String> {
        let manifest = archive.manifest();
        let panel = archive.inspector_bundle().ok_or(INVALID)?;
        if !panel
            .actions()
            .values()
            .any(|a| a.capability == LAUNCH_WORKSPACE && a.local_only)
        {
            return Err(INVALID.into());
        }
        let html = manifest
            .contributions
            .iter()
            .find_map(|c| match c {
                Contribution::Ui {
                    id,
                    slot: UiSlot::InspectorTabs,
                    ..
                } => panel.html(id),
                _ => None,
            })
            .ok_or(INVALID)?;
        let spec = Spec::parse(html).ok_or("workspace_zip_platform")?;
        Ok(spec.sha256)
    }

    pub(in crate::shell) fn downloaded(
        download: WorkspaceDownload,
        expected: &[u8],
        host: &str,
    ) -> Result<Self, String> {
        let (_, bytes, mut checked) = Self::read(download.path(), host)?;
        if bytes != expected || !download.matches(&checked.digest, checked.files, checked.size) {
            return Err(MISMATCH.into());
        }
        checked.download = Some(download);
        Ok(checked)
    }

    pub(in crate::shell) fn download(&self) -> Option<&WorkspaceDownload> {
        self.download.as_ref()
    }

    pub(in crate::shell) fn digest(&self) -> &str {
        &self.digest
    }

    pub(in crate::shell) fn read(
        path: &Path,
        host: &str,
    ) -> Result<(Archive, Vec<u8>, Self), String> {
        let (mut zip, digest) = open_zip(path)?;
        let mut root = None;
        let mut names = HashSet::new();
        let (mut files, mut size) = (0usize, 0u64);
        let (mut tar, mut sum, mut runtime_sum) = (None, None, None);
        for index in 0..zip.len() {
            let entry = zip.by_index_raw(index).map_err(invalid)?;
            let name = std::str::from_utf8(entry.name_raw()).map_err(invalid)?;
            if !valid_name(name)
                || entry.name().map_err(invalid)? != name
                || !entry.is_file()
                || entry.encrypted()
                || entry
                    .unix_mode()
                    .is_some_and(|m| !matches!(m & 0o170000, 0 | 0o100000))
                || !names.insert(name.to_lowercase())
            {
                return Err(INVALID.into());
            }
            let (folder, relative) = name.split_once('/').ok_or(INVALID)?;
            if root.get_or_insert_with(|| folder.to_owned()) != folder {
                return Err(INVALID.into());
            }
            if let Some(file) = relative.strip_prefix("runtime/") {
                files += 1;
                size = size.checked_add(entry.size()).ok_or(INVALID)?;
                if files > MAX_FILES || size > MAX_BYTES || file.split('/').count() > 33 {
                    return Err(INVALID.into());
                }
            } else if relative.contains('/') {
                return Err(INVALID.into());
            } else if relative.ends_with(".tar") {
                if tar.replace((index, relative.to_owned())).is_some() {
                    return Err(INVALID.into());
                }
            } else if relative.ends_with(".tar.sha256") {
                if sum.replace((index, relative.to_owned())).is_some() {
                    return Err(INVALID.into());
                }
            } else if relative == "runtime.sha256" {
                runtime_sum = Some(index)
            } else if entry.size() > MAX_DOCUMENT
                || !matches!(
                    relative,
                    "LICENSE"
                        | "NOTICE"
                        | "runtime.py"
                        | "README.md"
                        | "README.en.md"
                        | "THIRD_PARTY_LICENSES.md"
                        | "plugin-dependencies.json"
                        | "plugin-index.json"
                        | "plugin-screenshots.json"
                )
            {
                return Err(INVALID.into());
            }
        }
        let folder = root.ok_or(INVALID)?;
        for required in ["runtime/server", "runtime/web/index.html"] {
            if zip
                .index_for_name(&format!("{folder}/{required}"))
                .is_none()
            {
                return Err(INVALID.into());
            }
        }
        let (tar_index, tar_name) = tar.ok_or(INVALID)?;
        let (sum_index, sum_name) = sum.ok_or(INVALID)?;
        let bytes = read_entry(&mut zip, tar_index, MAX_ARCHIVE_BYTES)?;
        let archive = Archive::parse(&bytes, host)?;
        let manifest = archive.manifest();
        let checksum = read_entry(&mut zip, sum_index, 512)?;
        if sum_name != format!("{tar_name}.sha256")
            || checksum != format!("{}  {tar_name}\n", archive.sha256()).as_bytes()
            || !manifest.resources.is_empty()
            || !manifest.dependencies.is_empty()
            || manifest.background.is_some()
        {
            return Err(INVALID.into());
        }
        let runtime = Self::runtime_digest(&archive)?;
        let runtime_sum = read_entry(&mut zip, runtime_sum.ok_or(INVALID)?, 128)?;
        if runtime_sum != format!("{runtime}\n").as_bytes() {
            return Err(MISMATCH.into());
        }
        let source = Self {
            path: path.to_owned(),
            digest,
            download: None,
            id: manifest.id.clone(),
            runtime,
            size,
            files,
        };
        Ok((archive, bytes, source))
    }

    pub(in crate::shell) fn prepare(&self) -> Result<Prepared, String> {
        let config = work_client::native_config_directory().ok_or(IO)?;
        fs::create_dir_all(config).map_err(|_| IO)?;
        self.prepare_at(config_dir().map_err(|_| IO)?)
    }

    fn prepare_at(&self, config: PathBuf) -> Result<Prepared, String> {
        let (mut zip, digest) = open_zip(&self.path)?;
        if self.digest != digest {
            return Err(CHANGED.into());
        }
        let dir = tempfile::tempdir_in(&config).map_err(|_| IO)?;
        let payload = dir.path().join("runtime");
        fs::create_dir(&payload).map_err(|_| IO)?;
        let mut remaining = self.size;
        let mut files = 0;
        for index in 0..zip.len() {
            let entry = zip.by_index(index).map_err(invalid)?;
            let name = std::str::from_utf8(entry.name_raw()).map_err(invalid)?;
            let Some(relative) = name
                .split_once('/')
                .and_then(|(_, s)| s.strip_prefix("runtime/"))
            else {
                continue;
            };
            if !valid_name(relative) {
                return Err(INVALID.into());
            }
            let dest = payload.join(relative);
            let size = entry.size();
            remaining = remaining.checked_sub(size).ok_or(INVALID)?;
            fs::create_dir_all(dest.parent().ok_or(INVALID)?).map_err(|_| IO)?;
            let mut out = File::create_new(dest).map_err(|_| IO)?;
            if io::copy(&mut entry.take(size + 1), &mut out).map_err(invalid)? != size {
                return Err(INVALID.into());
            }
            files += 1;
        }
        if remaining != 0 || files != self.files {
            return Err(CHANGED.into());
        }
        verify(&payload, &self.runtime).map_err(|_| MISMATCH)?;
        fs::set_permissions(payload.join("server"), fs::Permissions::from_mode(0o500))
            .map_err(|_| IO)?;
        Ok(Prepared {
            _dir: dir,
            payload,
            config,
            id: self.id.clone(),
            runtime: self.runtime.clone(),
        })
    }
}

impl Prepared {
    // Publish under the registry's installation lock. A reused payload is never
    // rolled back. Only remove the directory we created if it still matches.
    pub(in crate::shell) fn commit<T>(
        self,
        register: impl FnOnce() -> Result<T, String>,
    ) -> Result<T, String> {
        let dest = location(&self.config, &self.id, &self.runtime).map_err(|_| IO)?;
        if dest.try_exists().map_err(|_| IO)? {
            verify(&dest, &self.runtime).map_err(|_| MISMATCH)?;
            return register();
        }
        fs::create_dir_all(dest.parent().ok_or(IO)?).map_err(|_| IO)?;
        fs::rename(&self.payload, &dest).map_err(|_| IO)?;
        let result = verify(&dest, &self.runtime)
            .map_err(|_| MISMATCH.to_owned())
            .and_then(|()| register());
        if result.is_err() {
            let _ = super::remove_at(&self.config, &self.id, &self.runtime);
        }
        result
    }
}
