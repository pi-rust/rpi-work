//! Device-managed archive policy. No authority is taken from an archive or catalog.
use std::{
    collections::BTreeSet,
    fs::{self, File, Metadata},
    io::{ErrorKind, Read},
    path::Path,
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

use semver::{Version, VersionReq};
use serde::Deserialize;
use work_plugin_api::{canonical_plugin_id, is_digest, is_plugin_id};

use super::{Record, catalog::market::Source};

const FILE: &str = "gpui-plugin-policy.json";
// Bound work under the registration lock, including strict verification on policy changes.
const MAX_BYTES: u64 = 256 * 1024;
const MAX_RELEASES: usize = 128;
const MAX_VERSION_BYTES: usize = 64;
const DIRECT: &str = "direct";
const INVALID: &str = "plugin_policy_invalid";
const EXPIRED: &str = "plugin_policy_expired";
const DENIED: &str = "plugin_policy_denied";
const SOURCE: &str = "plugin_policy_source";
const VERSION: &str = "plugin_policy_version";
const SIGNATURE: &str = "plugin_policy_signature";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Policy {
    schema_version: u32,
    expires_at: u64,
    deny: Vec<String>,
    allow: Vec<Release>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Release {
    id: String,
    versions: String,
    version: String,
    source: String,
    sha256: String,
    public_key: String,
    signature: String,
}

impl Release {
    fn validate(&self) -> Result<(), &'static str> {
        if !is_plugin_id(&self.id)
            || !is_digest(&self.sha256)
            || self.version.len() > MAX_VERSION_BYTES
            || self.versions.len() > MAX_VERSION_BYTES
            || !valid_source(&self.source)
            || self.public_key.trim() != self.public_key
            || self.signature.trim() != self.signature
        {
            return Err(INVALID);
        }
        let version = Version::parse(&self.version).map_err(|_| INVALID)?;
        let requirements = VersionReq::parse(&self.versions).map_err(|_| INVALID)?;
        if !requirements.matches(&version) {
            return Err(VERSION);
        }
        // V1 signs these exact ASCII fields with LF separators and a final LF.
        // ID, version and digest validation above excludes embedded separators.
        let message = format!(
            "workrpi-plugin-v1\n{}\n{}\n{}\n",
            self.id, self.version, self.sha256
        );
        if !work_update::verify_ed25519(message.as_bytes(), &self.signature, &self.public_key) {
            return Err(SIGNATURE);
        }
        Ok(())
    }
}

fn valid_source(value: &str) -> bool {
    value == DIRECT
        || value.strip_prefix("local:").is_some_and(is_digest)
        // The market validates credentials, query, fragment and traversal. Also
        // exclude path parameters and embedded key/value strings in a policy.
        || (!value.contains(['=', ';', '@'])
            && Source::https(value).is_ok_and(|source| source.identity() == value))
}

impl Policy {
    fn parse(bytes: &[u8]) -> Result<Self, &'static str> {
        let policy: Self = serde_json::from_slice(bytes).map_err(|_| INVALID)?;
        if policy.schema_version != 1 || policy.allow.len() > MAX_RELEASES {
            return Err(INVALID);
        }
        let mut denied = BTreeSet::new();
        for id in &policy.deny {
            if !is_plugin_id(id) || !denied.insert(canonical_plugin_id(id)) {
                return Err(INVALID);
            }
        }
        let mut seen = BTreeSet::new();
        for release in &policy.allow {
            if !seen.insert((canonical_plugin_id(&release.id), &release.version)) {
                return Err(INVALID);
            }
            release.validate()?;
        }
        Ok(policy)
    }

    fn admit(&self, record: &Record) -> Result<(), &'static str> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| EXPIRED)?;
        if now.as_secs() >= self.expires_at {
            return Err(EXPIRED);
        }
        let id = &record.manifest.id;
        if record.development
            || self
                .deny
                .iter()
                .any(|item| canonical_plugin_id(item) == canonical_plugin_id(id))
        {
            return Err(DENIED);
        }
        let mut allowed = self
            .allow
            .iter()
            .filter(|release| release.id == *id)
            .peekable();
        if allowed.peek().is_none() {
            return Err(DENIED);
        }
        let release = allowed
            .find(|item| item.version == record.manifest.version)
            .ok_or(VERSION)?;
        let expected = (release.source != DIRECT).then_some(release.source.as_str());
        if record.source.as_deref() != expected {
            return Err(SOURCE);
        }
        if record.sha256 != release.sha256 {
            return Err(SIGNATURE);
        }
        Ok(())
    }
}

fn regular(meta: &Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.nlink() != 1 {
            return false;
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Win32 file attribute covers links and junctions.
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return false;
        }
    }
    meta.is_file() && meta.len() <= MAX_BYTES
}

fn read_policy(path: &Path) -> Result<Vec<u8>, &'static str> {
    let mut options = File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // CreateFileW must open the reparse point itself on a concurrent swap.
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = options.open(path).map_err(|_| INVALID)?;
    let meta = file.metadata().map_err(|_| INVALID)?;
    if !regular(&meta) {
        return Err(INVALID);
    }
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| INVALID)?;
    if bytes.len() as u64 != meta.len() {
        return Err(INVALID);
    }
    Ok(bytes)
}

/// Checks the candidate or current registration inside an existing store lock.
/// Only the absence of the fixed device policy file turns enforcement off.
/// Callers must verify the actual archive digest before executing any content.
pub fn check(directory: &Path, record: &Record) -> Result<(), String> {
    // Reuse only the validated policy for byte-identical input. Always read the file
    // and check the clock and registration again, including after a reinstall.
    static CACHE: Mutex<Option<(Vec<u8>, Policy)>> = Mutex::new(None);
    let path = directory.join(FILE);
    match fs::symlink_metadata(&path) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Ok(meta) if regular(&meta) => {}
        _ => return Err(INVALID.into()),
    }
    let bytes = read_policy(&path)?;
    let mut cache = CACHE.lock().map_err(|_| INVALID)?;
    if let Some((previous, policy)) = cache.as_ref() {
        if *previous == bytes {
            return policy.admit(record).map_err(str::to_owned);
        }
    }
    let policy = Policy::parse(&bytes)?;
    let result = policy.admit(record).map_err(str::to_owned);
    *cache = Some((bytes, policy));
    result
}

/// Applies the device policy without acquiring a registration lock.
/// Recheck under the lock before accepting an installation or a protected action.
pub fn inspect(record: &Record) -> Result<(), String> {
    check(&super::settings_directory()?, record)
}

#[cfg(test)]
mod tests;
