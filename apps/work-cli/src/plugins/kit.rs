//! Explicit offline installation of static UI kits. Only the device store writes registrations.
mod input;

use super::{Archive, HOST_VERSION, Record, Store, Version, canonical_plugin_id, is_plugin_id};
use input::{Lock, Pin};
use serde::Serialize;
use serde_json::json;
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};
use work_host::plugins::{LegacyCatalog, catalog::market, legacy_catalog, policy};
use work_plugin_api::{Contribution, UiScope, UiSlot, is_digest};

const INVALID: &str = "plugin_kit_arguments";
const UNAVAILABLE: &str = "plugin_kit_registry_unavailable";
const BLOCKED: &str = "plugin_kit_preflight_failed";
const STALE: &str = "plugin_kit_review_changed";
const STOPPED: &str = "plugin_kit_stopped_inspect_registry";

pub(crate) enum Operation {
    Lock(PathBuf),
    Inspect(PathBuf),
    Install(PathBuf, u8, String),
}

impl Operation {
    pub(super) fn parse(args: &[String]) -> Result<Self, String> {
        Ok(match args {
            [op, path] if op == "lock" => Self::Lock(input::selected(path)?),
            [op, path] if op == "inspect" => Self::Inspect(input::selected(path)?),
            [op, path, stage, confirmation] if op == "install" && is_digest(confirmation) => {
                let number = stage.parse::<u8>().map_err(|_| INVALID)?;
                if number == 0 || number.to_string() != *stage {
                    return Err(INVALID.into());
                }
                Self::Install(input::selected(path)?, number, confirmation.clone())
            }
            _ => return Err(INVALID.into()),
        })
    }

    pub(super) fn run(&self) -> Result<(), String> {
        let path = match self {
            Self::Lock(path) | Self::Inspect(path) | Self::Install(path, ..) => path,
        };
        let lock = Lock::read(path)?;
        let encoded = format!("{}\n", serde_json::to_string(&lock).map_err(|_| INVALID)?);
        if encoded.len() > work_plugin_api::MAX_MANIFEST_BYTES {
            return Err(INVALID.into());
        }
        let digest = Archive::digest(encoded.as_bytes());
        let snapshot = Store::load().map_err(|_| UNAVAILABLE)?;
        let legacy = legacy_catalog();
        if !legacy.problems.is_empty() {
            return Err(UNAVAILABLE.into());
        }
        let mut review = Review::prepare(path, &lock, &snapshot, &legacy);
        if review.packages.iter().any(|item| item.issue.is_some()) {
            if !matches!(self, Self::Lock(_)) {
                review.print(&digest, None, None);
            }
            return Err(BLOCKED.into());
        }
        if matches!(self, Self::Lock(_)) {
            print!("{encoded}");
            return Ok(());
        }
        let stage = review
            .packages
            .iter()
            .filter(|row| row.state == State::Ready)
            .map(|row| row.pin.stage)
            .min();
        let confirmation = stage
            .map(|stage| approval(path, &review.packages, snapshot.revision, stage))
            .transpose()?;
        let Self::Install(_, requested, supplied) = self else {
            review.print(&digest, stage, confirmation.as_deref());
            return Ok(());
        };
        if Some(*requested) != stage || confirmation.as_ref() != Some(supplied) {
            return Err(STALE.into());
        }
        let result = review.apply(*requested, snapshot.revision);
        println!(
            "{}",
            json!({"lockSha256":digest,"stage":requested,"packages":review.packages})
        );
        result.map_err(String::from)
    }
}

fn approval(
    path: &Path,
    packages: &[Row<'_>],
    revision: u64,
    stage: u8,
) -> Result<String, &'static str> {
    let config = work_client::native_config_directory().ok_or(UNAVAILABLE)?;
    let context = (
        "workrpi-plugin-kit-v1",
        HOST_VERSION,
        path.as_os_str().as_encoded_bytes(),
        config.as_os_str().as_encoded_bytes(),
        revision,
        stage,
        packages,
    );
    Ok(Archive::digest(
        &serde_json::to_vec(&context).map_err(|_| INVALID)?,
    ))
}

