//! Identify global extensions registered by `rpi install`.
use super::super::portal::{native_signing_transform, repository};
use super::{
    LocalResourceResult, LocalWorkspace, Path, Service, Value, WorkspaceError, conflict, json,
    plain_directory,
};
use crate::workspace::package_cli::invoke;
use rpi_extcore::resources::{ResourceError, ResourceErrorKind, ResourceResult};
use serde::Deserialize;
use std::{collections::BTreeMap, fs::File, io::Read};
use work_node_api::api::{NativeCatalog, NativeKind, NativeResource, NativeScope, PortalOrigin};

const MAX_REGISTRY_BYTES: u64 = 256 * 1024;

#[derive(Deserialize)]
struct InstalledPackage {
    name: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    artifacts: Vec<String>,
    prebuilt: Option<Value>,
}

fn installed_packages(root: &Path) -> Option<Vec<InstalledPackage>> {
    if !root.is_absolute() || plain_directory(root, false).is_err() {
        return None;
    }
    let registry = root.join("native-packages.json");
    let metadata = std::fs::symlink_metadata(&registry).ok()?;
    if !metadata.is_file() || metadata.len() > MAX_REGISTRY_BYTES {
        return None;
    }
    let mut bytes = Vec::new();
    File::open(registry)
        .ok()?
        .take(MAX_REGISTRY_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_REGISTRY_BYTES {
        return None;
    }
    serde_json::from_slice(&bytes).ok()
}

fn legacy_artifact(facts: &Value) -> Option<&Path> {
    if facts["kind"] != "extension"
        || facts["ownership"] != "legacy-native"
        || facts["installed"] != true
    {
        return None;
    }
    library_path(facts)
}

fn library_path(facts: &Value) -> Option<&Path> {
    let path = Path::new(facts["path"].as_str()?);
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    matches!(extension.as_str(), "dll" | "so" | "dylib" | "pyd").then_some(path)
}

pub(super) fn add_registered_packages(items: &mut [Value]) {
    let Some(directory) = items
        .iter()
        .find_map(|facts| legacy_artifact(facts)?.parent())
    else {
        return;
    };
    let Some(packages) = directory
        .file_name()
        .filter(|name| *name == "extensions")
        .and_then(|_| installed_packages(directory.parent()?))
    else {
        return;
    };
    let directory = directory.to_path_buf();
    let mut owners = BTreeMap::new();
    for package in &packages {
        let name = package.name.as_str();
        let valid_name = !name.is_empty()
            && !name.starts_with('-')
            && name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte));
        let single_library = package.artifacts.len() == 1
            && package
                .prebuilt
                .as_ref()
                .and_then(Value::as_object)
                .is_some_and(|prebuilt| {
                    prebuilt
                        .get("assets")
                        .is_none_or(|assets| assets.as_array().is_some_and(Vec::is_empty))
                });
        for artifact in &package.artifacts {
            owners
                .entry(artifact.as_str())
                .and_modify(|owner| *owner = None)
                .or_insert(valid_name.then_some((package, single_library)));
        }
    }
    // The catalog name is a library stem. Only an exact registered artifact gives us its crate name.
    for facts in items {
        let Some(path) = legacy_artifact(facts).and_then(|path| path.strip_prefix(&directory).ok())
        else {
            continue;
        };
        let Some(Some((package, single_library))) = path.to_str().and_then(|name| owners.get(name))
        else {
            continue;
        };
        if let Some(origin) = prebuilt_origin(package, facts, &directory.join(path)) {
            facts["portal"] = json!(origin);
        }
        facts["uninstallPackage"] = json!(package.name);
        if *single_library {
            facts["copyPackage"] = json!(package.name);
        }
    }
}

fn prebuilt_origin(package: &InstalledPackage, facts: &Value, path: &Path) -> Option<PortalOrigin> {
    let prebuilt = package.prebuilt.as_ref()?;
    let repo = prebuilt["repository"].as_str()?;
    repository(repo)?;
    let hash = prebuilt["library_sha256"].as_str()?;
    let observed = facts["observed"]["files"].as_array()?;
    let [file] = observed.as_slice() else {
        return None;
    };
    (semver::Version::parse(&package.version).is_ok()
        && facts["version"] == package.version
        && hash.len() == 64
        && hash.bytes().all(|byte| byte.is_ascii_hexdigit())
        && (file["sha256"] == hash || native_signing_transform(path)))
    .then(|| PortalOrigin {
        kind: NativeKind::Extension,
        repository: repo.to_owned(),
    })
}

fn normalized(name: &str) -> String {
    name.replace('-', "_").to_ascii_lowercase()
}

fn is_versioned_library(resource: &NativeResource, package: &str) -> bool {
    let Some(path) = library_path(&resource.facts) else {
        return false;
    };
    // `rpi uninstall` also removes retired versioned libraries for the same crate.
    path.file_stem()
        .and_then(|stem| stem.to_str())
        .and_then(|stem| stem.rsplit_once('-'))
        .and_then(|(versioned, token)| {
            let (prefix, _) = versioned.rsplit_once("-v")?;
            Some(
                token.len() == 32
                    && token.bytes().all(|byte| byte.is_ascii_hexdigit())
                    && normalized(prefix.trim_start_matches("lib")) == package,
            )
        })
        .unwrap_or(false)
}

