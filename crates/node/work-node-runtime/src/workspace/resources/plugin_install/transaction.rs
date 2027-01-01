//! Best-effort compensation under the original lifecycle lease. A journal records
//! progress only. It is never an authorization source or a replay queue.
use super::super::{NativeReceipt, Service};
use super::plan::{Replacement, lookup};
use super::{
    Action, Archive, ExtensionChanges, InstallOperation, LocalError, LocalResourceOperation,
    LocalResourceRequest, LocalWorkspace, Manifest, NativeCatalog, NativeKind, NativeResource,
    NativeScope, Path, PathBuf, PluginResourceResult, ResourceScope, WorkspaceError, conflict,
    kind, kind_name, plain_directory, resolve_external_dependencies, verified_results,
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs::File,
    io::{Read, Write},
};
use work_plugin_api::{ExtensionChange, MAX_ARCHIVE_BYTES, is_digest, snapshot_digest};

pub(super) const JOURNALS: &str = "artifacts/plugin-transactions";
pub(super) const PREFIX: &str = "install-";
pub(super) const SCHEMA: u8 = 2;

struct Journal {
    file: File,
    path: PathBuf,
}

impl Journal {
    fn start(
        root: &Path,
        initial: &NativeCatalog,
        archive: &Archive,
        operations: &[InstallOperation<'_>],
    ) -> Result<Self, WorkspaceError> {
        let directory = root.join(JOURNALS);
        plain_directory(&directory, true)?;
        let mut temporary = tempfile::Builder::new()
            .prefix(PREFIX)
            .tempfile_in(directory)
            .map_err(LocalError::from)?;
        let plan: Vec<_> = operations
            .iter()
            .map(|item| {
                json!({
                    "action": item.verb(), "target": Archive::digest(item.label.as_bytes())
                })
            })
            .collect();
        writeln!(
            temporary,
            "{}",
            json!({"schema":SCHEMA,"archive":archive.sha256(),"plan":plan,
                "management":management_digest(initial)})
        )
        .map_err(LocalError::from)?;
        temporary.as_file().sync_all().map_err(LocalError::from)?;
        let (file, path) = temporary
            .keep()
            .map_err(|error| LocalError::from(error.error))?;
        #[cfg(unix)]
        File::open(path.parent().expect("journal directory"))
            .and_then(|dir| dir.sync_all())
            .map_err(LocalError::from)?;
        Ok(Self { file, path })
    }

    fn event(
        &mut self,
        index: usize,
        state: &str,
        evidence: Option<&str>,
    ) -> Result<(), WorkspaceError> {
        let mut event = json!({"index":index,"state":state});
        if let Some(identity) = evidence {
            event["identity"] = json!(identity);
        }
        writeln!(self.file, "{event}")
            .and_then(|()| self.file.sync_all())
            .map_err(LocalError::from)?;
        Ok(())
    }
}

impl InstallOperation<'_> {
    fn verb(&self) -> &'static str {
        match self.action {
            Action::Install => "install",
            Action::Replace(_, Replacement::Reinstall) => "reinstall",
            Action::Replace(_, Replacement::Update) => "update",
            Action::Reuse => unreachable!("reuse is not a mutation"),
        }
    }

    fn source(&self) -> &Path {
        match &self.operation {
            LocalResourceOperation::Install { source, .. }
            | LocalResourceOperation::Update { source, .. }
            | LocalResourceOperation::Reinstall { source, .. } => source,
            _ => unreachable!("plugin installation only writes snapshots"),
        }
    }

    // Old owners may omit detailed facts. They still require final catalog
    // verification but never authorize a destructive inverse operation.
    fn evidence(&self, receipt: &NativeReceipt) -> Result<Option<String>, WorkspaceError> {
        let Some(resource) = self.resource else {
            return Ok(None);
        };
        let observation = &receipt.observation;
        let facts = &observation["data"]["resource"];
        let expected = [
            (&observation["operation"], json!(self.verb())),
            (&observation["scope"], json!("global")),
            (&observation["kind"], json!(resource.kind)),
            (&observation["name"], json!(resource.name)),
            (&facts["name"], json!(resource.name)),
            (&facts["kind"], json!(resource.kind)),
            (&facts["scope"], json!("global")),
            (&facts["version"], json!(resource.version)),
            (&facts["source"], json!(self.source().to_str())),
            (&facts["ownership"], json!("resource")),
            (&facts["installed"], json!(true)),
        ];
        if expected
            .iter()
            .any(|(actual, value)| !actual.is_null() && *actual != value)
            || (!facts["recordedDigest"].is_null()
                && !facts["observed"]["sha256"].is_null()
                && facts["recordedDigest"] != facts["observed"]["sha256"])
        {
            return Err(conflict(&format!(
                "plugin_install_unconfirmed {}",
                self.label
            )));
        }
        if expected.iter().any(|(actual, _)| actual.is_null()) {
            return Ok(None);
        }
        Ok(identity(facts))
    }
}