struct Package {
    archive: Archive,
    bytes: Vec<u8>,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
enum State {
    Ready,
    Unchanged,
    Blocked,
    Deferred,
    NotAttempted,
    Installed,
    Failed,
    Unknown,
}

#[derive(Serialize)]
struct Row<'a> {
    #[serde(flatten)]
    pin: &'a Pin,
    state: State,
    #[serde(skip_serializing_if = "Option::is_none")]
    issue: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    suggestion: Option<&'static str>,
    #[serde(skip)]
    package: Option<Package>,
}

impl Row<'_> {
    fn fail(&mut self, state: State, issue: &'static str) {
        self.state = state;
        self.issue = Some(issue);
        self.suggestion = Some(match issue {
            "installedConflict" | "legacyConflict" => "keepExistingOrChooseAnotherId",
            "nativeDependency" | "unsupportedContent" => "chooseStaticUiOnly",
            "registryCapacity" => "reduceKitSize",
            "hostRejected" => "reviewDevicePolicyAndRegistry",
            "registrationChanged" | "commitFailed" | "unconfirmed" => "inspectBeforeProceeding",
            _ => "verifyLocalArchiveAndPins",
        });
    }
}

struct Review<'a> {
    packages: Vec<Row<'a>>,
}

impl<'a> Review<'a> {
    fn prepare(path: &Path, lock: &'a Lock, snapshot: &Store, legacy: &LegacyCatalog) -> Self {
        // Budget the full kit against the host registry's 1 MiB limit. Each
        // Pending independently checks the actual serialization under its lock.
        const REGISTRY_BYTES: usize = 1024 * 1024;
        let mut count = snapshot.records().len();
        let mut size = serde_json::to_vec(snapshot).map_or(REGISTRY_BYTES, |bytes| bytes.len());
        let mut revision = snapshot.revision;
        let mut packages = Vec::new();
        for pin in &lock.packages {
            let mut row = Row {
                pin,
                state: State::Ready,
                issue: None,
                suggestion: None,
                package: None,
            };
            match preflight(path, pin, snapshot, legacy) {
                Ok(Some(package)) => {
                    // An enabled direct record has no grants, worker, history or source.
                    let record = json!({"manifest":package.archive.manifest(), "sha256":pin.sha256, "enabled":true});
                    size += record.to_string().len() + usize::from(count != 0);
                    if let Some(next) = revision.checked_add(1) {
                        size += next.to_string().len() - revision.to_string().len();
                        revision = next;
                    } else {
                        size = REGISTRY_BYTES + 1;
                    }
                    count += 1;
                    if count > input::MAX_PACKAGES || size > REGISTRY_BYTES {
                        row.fail(State::Blocked, "registryCapacity");
                    } else {
                        row.package = Some(package);
                    }
                }
                Ok(None) => row.state = State::Unchanged,
                Err(issue) => row.fail(State::Blocked, issue),
            }
            packages.push(row);
        }
        Self { packages }
    }

    fn print(&self, digest: &str, stage: Option<u8>, confirmation: Option<&str>) {
        println!(
            "{}",
            json!({"schemaVersion":1,"lockSha256":digest,
            "packages":self.packages,"nextStage":stage,"confirmation":confirmation})
        );
    }

    fn apply(&mut self, stage: u8, mut revision: u64) -> Result<(), &'static str> {
        for row in &mut self.packages {
            if row.state == State::Ready {
                row.state = if row.pin.stage == stage {
                    State::NotAttempted
                } else {
                    State::Deferred
                };
            }
        }
        for index in 0..self.packages.len() {
            if self.packages[index].state != State::NotAttempted {
                continue;
            }
            match install(&self.packages, index, revision) {
                Ok(next) => {
                    revision = next;
                    self.packages[index].state = State::Installed;
                }
                Err(issue) => {
                    let outcome = if issue == "unconfirmed" {
                        State::Unknown
                    } else {
                        State::Failed
                    };
                    self.packages[index].fail(outcome, issue);
                    return Err(STOPPED);
                }
            }
        }
        Ok(())
    }
}

fn static_ui(archive: &Archive) -> bool {
    let manifest = archive.manifest();
    market::archive_risk(archive) == market::Risk::Standard
        && archive.inspector_bundle().is_none()
        && manifest.slots.is_empty()
        && manifest.configuration.is_empty()
        && manifest.onboarding.is_none()
        && manifest.navigation_icons.is_none()
        && manifest.limits.is_none()
        && !manifest.contributions.is_empty()
        && manifest.contributions.iter().all(|item| match item {
            Contribution::SettingsPanel { .. } => true,
            Contribution::Ui {
                slot: UiSlot::HomeCards,
                scope: UiScope::Device,
                action: None,
                metric: None,
                tool: None,
                component: None,
                when: None,
                show_if: None,
                fields,
                ..
            } => fields.is_empty(),
            _ => false,
        })
}