impl LocalWorkspace {
    pub(super) fn legacy_uninstall_targets<'a>(
        catalog: &'a NativeCatalog,
        resource: &'a NativeResource,
    ) -> Result<(&'a str, Vec<&'a NativeResource>), WorkspaceError> {
        let package = resource.facts["uninstallPackage"]
            .as_str()
            .filter(|_| resource.scope == NativeScope::Global)
            .ok_or_else(|| conflict("extension uninstall requires a registered global artifact"))?;
        let normalized_package = normalized(package);
        let mut targets = vec![resource];
        for candidate in catalog.resources.iter().filter(|candidate| {
            candidate.reference != resource.reference
                && candidate.scope == NativeScope::Global
                && candidate.kind == NativeKind::Extension
                && (candidate.facts["uninstallPackage"] == package
                    || is_versioned_library(candidate, &normalized_package))
        }) {
            if candidate.facts["ownership"] != "unmanaged"
                && candidate.facts["uninstallPackage"] != package
            {
                return Err(conflict(
                    "a versioned library is owned by another installation",
                ));
            }
            targets.push(candidate);
        }
        Ok((package, targets))
    }
}

pub(super) async fn uninstall(
    service: &Service,
    resource: &NativeResource,
    package: &str,
) -> ResourceResult<LocalResourceResult> {
    let bin = service.config.rpi_bin.clone();
    let cwd = service.config.project.clone();
    let args = ["uninstall".into(), package.into()];
    let (success, _, stderr) = tokio::task::spawn_blocking(move || invoke(&bin, &cwd, &args))
        .await
        .map_err(|_| ResourceError {
            kind: ResourceErrorKind::Unavailable,
            message: "native uninstall worker failed".into(),
        })??;
    let outcome = if success {
        "removed"
    } else if String::from_utf8_lossy(&stderr).contains("resource scope is in use") {
        "inUse"
    } else {
        "rejected"
    };
    Ok(LocalResourceResult {
        success,
        diagnostics: String::new(),
        observation: json!({
            "operation": "remove", "scope": resource.scope, "kind": resource.kind,
            "name": resource.name, "data": {"outcome": outcome},
        }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::portal::matches_portal_update;
    use work_node_api::api::{PortalInstall, PortalUpdate};

    #[test]
    fn portal_update_uses_the_registered_artifact_and_its_release_origin() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path().canonicalize().unwrap();
        let artifact = "rpi_acp-v0.2.26-8152483f2be441659c95bd70b7dfb870.dll";
        let repo = "https://github.com/pi-rust/rpi-extension";
        let hash = "a".repeat(64);
        let record = json!({
            "name": "rpi-acp", "version": "0.2.26", "artifacts": [artifact],
            "prebuilt": {"repository": repo, "library_sha256": hash}
        });
        let registry = root.join("native-packages.json");
        std::fs::write(&registry, json!([record]).to_string()).unwrap();
        let facts = json!({
            "scope": "global", "kind": "extension", "ownership": "legacy-native",
            "installed": true, "version": "0.2.26", "path": root.join("extensions").join(artifact),
            "observed": {"files": [{"path": ".", "sha256": hash}]}
        });
        let mut items = [facts.clone()];
        add_registered_packages(&mut items);
        let [facts_with_origin] = items;
        assert_eq!(facts_with_origin["uninstallPackage"], "rpi-acp");
        assert_eq!(facts_with_origin["portal"]["repository"], repo);
        let mut resource = NativeResource {
            reference: "1".repeat(64),
            scope: NativeScope::Global,
            kind: NativeKind::Extension,
            name: artifact.trim_end_matches(".dll").into(),
            facts: facts_with_origin,
        };
        let mut update = PortalInstall {
            name: "rpi-acp".into(),
            version: "0.2.28".into(),
            repository: repo.into(),
            scope: resource.scope,
            kind: Some(NativeKind::Extension),
            trusted: true,
            update: Some(PortalUpdate {
                reference: resource.reference.clone(),
                version: "0.2.26".into(),
            }),
            copy: None,
        };
        assert!(matches_portal_update(&update, &resource));
        update.repository = "https://github.com/example/other".into();
        assert!(!matches_portal_update(&update, &resource));
        update.repository = repo.into();

        let mut items = [facts.clone()];
        items[0]["observed"]["files"][0]["sha256"] = json!("b".repeat(64));
        add_registered_packages(&mut items);
        let [changed] = items;
        resource.facts = changed;
        assert!(!matches_portal_update(&update, &resource));

        std::fs::write(&registry, json!([record, record]).to_string()).unwrap();
        let mut items = [facts];
        add_registered_packages(&mut items);
        assert!(items[0]["portal"].is_null());
    }
}