fn matches_previous(previous: &NativeResource, current: &NativeResource) -> bool {
    current.reference == previous.reference
        && current.facts["ownership"] == "resource"
        && current.facts["installed"] == true
        && current.facts["recordedDigest"] == current.facts["observed"]["sha256"]
}

pub(super) fn management_digest(catalog: &NativeCatalog) -> String {
    Archive::digest(catalog.profile["management"].to_string().as_bytes())
}

pub(super) fn identity(facts: &Value) -> Option<String> {
    let digest = facts["recordedDigest"].as_str().filter(|s| is_digest(s))?;
    if facts["ownership"] != "resource"
        || facts["installed"] != true
        || facts["observed"]["sha256"] != digest
        || !Path::new(facts["path"].as_str()?).is_absolute()
    {
        return None;
    }
    Some(Archive::digest(
        json!([
            facts["scope"],
            facts["kind"],
            facts["name"],
            facts["version"],
            facts["source"],
            facts["path"],
            digest
        ])
        .to_string()
        .as_bytes(),
    ))
}

struct Applied {
    index: usize,
    evidence: Option<String>,
}

pub(super) struct Transaction<'a> {
    owner: &'a LocalWorkspace,
    service: &'a Service,
    project: &'a str,
    initial: &'a NativeCatalog,
    changes: &'a ExtensionChanges,
    applied: Vec<Applied>,
    journal: Journal,
    compensate_batch: bool,
}

