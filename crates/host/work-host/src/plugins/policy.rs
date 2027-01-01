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
use serde::{Deserialize, Deserializer, de::Error};
use work_plugin_api::{canonical_plugin_id, is_digest, is_plugin_id};

use super::{Record, catalog::market::Source};

const FILE: &str = "gpui-plugin-policy.json";
// Bound work under the registration lock, including strict verification on policy changes.
const MAX_BYTES: u64 = 256 * 1024;
const MAX_RELEASES: usize = 128;
const MAX_DENIED_RANGES: usize = 128;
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
    #[serde(default, deserialize_with = "present")]
    publishers: Option<Vec<Publisher>>,
    #[serde(default, deserialize_with = "present")]
    deny_versions: Option<Vec<DeniedRange>>,
}

// Missing in v1, mandatory in v2. Explicit null must never mean missing.
fn present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Publisher {
    id: String,
    root_key: String,
    public_key: String,
    signature: String,
}

impl Publisher {
    fn validate(&self, expires_at: u64) -> Result<(), &'static str> {
        // Raw Ed25519 keys (32 bytes) and signatures (64 bytes) in padded Base64.
        // The strict verifier checks the root and signature. Each usable delegated
        // key must also verify its own release before it can admit any archive.
        if !is_plugin_id(&self.id)
            || self.root_key.len() != 44
            || self.public_key.len() != 44
            || self.signature.len() != 88
            || self.root_key == self.public_key
            || self.public_key.bytes().any(|b| !b.is_ascii_graphic())
        {
            return Err(INVALID);
        }
        let message = format!(
            "workrpi-plugin-publisher-v2\n{}\n{}\n{expires_at}\n",
            self.id, self.public_key
        );
        if !work_update::verify_ed25519(message.as_bytes(), &self.signature, &self.root_key) {
            return Err(SIGNATURE);
        }
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DeniedRange {
    id: String,
    #[serde(deserialize_with = "bound")]
    from: Version,
    #[serde(deserialize_with = "bound")]
    until: Version,
}

fn bound<'de, D: Deserializer<'de>>(d: D) -> Result<Version, D::Error> {
    let value = String::deserialize(d)?;
    if value.len() > MAX_VERSION_BYTES || value.contains('+') {
        return Err(D::Error::custom(INVALID));
    }
    Version::parse(&value).map_err(|_| D::Error::custom(INVALID))
}

impl DeniedRange {
    fn blocks(&self, id: &str, version: &Version) -> bool {
        // Compare precedence directly. Requirements skip most prereleases and
        // ordinary Version ordering distinguishes builds of the same release.
        canonical_plugin_id(&self.id) == canonical_plugin_id(id)
            && version.cmp_precedence(&self.from).is_ge()
            && version.cmp_precedence(&self.until).is_lt()
    }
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
        // Derived struct decoders also accept positional arrays. Decode the
        // original bytes first to keep duplicate-field rejection, then check
        // the JSON shapes on cache misses only.
        let policy: Self = serde_json::from_slice(bytes).map_err(|_| INVALID)?;
        let shape: serde_json::Value = serde_json::from_slice(bytes).map_err(|_| INVALID)?;
        if !shape.is_object()
            || ["allow", "publishers", "denyVersions"].iter().any(|name| {
                shape[*name]
                    .as_array()
                    .is_some_and(|rows| rows.iter().any(|r| !r.is_object()))
            })
        {
            return Err(INVALID);
        }
        if policy.allow.len() > MAX_RELEASES {
            return Err(INVALID);
        }
        let publishers = match (
            &policy.publishers,
            &policy.deny_versions,
            policy.schema_version,
        ) {
            (None, None, 1) => None,
            (Some(keys), Some(ranges), 2) => {
                if keys.len() > MAX_RELEASES || ranges.len() > MAX_DENIED_RANGES {
                    return Err(INVALID);
                }
                let mut identities = BTreeSet::new();
                for key in keys {
                    if !identities.insert(canonical_plugin_id(&key.id)) {
                        return Err(INVALID);
                    }
                    key.validate(policy.expires_at)?;
                }
                let mut unique = BTreeSet::new();
                for range in ranges {
                    if !is_plugin_id(&range.id)
                        || !range.from.cmp_precedence(&range.until).is_lt()
                        || !unique.insert((
                            canonical_plugin_id(&range.id),
                            &range.from,
                            &range.until,
                        ))
                    {
                        return Err(INVALID);
                    }
                }
                Some(keys)
            }
            _ => return Err(INVALID),
        };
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
            if publishers.is_some_and(|keys| {
                !keys
                    .iter()
                    .any(|key| key.id == release.id && key.public_key == release.public_key)
            }) {
                return Err(SIGNATURE);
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
        if let Some(ranges) = &self.deny_versions {
            let version = Version::parse(&release.version).map_err(|_| INVALID)?;
            if ranges.iter().any(|range| range.blocks(id, &version)) {
                return Err(VERSION);
            }
        }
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
    with_admission(directory, record, |_| ())
}

/// Public verification keys of one admitted v2 release. They do not verify
/// a catalog author's identity or authenticate any catalog text.
#[derive(PartialEq, Eq)]
pub struct PublisherBinding {
    /// Device-pinned root public key in padded Base64.
    pub root_key: String,
    /// Authorized release public key in padded Base64.
    pub public_key: String,
    /// Expiry of the verified policy in Unix seconds.
    pub expires_at: u64,
}

/// Return the publisher from the same policy snapshot that authorized this
/// registration. Missing or v1 policy yields `None`. Denial stays an error.
/// This read-only view cannot authorize subsequent actions.
pub fn inspect_publisher(record: &Record) -> Result<Option<PublisherBinding>, String> {
    with_admission(&super::settings_directory()?, record, |policy| {
        let policy = policy?;
        let publisher = policy
            .publishers
            .as_ref()?
            .iter()
            .find(|key| key.id == record.manifest.id)?;
        Some(PublisherBinding {
            root_key: publisher.root_key.clone(),
            public_key: publisher.public_key.clone(),
            expires_at: policy.expires_at,
        })
    })
}

fn with_admission<T>(
    directory: &Path,
    record: &Record,
    project: impl FnOnce(Option<&Policy>) -> T,
) -> Result<T, String> {
    // Reuse only the validated policy for byte-identical input. Always read the file
    // and check the clock and registration again, including after a reinstall.
    static CACHE: Mutex<Option<(Vec<u8>, Policy)>> = Mutex::new(None);
    let path = directory.join(FILE);
    match fs::symlink_metadata(&path) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(project(None)),
        Ok(meta) if regular(&meta) => {}
        _ => return Err(INVALID.into()),
    }
    let bytes = read_policy(&path)?;
    let mut cache = CACHE.lock().map_err(|_| INVALID)?;
    if cache
        .as_ref()
        .is_none_or(|(previous, _)| *previous != bytes)
    {
        let policy = Policy::parse(&bytes)?;
        *cache = Some((bytes, policy));
    }
    let (_, policy) = cache.as_ref().ok_or(INVALID)?;
    policy.admit(record)?;
    Ok(project(Some(policy)))
}

/// Applies the device policy without acquiring a registration lock.
/// Recheck under the lock before accepting an installation or a protected action.
pub fn inspect(record: &Record) -> Result<(), String> {
    check(&super::settings_directory()?, record)
}

#[cfg(test)]
mod tests;
