//! Local owner only. Receipts describe past attempts. No native mutation can
//! be constructed here, even from a well-formed receipt and a matching TAR.
use super::transaction::{JOURNALS, PREFIX, SCHEMA, identity, management_digest};
use super::{
    Archive, LocalError, LocalWorkspace, NativeCatalog, NativeKind, NativeResource, NativeScope,
    Path, PathBuf, WorkspaceError, conflict, invalid, is_digest, kind_name, plain_directory,
    resolve_external_dependencies, snapshot_sources, verified_resource, verified_results,
    workspace,
};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::json;
use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::{ErrorKind, Read},
};

// At most 16 resources and 16 dependencies in the plugin manifest. Bound
// untrusted file sizes and directory scans independently of that schema.
const MAX_PLAN: usize = 32;
const MAX_BYTES: u64 = 32 * 1024;
const MAX_ENTRIES: usize = 1024;
const INVALID: &str = "plugin_transaction_invalid";
const CHANGED: &str = "plugin_transaction_changed";

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "lowercase")]
enum Verb {
    Install,
    Reinstall,
    Update,
}

impl Verb {
    fn name(self) -> &'static str {
        match self {
            Self::Install => "install",
            Self::Reinstall => "reinstall",
            Self::Update => "update",
        }
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Step {
    action: Verb,
    target: String,
}

// Optional fields may be absent, never null or a non-digest string.
fn digest_field<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    let value = String::deserialize(d)?;
    if !is_digest(&value) {
        return Err(serde::de::Error::custom(INVALID));
    }
    Ok(Some(value))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Header {
    schema: u8,
    archive: String,
    #[serde(default, deserialize_with = "digest_field")]
    management: Option<String>,
    plan: Vec<Step>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum State {
    #[serde(skip_deserializing)]
    Planned,
    Pending,
    Acknowledged,
    Unchanged,
    Compensating,
    Restored,
    Removed,
    Retained,
    Review,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Event {
    index: usize,
    state: State,
    #[serde(default, deserialize_with = "digest_field")]
    identity: Option<String>,
}

struct Receipt {
    header: Header,
    progress: Vec<Event>,
    verified: bool,
    digest: String,
}

fn parse_header(first: &[u8]) -> Option<Header> {
    // Serde structs also accept positional JSON arrays. Only named fields
    // belong to the journal format, including the objects in the plan.
    let shape: serde_json::Value = serde_json::from_slice(first).ok()?;
    if !shape
        .get("plan")?
        .as_array()?
        .iter()
        .all(|step| step["action"].is_string())
    {
        return None;
    }
    let header: Header = serde_json::from_slice(first).ok()?;
    let plan = &header.plan;
    let mut targets = BTreeSet::new();
    if !matches!(
        (header.schema, header.management.is_some()),
        (1, false) | (SCHEMA, true)
    ) || !is_digest(&header.archive)
        || !(1..=MAX_PLAN).contains(&plan.len())
        || plan
            .iter()
            .any(|s| !is_digest(&s.target) || !targets.insert(&s.target))
        || !plan.is_sorted_by_key(|s| s.action)
    {
        return None;
    }
    Some(header)
}

// Forward writes form a contiguous prefix. Compensation consumes only the
// acknowledged stack in reverse, even if the final write has no known result.
fn parse(bytes: &[u8]) -> Option<Receipt> {
    let mut lines = bytes.strip_suffix(b"\n")?.split(|b| *b == b'\n');
    let header = parse_header(lines.next()?)?;
    let plan = &header.plan;
    let mut progress: Vec<_> = (0..plan.len())
        .map(|index| Event {
            index,
            state: State::Planned,
            identity: None,
        })
        .collect();
    let mut next = 0;
    let mut stack = Vec::new();
    let mut reversing = false;
    let mut verified = false;
    for line in lines {
        if verified {
            return None;
        }
        // This terminal line is a fixed literal in Journal::commit.
        if line == br#"{"state":"verified"}"# {
            if reversing || next != plan.len() {
                return None;
            }
            verified = true;
            continue;
        }
        let shape: serde_json::Value = serde_json::from_slice(line).ok()?;
        if !shape.get("state")?.is_string() {
            return None;
        }
        let mut event: Event = serde_json::from_slice(line).ok()?;
        let i = event.index;
        let previous = progress.get_mut(i)?;
        let action = plan[i].action;
        let forward = !reversing && i == next;
        let inverse = stack.last() == Some(&i);
        if event.identity.is_some()
            && (header.schema != SCHEMA
                || !matches!(event.state, State::Acknowledged | State::Unchanged))
        {
            return None;
        }
        match (previous.state, event.state) {
            (State::Planned, State::Pending) if forward => (),
            (State::Pending, State::Acknowledged) if forward => {
                stack.push(i);
                next += 1;
            }
            (State::Pending, State::Unchanged) if forward && action == Verb::Install => next += 1,
            (State::Acknowledged, State::Compensating) if inverse && action != Verb::Update => {
                reversing = true;
            }
            (State::Acknowledged, State::Retained | State::Review)
            | (State::Compensating, State::Removed | State::Restored | State::Review)
                if inverse =>
            {
                if (event.state == State::Removed && action != Verb::Install)
                    || (event.state == State::Restored && action != Verb::Reinstall)
                {
                    return None;
                }
                reversing = true;
                stack.pop();
            }
            _ => return None,
        }
        event.identity = event.identity.or_else(|| previous.identity.take());
        *previous = event;
    }
    Some(Receipt {
        header,
        progress,
        verified,
        digest: Archive::digest(bytes),
    })
}

fn valid_id(id: &str) -> bool {
    // tempfile::Builder's default six random alphanumeric characters.
    id.strip_prefix(PREFIX)
        .is_some_and(|s| s.len() == 6 && s.bytes().all(|b| b.is_ascii_alphanumeric()))
}

fn read(directory: &Path, id: &str) -> Result<Receipt, WorkspaceError> {
    if !valid_id(id) {
        return Err(invalid(INVALID));
    }
    plain_directory(directory, false)?;
    let path = directory.join(id);
    let meta = path.symlink_metadata().map_err(LocalError::from)?;
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return Err(invalid(INVALID));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.nlink() != 1 {
            return Err(invalid(INVALID));
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // FILE_ATTRIBUTE_REPARSE_POINT can redirect access outside the owner.
        if meta.file_attributes() & 0x400 != 0 {
            return Err(invalid(INVALID));
        }
    }
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|file| file.take(MAX_BYTES + 1).read_to_end(&mut bytes))
        .map_err(LocalError::from)?;
    if bytes.len() as u64 != meta.len() {
        return Err(conflict(CHANGED));
    }
    parse(&bytes).ok_or_else(|| invalid(INVALID))
}

/// Bounded local discovery. Invalid entries do not conceal other receipts.
#[derive(Serialize)]
pub struct Transactions {
    receipts: Vec<Summary>,
    rejected: usize,
}

#[derive(Serialize)]
struct Summary {
    id: String,
    archive: String,
    verified: bool,
    states: Vec<State>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Observation {
    #[serde(skip_serializing_if = "Option::is_none")]
    archive_state: Option<&'static str>,
    step: Step,
    state: State,
    current: &'static str,
    identity: Option<String>,
    sha256: Option<String>,
    resource: Option<String>,
}

fn label(entry: &NativeResource) -> String {
    format!("{} {}", kind_name(entry.kind), entry.name)
}

fn observe(
    owner: &LocalWorkspace,
    project: &str,
    catalog: &NativeCatalog,
    step: &Step,
    event: &Event,
) -> Observation {
    let mut observed = Observation {
        archive_state: None,
        step: step.clone(),
        state: event.state,
        current: "absent",
        identity: None,
        sha256: None,
        resource: None,
    };
    let Some(entry) = catalog.resources.iter().find(|e| {
        e.scope == NativeScope::Global && Archive::digest(label(e).as_bytes()) == step.target
    }) else {
        return observed;
    };
    observed.resource = Some(label(entry));
    let facts = &entry.facts;
    observed.identity = identity(facts);
    observed.sha256 = facts["observed"]["sha256"]
        .as_str()
        .filter(|d| is_digest(d))
        .map(str::to_owned);
    observed.current = if observed.identity.is_none()
        || facts["scope"] != "global"
        || facts["kind"] != json!(entry.kind)
        || facts["name"] != entry.name
        || !facts["version"].is_string()
        || !facts["source"].is_string()
    {
        "unverified"
    } else if catalog.resources.iter().any(|other| {
        !std::ptr::eq(other, entry)
            && (other.facts["path"] == facts["path"]
                || (other.kind == entry.kind && other.name.eq_ignore_ascii_case(&entry.name)))
    }) {
        "ambiguous"
    } else if owner.check_resource_references(project, entry).is_err() {
        "referenced_or_unknown"
    } else if event.identity.is_none() {
        "no_receipt_identity"
    } else if event.identity != observed.identity {
        "changed"
    } else {
        "matches"
    };
    observed
}

/// A fresh, local-only comparison. The archive confirmation only moves the
/// receipt. The registry must independently review the TAR and current grants.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TransactionReview {
    id: String,
    archive: String,
    verified: bool,
    items: Vec<Observation>,
    management_matches: bool,
    #[serde(skip)]
    receipt_digest: String,
    next: &'static str,
    /// Binds the receipt-only action to this exact review.
    pub archive_confirmation: String,
    /// Present only when no native operation is needed. Never a grant.
    #[serde(skip)]
    pub registration_check: Option<String>,
}

fn management_matches(receipt: &Receipt, catalog: &NativeCatalog) -> bool {
    let management = &catalog.profile["management"];
    catalog.diagnostics.is_empty()
        && catalog.protects_saved_references
        && catalog.manages_global_resources
        && receipt.header.management.as_ref() == Some(&management_digest(catalog))
        && management["operations"].as_array().is_some_and(|ops| {
            receipt
                .header
                .plan
                .iter()
                .all(|step| ops.iter().any(|op| op == step.action.name()))
        })
}

fn compare_archive(
    owner: &LocalWorkspace,
    archive: &Archive,
    catalog: &NativeCatalog,
    items: &mut [Observation],
) -> Option<Vec<Option<PathBuf>>> {
    let sources = snapshot_sources(&owner.inner.data.join(super::SNAPSHOTS), archive, false).ok();
    let manifest = archive.manifest();
    for item in items {
        let target = manifest.resources.iter().enumerate().find(|(_, r)| {
            Archive::digest(super::resource_label(r).as_bytes()) == item.step.target
        });
        item.archive_state = Some(if let Some((index, resource)) = target {
            item.resource = Some(super::resource_label(resource));
            if let Some(paths) = sources.as_ref() {
                if verified_resource(catalog, resource, paths[index].as_deref()).is_ok() {
                    "exact"
                } else {
                    "missing_or_different"
                }
            } else {
                "snapshot_unverified"
            }
        } else if manifest.external_dependencies().any(|d| {
            Archive::digest(format!("{} {}", kind_name(d.kind), d.name).as_bytes())
                == item.step.target
        }) {
            "external_dependency"
        } else {
            "unknown_target"
        });
    }
    sources
}

fn check_archive(
    owner: &LocalWorkspace,
    project: &str,
    archive: &Archive,
    receipt: &Receipt,
    catalog: &NativeCatalog,
    sources: &[Option<PathBuf>],
) -> Option<String> {
    let manifest = archive.manifest();
    // A plan can omit reused resources. Verify the entire independently parsed
    // archive and every immutable snapshot without creating a missing source.
    for step in &receipt.header.plan {
        let resource = manifest
            .resources
            .iter()
            .find(|r| Archive::digest(super::resource_label(r).as_bytes()) == step.target)?;
        if resource.local_path().ok()??.is_empty()
            || (step.action != Verb::Install && resource.kind != NativeKind::Extension)
        {
            return None;
        }
    }
    let mut results = verified_results(&manifest.resources, sources, catalog, &[]).ok()?;
    results.extend(resolve_external_dependencies(catalog, manifest).ok()?);
    let mut identities = Vec::new();
    for result in &results {
        let entry = catalog.resources.iter().find(|e| {
            e.scope == NativeScope::Global && e.kind == result.kind && e.name == result.name
        })?;
        if catalog
            .resources
            .iter()
            .any(|other| !std::ptr::eq(entry, other) && other.facts["path"] == entry.facts["path"])
        {
            return None;
        }
        owner.check_resource_references(project, entry).ok()?;
        identities.push(identity(&entry.facts)?);
    }
    Some(Archive::digest(
        json!([results, identities]).to_string().as_bytes(),
    ))
}

impl LocalWorkspace {
    /// Discover outstanding local receipts without invoking a native command.
    pub async fn local_plugin_transactions(&self) -> Result<Transactions, WorkspaceError> {
        let _lease = self.inner.lifecycle.read().await;
        let directory = self.inner.data.join(JOURNALS);
        let mut found = Transactions {
            receipts: Vec::new(),
            rejected: 0,
        };
        if matches!(directory.symlink_metadata(),Err(e) if e.kind()==ErrorKind::NotFound) {
            return Ok(found);
        }
        plain_directory(&directory, false)?;
        for (index, entry) in fs::read_dir(&directory)
            .map_err(LocalError::from)?
            .enumerate()
        {
            if index >= MAX_ENTRIES {
                return Err(conflict("plugin_transaction_scan_limit"));
            }
            let name = entry.map_err(LocalError::from)?.file_name();
            let id = name.to_string_lossy();
            if !id.starts_with(PREFIX) {
                continue;
            }
            let Ok(receipt) = read(&directory, &id) else {
                found.rejected += 1;
                continue;
            };
            found.receipts.push(Summary {
                id: id.into_owned(),
                archive: receipt.header.archive,
                verified: receipt.verified,
                states: receipt.progress.iter().map(|e| e.state).collect(),
            });
        }
        found.receipts.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(found)
    }