impl<'a> Transaction<'a> {
    pub(super) fn new(
        owner: &'a LocalWorkspace,
        service: &'a Service,
        project: &'a str,
        initial: &'a NativeCatalog,
        changes: &'a ExtensionChanges,
        archive: &Archive,
        operations: &[InstallOperation<'_>],
    ) -> Result<Self, WorkspaceError> {
        let manifest = archive.manifest();
        let journal = Journal::start(&owner.inner.data, initial, archive, operations)?;
        Ok(Self {
            owner,
            service,
            project,
            initial,
            changes,
            applied: Vec::new(),
            journal,
            compensate_batch: manifest.resources.len() + manifest.external_dependencies().count()
                > 1,
        })
    }

    fn event(&mut self, index: usize, state: &str) -> Result<(), WorkspaceError> {
        self.journal.event(index, state, None)
    }

    async fn catalog(&self) -> Result<NativeCatalog, WorkspaceError> {
        let catalog = self
            .owner
            .catalog_for_scopes(self.service, &[NativeScope::Global])
            .await?;
        if !catalog.manages_global_resources
            || !catalog.protects_saved_references
            || catalog.profile["management"] != self.initial.profile["management"]
        {
            return Err(conflict("plugin_install_management_changed"));
        }
        Ok(catalog)
    }

    async fn mutate(
        &self,
        operation: LocalResourceOperation,
        release_idle: bool,
    ) -> Result<NativeReceipt, WorkspaceError> {
        self.owner
            .run_resource_mutation(self.project, NativeScope::Global, release_idle, || {
                self.owner.manage_local_resource(
                    self.service,
                    LocalResourceRequest {
                        project_id: self.project.to_owned(),
                        scope: ResourceScope::Global,
                        operation: operation.clone(),
                    },
                    Some(&self.initial.profile),
                )
            })
            .await
    }

    pub(super) async fn install(
        &mut self,
        operations: &mut [InstallOperation<'_>],
        manifest: &Manifest,
        sources: &[Option<PathBuf>],
    ) -> Result<Vec<PluginResourceResult>, WorkspaceError> {
        let mut installed = Vec::new();
        for (index, item) in operations.iter_mut().enumerate() {
            if let Action::Replace(old, _) = item.action {
                let catalog = self.catalog().await?;
                let resource = item
                    .resource
                    .expect("only bundled extensions can be replaced");
                let current = lookup(&catalog, resource)?
                    .ok_or_else(|| conflict("plugin_install_target_missing"))?;
                if !matches_previous(old, current) {
                    return Err(conflict("plugin_install_target_changed"));
                }
                self.owner
                    .check_resource_references(self.project, current)?;
            }
            self.event(index, "pending")?;
            if let Some(download) = &mut item.download {
                // The native owner may retain a source even after a lost reply.
                download.stage.disable_cleanup(true);
            }
            let receipt = self
                .mutate(
                    item.operation.clone(),
                    matches!(item.action, Action::Replace(..)),
                )
                .await;
            let Ok(receipt) = receipt else {
                return Err(conflict(&format!(
                    "plugin_install_unconfirmed {}",
                    item.label
                )));
            };
            let outcome = receipt.observation["data"]["outcome"].as_str();
            if !receipt.success || !item.action.accepts(outcome) {
                return Err(conflict(&format!(
                    "plugin_install_unconfirmed {}",
                    item.label
                )));
            }
            let evidence = item.evidence(&receipt)?;
            if outcome == Some("unchanged") {
                self.journal
                    .event(index, "unchanged", evidence.as_deref())?;
            } else {
                self.applied.push(Applied { index, evidence });
                installed.push(item.label.clone());
                self.journal.event(
                    index,
                    "acknowledged",
                    self.applied
                        .last()
                        .and_then(|item| item.evidence.as_deref()),
                )?;
            }
        }
        let observed = self.catalog().await?;
        let mut results = verified_results(&manifest.resources, sources, &observed, &installed)?;
        for applied in &self.applied {
            let item = &operations[applied.index];
            if let (Some(resource), Some(expected)) = (item.resource, &applied.evidence)
                && lookup(&observed, resource)?
                    .and_then(|entry| identity(&entry.facts))
                    .as_ref()
                    != Some(expected)
            {
                return Err(conflict("plugin_install_readback_changed"));
            }
        }
        let mut dependencies = resolve_external_dependencies(&observed, manifest)?;
        for result in &mut dependencies {
            result.reused =
                !installed.contains(&format!("{} {}", kind_name(result.kind), result.name));
        }
        results.extend(dependencies);
        Ok(results)
    }

    pub(super) fn commit(self) {
        let Journal { mut file, path } = self.journal;
        let _ = writeln!(file, "{{\"state\":\"verified\"}}").and_then(|()| file.sync_all());
        drop(file);
        let _ = std::fs::remove_file(path);
    }

    pub(super) async fn compensate(
        mut self,
        operations: &[InstallOperation<'_>],
        error: WorkspaceError,
    ) -> WorkspaceError {
        // Single-resource failures have never triggered inverse operations.
        if !self.compensate_batch {
            self.applied.clear();
        }
        let mut report = vec![error.to_string()];
        while let Some(applied) = self.applied.pop() {
            let item = &operations[applied.index];
            let state = self.undo(item, &applied).await.unwrap_or("review");
            if self.event(applied.index, state).is_err() {
                report.push("plugin_install_journal_incomplete".into());
            }
            report.push(format!("{state} {}", item.label));
        }
        let journal = self.journal;
        report.push(format!(
            "plugin_install_receipt {}",
            journal
                .path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
        ));
        conflict(&report.join(", "))
    }

    async fn undo(
        &mut self,
        item: &InstallOperation<'_>,
        applied: &Applied,
    ) -> Result<&'static str, WorkspaceError> {
        let (Some(resource), Some(expected)) = (item.resource, &applied.evidence) else {
            return Ok("retained");
        };
        if resource.kind == NativeKind::Extension
            && matches!(
                self.changes.get(&resource.name),
                Some(ExtensionChange::Shared)
            )
        {
            return Ok("retained");
        }
        let catalog = self.catalog().await?;
        let Some(current) = lookup(&catalog, resource)? else {
            return Ok("review");
        };
        if identity(&current.facts).as_ref() != Some(expected)
            || catalog.resources.iter().any(|entry| {
                entry.reference != current.reference && entry.facts["path"] == current.facts["path"]
            })
        {
            return Ok("retained");
        }
        self.owner
            .check_resource_references(self.project, current)?;
        let (operation, previous) = match item.action {
            Action::Install if lookup(self.initial, resource)?.is_none() => (
                LocalResourceOperation::Remove {
                    kind: kind(resource.kind),
                    name: resource.name.clone(),
                },
                None,
            ),
            Action::Replace(old, Replacement::Reinstall) => {
                let Some(ExtensionChange::Reinstall(key)) = self.changes.get(&resource.name) else {
                    return Ok("retained");
                };
                let Some(source) = previous_source(old, item.source(), key, &resource.version)
                else {
                    return Ok("retained");
                };
                (
                    LocalResourceOperation::Reinstall {
                        kind: kind(resource.kind),
                        name: resource.name.clone(),
                        source,
                        version: Some(resource.version.clone()),
                    },
                    Some(old),
                )
            }
            _ => return Ok("retained"),
        };
        self.event(applied.index, "compensating")?;
        let receipt = self.mutate(operation, false).await?;
        let observed = self.catalog().await?;
        let now = lookup(&observed, resource)?;
        let (verb, outcome) = if previous.is_some() {
            ("reinstall", "replaced")
        } else {
            ("remove", "removed")
        };
        let reply = &receipt.observation;
        if !receipt.success
            || reply["operation"] != verb
            || reply["scope"] != "global"
            || reply["kind"] != json!(resource.kind)
            || reply["name"] != resource.name
            || reply["data"]["outcome"] != outcome
        {
            return Ok("review");
        }
        Ok(match (previous, now) {
            (None, None) => "removed",
            (Some(old), Some(entry)) if matches_previous(old, entry) => "restored",
            _ => "review",
        })
    }
}

// Only the original single-file, content-addressed snapshot is eligible. Never
// trust a path supplied by a receipt alone, even under the lifecycle lease.
fn previous_source(old: &NativeResource, new: &Path, key: &str, version: &str) -> Option<PathBuf> {
    let root = new.parent()?.parent()?;
    if old.kind != NativeKind::Extension
        || old.facts["version"] != version
        || !work_plugin_api::matches_extension_source(&old.facts, root, key)
    {
        return None;
    }
    let source = PathBuf::from(old.facts["source"].as_str()?);
    let directory = source.parent()?;
    plain_directory(directory, false).ok()?;
    let metadata = source.symlink_metadata().ok()?;
    if !metadata.is_file() || metadata.len() > MAX_ARCHIVE_BYTES as u64 {
        return None;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return None;
        }
    }
    let mut bytes = Vec::new();
    File::open(&source)
        .ok()?
        .take(MAX_ARCHIVE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    let files = BTreeMap::from([(source.file_name()?.to_str()?.to_owned(), bytes.as_slice())]);
    (bytes.len() as u64 == metadata.len()
        && snapshot_digest(&files) == directory.file_name()?.to_str()?)
    .then_some(source)
}
