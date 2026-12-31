//! Local owner commands. Private ownership excludes concurrent registry changes
//! between verifying the removal digest and invoking `component_remove`.
use std::{collections::BTreeSet, fs::File, io::Read, path::Path};
use work_client::{WorkspaceClient, mobile};

pub(crate) enum Operation {
    Install(String, String, String, BTreeSet<String>),
    List,
    Remove(String, String),
}

impl Operation {
    pub(super) fn parse(name: &str, args: &[String]) -> Result<Self, String> {
        let invalid = "Expected mobile-install ID VERSION FILE --allow ITEM, mobile-list or mobile-remove ID SHA256";
        match (name, args) {
            ("mobile-install", [id, version, path, flags @ ..])
                if work_plugin_api::is_plugin_id(id)
                    && !path.starts_with('-')
                    && !path.is_empty()
                    && !flags.is_empty() =>
            {
                let mut allowed = BTreeSet::new();
                for pair in flags.chunks(2) {
                    let [flag, item] = pair else {
                        return Err(invalid.into());
                    };
                    if flag != "--allow" || !allowed.insert(item.clone()) {
                        return Err(invalid.into());
                    }
                }
                Ok(Self::Install(
                    id.clone(),
                    version.clone(),
                    path.clone(),
                    allowed,
                ))
            }
            ("mobile-list", []) => Ok(Self::List),
            ("mobile-remove", [id, digest])
                if work_plugin_api::is_plugin_id(id) && work_plugin_api::is_digest(digest) =>
            {
                Ok(Self::Remove(id.clone(), digest.clone()))
            }
            _ => Err(invalid.into()),
        }
    }

    pub(super) async fn run(self) -> Result<(), String> {
        let owner = work_host::plugins::start_resource_owner()?;
        let result = match work_host::client() {
            Some(client @ WorkspaceClient::Local(_)) => self.apply(&client).await,
            _ => Err("Local component owner unavailable".into()),
        };
        result.and(owner.checked_shutdown())
    }

    async fn apply(self, client: &WorkspaceClient) -> Result<(), String> {
        match self {
            Self::Install(id, version, path, grants) => {
                let document = read_document(Path::new(&path))?;
                let request = mobile::install_request(&id, &version, document, &grants)?;
                let installed = client
                    .component_install(request)
                    .await
                    .map_err(|e| e.to_string())?;
                println!(
                    "{}\t{}\t{}",
                    installed.manifest.id, installed.manifest.version, installed.sha256
                );
            }
            Self::List => {
                let catalog = client.mobile_catalog().await.map_err(|e| e.to_string())?;
                println!(
                    "{}",
                    serde_json::to_string(&catalog).map_err(|e| e.to_string())?
                );
            }
            Self::Remove(id, digest) => {
                let catalog = client
                    .component_catalog()
                    .await
                    .map_err(|e| e.to_string())?;
                let Some(record) = catalog
                    .iter()
                    .find(|r| r.manifest.id == id && r.sha256 == digest && r.source == "installed")
                else {
                    return Err("Mobile registration changed".into());
                };
                let manifest = &record.manifest;
                if manifest.runtime.is_some()
                    || !manifest.rpidive_providers.is_empty()
                    || manifest.actions.is_empty()
                    || !manifest
                        .actions
                        .values()
                        .all(|action| action.capability.starts_with("node.mobile."))
                {
                    return Err("Expected a mobile-only component".into());
                }
                client
                    .component_remove(&id)
                    .await
                    .map_err(|e| e.to_string())?;
                if client
                    .component_catalog()
                    .await
                    .map_err(|e| e.to_string())?
                    .iter()
                    .any(|r| r.manifest.id == id)
                {
                    return Err("Mobile removal not confirmed".into());
                }
                println!("Removed {id}");
            }
        }
        Ok(())
    }
}

fn read_document(path: &Path) -> Result<String, String> {
    const LIMIT: u64 = 256 * 1024;
    let invalid = "Expected a regular mobile JSON document up to 256 KiB";
    let metadata = path.symlink_metadata().map_err(|_| invalid)?;
    if !metadata.is_file() || metadata.len() > LIMIT {
        return Err(invalid.into());
    }
    let file = File::open(path).map_err(|_| invalid)?;
    let mut text = String::new();
    file.take(LIMIT + 1)
        .read_to_string(&mut text)
        .map_err(|_| invalid)?;
    if text.len() as u64 > LIMIT {
        return Err(invalid.into());
    }
    Ok(text)
}
