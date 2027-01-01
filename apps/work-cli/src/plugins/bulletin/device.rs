//! Device settings only. Never copy policy or catalog data into the subscription.
use super::CHANGED;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, Metadata},
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
const SUBSCRIPTION_LIMIT: u64 = 256;
const SETTINGS: &str = "plugin_bulletins_settings_invalid";
const EXISTS: &str = "plugin_bulletins_unsubscribe_first";

#[derive(Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Entry {
    pub pin: String,
    // Differentiate a concurrent unsubscribe and resubscribe to the same pin.
    generation: u128,
}

impl Entry {
    pub(super) fn confirm(&self, current: Option<&Self>) -> Result<(), String> {
        if current != Some(self) {
            return Err(CHANGED.into());
        }
        Ok(())
    }
}

pub(super) struct Subscription(PathBuf);

impl Subscription {
    pub(super) fn new(config: &Path, id: &str) -> Self {
        Self(config.join(format!("gpui-plugin-bulletins-v1-{id}.json")))
    }

    pub(super) fn read(&self) -> Result<Option<Entry>, String> {
        let Some(bytes) = read(&self.0, SUBSCRIPTION_LIMIT)? else {
            return Ok(None);
        };
        let entry: Entry = serde_json::from_slice(&bytes).map_err(|_| SETTINGS)?;
        if !work_plugin_api::is_digest(&entry.pin)
            || serde_json::to_vec(&entry).map_err(|_| SETTINGS)? != bytes
        {
            return Err(SETTINGS.into());
        }
        Ok(Some(entry))
    }

    pub(super) fn create(&self, pin: &str) -> Result<(), String> {
        let entry = Entry {
            pin: pin.to_owned(),
            generation: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_err(|_| SETTINGS)?
                .as_nanos(),
        };
        let bytes = serde_json::to_vec(&entry).map_err(|_| SETTINGS)?;
        let mut options = File::options();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&self.0).map_err(|e| {
            if e.kind() == ErrorKind::AlreadyExists {
                EXISTS
            } else {
                SETTINGS
            }
        })?;
        file.write_all(&bytes)
            .and_then(|()| file.sync_all())
            .map_err(|_| SETTINGS)?;
        drop(file);
        entry.confirm(self.read()?.as_ref())
    }

    pub(super) fn remove(&self) -> Result<(), String> {
        // Allow recovery of a torn create, even after uninstall or policy revocation.
        if regular(&self.0, SUBSCRIPTION_LIMIT)? {
            fs::remove_file(&self.0).map_err(|_| SETTINGS)?;
            if regular(&self.0, SUBSCRIPTION_LIMIT)? {
                return Err(CHANGED.into());
            }
        }
        Ok(())
    }
}

fn validate(meta: &Metadata, limit: u64) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.nlink() != 1 {
            return Err(SETTINGS.into());
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Win32 FILE_ATTRIBUTE_REPARSE_POINT also covers junctions.
        if meta.file_attributes() & 0x400 != 0 {
            return Err(SETTINGS.into());
        }
    }
    if !meta.is_file() || meta.len() > limit {
        return Err(SETTINGS.into());
    }
    Ok(())
}

fn regular(path: &Path, limit: u64) -> Result<bool, String> {
    match fs::symlink_metadata(path) {
        Ok(meta) => validate(&meta, limit).map(|()| true),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(_) => Err(SETTINGS.into()),
    }
}

fn read(path: &Path, limit: u64) -> Result<Option<Vec<u8>>, String> {
    if !regular(path, limit)? {
        return Ok(None);
    }
    let mut options = File::options();
    options.read(true);
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // As in kit/input.rs, platform fcntl O_NOFOLLOW | O_NONBLOCK | O_NOCTTY.
        #[cfg(target_os = "linux")]
        options.custom_flags(0o400_000 | 0o4000 | 0o400);
        #[cfg(target_os = "macos")]
        options.custom_flags(0x100 | 0x4 | 0x20000);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Win32 FILE_FLAG_OPEN_REPARSE_POINT.
        options.custom_flags(0x0020_0000);
    }
    let file = options.open(path).map_err(|_| SETTINGS)?;
    let meta = file.metadata().map_err(|_| SETTINGS)?;
    validate(&meta, limit)?;
    let mut bytes = Vec::new();
    file.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| SETTINGS)?;
    if bytes.len() as u64 != meta.len() {
        return Err(SETTINGS.into());
    }
    Ok(Some(bytes))
}

#[cfg(test)]
mod tests {
    use super::Entry;
    use crate::plugins::bulletin::Snapshot;
    use serde_json::json;
    use work_host::plugins::policy::PublisherBinding as Binding;

    fn snapshot() -> Snapshot {
        Snapshot {
            revision: 1,
            record: serde_json::from_value(json!({
                "manifest":{"schemaVersion":2,"id":"sample.offline","name":"Demo",
                    "version":"1.0.0","engines":{"work":"*"}},
                "enabled":true, "sha256":"a".repeat(64),"source":format!("local:{}", "b".repeat(64))
            }))
            .unwrap(),
            binding: Some(Binding {
                root_key: "root".into(),
                public_key: "release".into(),
                expires_at: 10,
            }),
        }
    }

    #[test]
    fn late_discovery_requires_same_registration_binding_and_subscription_generation() {
        let before = snapshot();
        let saved = Entry {
            pin: before.pin().unwrap(),
            generation: 1,
        };
        let mut after = snapshot();
        before.ensure_current(&after).unwrap();
        saved.confirm(Some(&saved)).unwrap();
        assert!(saved.confirm(None).is_err());
        let replacement = Entry {
            pin: after.pin().unwrap(),
            generation: 2,
        };
        assert!(saved.confirm(Some(&replacement)).is_err());
        after.revision += 1;
        assert!(before.ensure_current(&after).is_err());
        after = snapshot();
        after.binding.as_mut().unwrap().public_key = "rotated".into();
        assert!(before.ensure_current(&after).is_err());
        after.binding = None;
        assert!(before.ensure_current(&after).is_err());
    }
}