fn existing<'a>(store: &'a Store, pin: &Pin) -> Option<&'a Record> {
    store
        .records()
        .iter()
        .find(|record| canonical_plugin_id(&record.manifest.id) == canonical_plugin_id(&pin.id))
}

fn matches_pin(record: &Record, pin: &Pin) -> bool {
    record.enabled
        && !record.development
        && record.inspector_grants.is_empty()
        && record.manifest.id == pin.id
        && record.manifest.version == pin.version
        && record.sha256 == pin.sha256
}

fn preflight(
    path: &Path,
    pin: &Pin,
    store: &Store,
    legacy: &LegacyCatalog,
) -> Result<Option<Package>, &'static str> {
    let (archive, bytes) = pin.load(path)?;
    if archive.manifest().needs_local_resources() {
        return Err("nativeDependency");
    }
    if !static_ui(&archive) {
        return Err("unsupportedContent");
    }
    if legacy.contains_plugin(&pin.id) {
        return Err("legacyConflict");
    }
    if let Some(record) = existing(store, pin) {
        if !matches_pin(record, pin) || json!(record.manifest) != json!(archive.manifest()) {
            return Err("installedConflict");
        }
        policy::inspect(record).map_err(|_| "hostRejected")?;
        return Ok(None);
    }
    // The host checks policy, grant requirements and registration constraints under
    // its own lock. Dropping Pending without commit releases it without installing.
    drop(
        Store::reinstall_local_archive(&archive, None, BTreeSet::new())
            .map_err(|_| "hostRejected")?,
    );
    Ok(Some(Package { archive, bytes }))
}

fn install(rows: &[Row<'_>], index: usize, revision: u64) -> Result<u64, &'static str> {
    let row = &rows[index];
    let package = row.package.as_ref().ok_or("registrationChanged")?;
    // LocalReinstall + no previous record requires absence under the host lock.
    // Standard install can upgrade a concurrent registration, even with no previous record.
    let pending = Store::reinstall_local_archive(&package.archive, None, BTreeSet::new())
        .map_err(|_| "hostRejected")?;
    let current = Store::load().map_err(|_| "registrationChanged")?;
    if current.revision != revision {
        return Err("registrationChanged");
    }
    for prior in rows
        .iter()
        .filter(|r| matches!(r.state, State::Unchanged | State::Installed))
    {
        let record = existing(&current, prior.pin)
            .filter(|record| matches_pin(record, prior.pin))
            .ok_or("registrationChanged")?;
        policy::inspect(record).map_err(|_| "hostRejected")?;
    }
    let result = pending.commit_with_archive(&package.bytes);
    receipt(
        row.pin,
        revision,
        result.as_ref().ok(),
        Store::load().as_ref().ok(),
    )
}

fn receipt(
    pin: &Pin,
    revision: u64,
    committed: Option<&Store>,
    after: Option<&Store>,
) -> Result<u64, &'static str> {
    let after = after.ok_or("unconfirmed")?;
    match (committed, existing(after, pin)) {
        (Some(committed), Some(record))
            if after.revision == committed.revision && matches_pin(record, pin) =>
        {
            Ok(after.revision)
        }
        (None, None) if after.revision == revision => Err("commitFailed"),
        _ => Err("unconfirmed"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lost_or_inconsistent_readback_is_unknown() {
        let pin: Pin = serde_json::from_value(json!({
            "id":"ui.sample","version":"1.0.0","archive":"sample.tar","stage":1,"sha256":"a".repeat(64)
        })).unwrap();
        let mut store = Store::default();
        assert_eq!(receipt(&pin, 0, None, Some(&store)), Err("commitFailed"));
        assert_eq!(receipt(&pin, 0, None, None), Err("unconfirmed"));
        assert_eq!(receipt(&pin, 0, Some(&store), None), Err("unconfirmed"));
        store.revision = 1;
        assert_eq!(receipt(&pin, 0, None, Some(&store)), Err("unconfirmed"));
        assert_eq!(
            receipt(&pin, 0, Some(&store), Some(&store)),
            Err("unconfirmed")
        );
    }
}
