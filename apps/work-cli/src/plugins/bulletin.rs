//! Opt-in, foreground-only reading of an installed release's local market row.
//! The policy authenticates release metadata only. All catalog text is unverified.
mod device;

use super::{Archive, NetworkSettings, Record, Store, Version, is_plugin_id};
use device::Subscription;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use work_host::plugins::catalog::market::{Channel, Release, Source};
use work_host::plugins::policy::{PublisherBinding, inspect_publisher};

const ARGUMENTS: &str = "plugin_bulletins_arguments";
const REGISTRY: &str = "plugin_bulletins_registration_unavailable";
const LOCAL: &str = "plugin_bulletins_original_local_directory_required";
const INDEX: &str = "plugin_bulletins_release_unavailable";
const CHANGED: &str = "plugin_bulletins_subscription_stale";
const REQUIRED: &str = "plugin_bulletins_subscription_required";
const POLICY: &str = "plugin_bulletins_policy_v2_required";

pub(crate) enum Operation {
    Subscribe(String),
    Status(String),
    Unsubscribe(String),
    Refresh(String, PathBuf),
    Publisher(String, Option<PathBuf>),
}

impl Operation {
    pub(super) fn parse(name: &str, args: &[String]) -> Result<Self, String> {
        let operation = match (name, args) {
            ("plugin-publisher", [id]) => Self::Publisher(id.clone(), None),
            ("plugin-publisher", [id, path]) => Self::Publisher(id.clone(), Some(directory(path)?)),
            ("plugin-bulletins", [op, id]) if op == "subscribe" => Self::Subscribe(id.clone()),
            ("plugin-bulletins", [op, id]) if op == "status" => Self::Status(id.clone()),
            ("plugin-bulletins", [op, id]) if op == "unsubscribe" => Self::Unsubscribe(id.clone()),
            ("plugin-bulletins", [op, id, path]) if op == "refresh" => {
                Self::Refresh(id.clone(), directory(path)?)
            }
            _ => return Err(ARGUMENTS.into()),
        };
        if !is_plugin_id(operation.id()) {
            return Err(ARGUMENTS.into());
        }
        Ok(operation)
    }

    fn id(&self) -> &str {
        match self {
            Self::Subscribe(id)
            | Self::Unsubscribe(id)
            | Self::Status(id)
            | Self::Refresh(id, _)
            | Self::Publisher(id, _) => id,
        }
    }

    pub(super) async fn run(&self) -> Result<(), String> {
        let id = self.id();
        let config = work_client::native_config_directory().ok_or(REGISTRY)?;
        let subscription = Subscription::new(&config, id);
        let output = match self {
            Self::Unsubscribe(_) => {
                subscription.remove()?;
                json!({"id":id,"subscribed":false})
            }
            Self::Status(_) => {
                let saved = subscription.read()?;
                let active = saved.as_ref().is_some_and(|entry| {
                    Snapshot::load(id)
                        .and_then(|s| s.pin())
                        .is_ok_and(|pin| pin == entry.pin)
                });
                json!({"id":id,"subscribed":saved.is_some(),"active":active})
            }
            Self::Subscribe(_) => {
                let pin = Snapshot::load(id)?.pin()?;
                subscription.create(&pin)?;
                json!({"id":id,"subscribed":true})
            }
            Self::Refresh(_, path) => {
                let saved = subscription.read()?.ok_or(REQUIRED)?;
                let snapshot = Snapshot::load(id)?;
                if snapshot.pin()? != saved.pin {
                    return Err(CHANGED.into());
                }
                let release = snapshot.release(path).await?;
                // No delivery after revocation, replacement or policy expiry during discovery.
                snapshot.recheck()?;
                saved.confirm(subscription.read()?.as_ref())?;
                json!({"id":id, "version":snapshot.record.manifest.version,
                    "source":"local", "verification":"unverified",
                    "withdrawn":release.withdrawn(), "advisory":release.advisory()})
            }
            Self::Publisher(_, path) => {
                let snapshot = Snapshot::load(id)?;
                let author = if let Some(path) = path {
                    let release = snapshot.release(path).await?;
                    snapshot.recheck()?;
                    release.metadata().author.clone()
                } else {
                    None
                };
                snapshot.profile(author.as_deref())
            }
        };
        println!("{output}");
        Ok(())
    }
}

fn directory(value: &str) -> Result<PathBuf, String> {
    let path = Path::new(value);
    if !path.is_absolute()
        || value.starts_with("//")
        || value.starts_with('\\')
        || value.chars().any(char::is_control)
        || path
            .components()
            .any(|c| c == std::path::Component::ParentDir)
    {
        return Err(LOCAL.into());
    }
    Ok(path.to_owned())
}

struct Snapshot {
    revision: u64,
    record: Record,
    binding: Option<PublisherBinding>,
}

impl Snapshot {
    fn load(id: &str) -> Result<Self, String> {
        let store = Store::load().map_err(|_| REGISTRY)?;
        let record = store
            .records()
            .iter()
            .find(|r| r.manifest.id == id)
            .ok_or(REGISTRY)?;
        Version::parse(&record.manifest.version).map_err(|_| REGISTRY)?;
        Ok(Self {
            revision: store.revision,
            record: record.clone(),
            binding: inspect_publisher(record)?,
        })
    }

    fn pin(&self) -> Result<String, String> {
        let binding = self.binding.as_ref().ok_or(POLICY)?;
        let source = self.record.source.as_deref().ok_or(LOCAL)?;
        if !source
            .strip_prefix("local:")
            .is_some_and(work_plugin_api::is_digest)
        {
            return Err(LOCAL.into());
        }
        Ok(Archive::digest(
            json!([
                self.revision,
                self.record.manifest.id,
                self.record.manifest.version,
                self.record.sha256,
                source,
                binding.root_key,
                binding.public_key
            ])
            .to_string()
            .as_bytes(),
        ))
    }

    async fn release(&self, path: &Path) -> Result<Release, String> {
        let source = Source::local(path).map_err(|_| LOCAL)?;
        if self.record.source.as_deref() != Some(source.identity()) {
            return Err(LOCAL.into());
        }
        let listing = source
            .discover(Channel::Stable, &NetworkSettings::default())
            .await
            .map_err(|_| INDEX)?;
        listing
            .releases
            .into_iter()
            .find(|release| {
                let row = release.metadata();
                row.id == self.record.manifest.id
                    && row.version.to_string() == self.record.manifest.version
                    && row.sha256.as_deref() == Some(self.record.sha256.as_str())
            })
            .ok_or_else(|| INDEX.into())
    }

    fn recheck(&self) -> Result<(), String> {
        self.ensure_current(&Self::load(&self.record.manifest.id)?)
    }

    fn ensure_current(&self, current: &Self) -> Result<(), String> {
        if self.record.manifest.id != current.record.manifest.id
            || self.revision != current.revision
            || self.record.sha256 != current.record.sha256
            || self.record.source != current.record.source
            || self.binding != current.binding
            || self.record.manifest.version != current.record.manifest.version
        {
            return Err(CHANGED.into());
        }
        Ok(())
    }

    fn profile(&self, author: Option<&str>) -> Value {
        json!({"id":self.record.manifest.id, "version":self.record.manifest.version,
        "registeredSha256":self.record.sha256, "author":author,
        "identity":"unverified", "policyV2":self.binding.as_ref().map(|key| json!({
            "rootKey":key.root_key, "publicKey":key.public_key, "expiresAt":key.expires_at
        }))})
    }
}