    /// Inspect under the owner's lifecycle lease. An optional original TAR
    /// enables a read-only check for registration without issuing native writes.
    pub async fn inspect_local_plugin_transaction(
        &self,
        id: &str,
        archive: Option<&Archive>,
    ) -> Result<TransactionReview, WorkspaceError> {
        let _lease = self.inner.lifecycle.read().await;
        self.review_transaction(id, archive).await
    }

    async fn review_transaction(
        &self,
        id: &str,
        archive: Option<&Archive>,
    ) -> Result<TransactionReview, WorkspaceError> {
        let receipt = read(&self.inner.data.join(JOURNALS), id)?;
        if archive.is_some_and(|a| a.sha256() != receipt.header.archive) {
            return Err(conflict("plugin_transaction_archive_mismatch"));
        }
        let service = self.service_for_root(&self.inner.control_root)?;
        let project = workspace::Project::new(&service.config.project)
            .map_err(LocalError::from)?
            .id;
        let catalog = self
            .catalog_for_scopes(&service, &[NativeScope::Global])
            .await
            .map_err(|_| conflict("plugin_transaction_catalog_unavailable"))?;
        let mut items: Vec<_> = receipt
            .header
            .plan
            .iter()
            .zip(&receipt.progress)
            .map(|(step, event)| observe(self, &project, &catalog, step, event))
            .collect();
        let management_matches = management_matches(&receipt, &catalog);
        let archive_confirmation = Archive::digest(
            json!([
                "archive",
                self.inner.data.as_os_str().as_encoded_bytes(),
                id,
                receipt.digest,
                management_digest(&catalog),
                items
            ])
            .to_string()
            .as_bytes(),
        );
        let ready = management_matches
            && items.iter().all(|item| {
                matches!(item.state, State::Acknowledged | State::Unchanged)
                    && item.current == "matches"
            });
        // The log-only confirmation is independent of optional TAR inspection.
        let registration_check = archive.and_then(|a| {
            let sources = compare_archive(self, a, &catalog, &mut items)?;
            if !ready {
                return None;
            }
            check_archive(self, &project, a, &receipt, &catalog, &sources)
        });
        let next = if items.iter().any(|i| {
            matches!(
                i.state,
                State::Pending | State::Compensating | State::Review
            )
        }) {
            "resolve_unknown_write"
        } else if registration_check.is_some() {
            "review_registration"
        } else if ready && archive.is_none() {
            "inspect_original_tar"
        } else if items
            .iter()
            .all(|i| matches!(i.state, State::Planned | State::Removed) && i.current == "absent")
        {
            "review_new_install"
        } else {
            "review_global_resources"
        };
        if read(&self.inner.data.join(JOURNALS), id)?.digest != receipt.digest {
            return Err(conflict(CHANGED));
        }
        Ok(TransactionReview {
            id: id.into(),
            archive: receipt.header.archive,
            verified: receipt.verified,
            items,
            management_matches,
            receipt_digest: receipt.digest,
            next,
            archive_confirmation,
            registration_check,
        })
    }

    /// Move just one explicitly reviewed log to a fresh private directory.
    /// Preserves evidence, including unknown outcomes. Does not indicate success.
    pub async fn archive_local_plugin_transaction(
        &self,
        id: &str,
        confirmation: &str,
    ) -> Result<(), WorkspaceError> {
        let _lease = self.inner.lifecycle.write().await;
        if !is_digest(confirmation) {
            return Err(invalid(INVALID));
        }
        let review = self.review_transaction(id, None).await?;
        if review.archive_confirmation != confirmation {
            return Err(conflict(CHANGED));
        }
        let directory = self.inner.data.join(JOURNALS);
        let reviewed = directory.join("reviewed");
        plain_directory(&reviewed, true)?;
        if read(&directory, id)?.digest != review.receipt_digest {
            return Err(conflict(CHANGED));
        }
        let destination = tempfile::tempdir_in(&reviewed)
            .map_err(LocalError::from)?
            .keep();
        fs::rename(directory.join(id), destination.join(id)).map_err(LocalError::from)?;
        if read(&destination, id)?.digest != review.receipt_digest
            || directory.join(id).try_exists().map_err(LocalError::from)?
        {
            return Err(conflict(CHANGED));
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "recovery_tests.rs"]
mod tests;
