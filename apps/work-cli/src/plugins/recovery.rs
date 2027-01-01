//! `rpi-work plugin-transactions`. Only an exclusive, in-process owner can
//! inspect local receipts. Registration never calls a native installer.
use super::{Archive, HOST_VERSION, Record, Store, canonical_plugin_id};
use serde_json::json;
use std::{collections::BTreeSet, path::Path};
use work_client::WorkspaceClient;
use work_plugin_api::{Manifest, NativeKind, is_digest};

const LOCAL_ONLY: &str = "plugin_transaction_local_owner_required";
const INVALID: &str = "plugin_transaction_arguments";
const STALE: &str = "plugin_transaction_review_changed";
const DENIED: &str = "plugin_transaction_registration_unavailable";

pub(crate) enum Operation {
    List,
    Inspect(String, Option<String>),
    Register(String, String, String),
    Archive(String, String),
}

impl Operation {
    pub(super) fn parse(args: &[String]) -> Result<Self, String> {
        if args
            .iter()
            .any(|s| s.trim().is_empty() || s.starts_with('-'))
        {
            return Err(INVALID.into());
        }
        match args {
            [] => Ok(Self::List),
            [op] if op == "list" => Ok(Self::List),
            [op, id] if op == "inspect" => Ok(Self::Inspect(id.clone(), None)),
            [op, id, path] if op == "inspect" => Ok(Self::Inspect(id.clone(), Some(path.clone()))),
            [op, id, path, confirmation] if op == "register" && is_digest(confirmation) => Ok(
                Self::Register(id.clone(), path.clone(), confirmation.clone()),
            ),
            [op, id, confirmation] if op == "archive" && is_digest(confirmation) => {
                Ok(Self::Archive(id.clone(), confirmation.clone()))
            }
            _ => Err(INVALID.into()),
        }
    }

    pub(super) async fn run(self) -> Result<(), String> {
        let guard = work_host::plugins::start_resource_owner()?;
        let result = self
            .apply(work_host::client().as_ref(), guard.node_id())
            .await;
        result.and(guard.checked_shutdown())
    }

    async fn apply(self, client: Option<&WorkspaceClient>, node: &str) -> Result<(), String> {
        let Some(WorkspaceClient::Local(client)) = client else {
            return Err(LOCAL_ONLY.into());
        };
        let owner = client.node_owner();
        let result = match self {
            Self::List => json!(
                owner
                    .local_plugin_transactions()
                    .await
                    .map_err(|e| e.to_string())?
            ),
            Self::Archive(id, confirmation) => {
                owner
                    .archive_local_plugin_transaction(&id, &confirmation)
                    .await
                    .map_err(|e| e.to_string())?;
                json!({"archived":id})
            }
            Self::Inspect(id, path) => {
                let input = path
                    .map(|p| Archive::read(Path::new(&p), HOST_VERSION))
                    .transpose()?;
                let archive = input.as_ref().map(|(a, _)| a);
                let review = owner
                    .inspect_local_plugin_transaction(&id, archive)
                    .await
                    .map_err(|e| e.to_string())?;
                let mut output = json!({"review":review});
                if let Some(archive) = archive {
                    let manifest = archive.manifest();
                    output["plugin"] = json!({"id":manifest.id,"version":manifest.version});
                    let store = Store::load()?;
                    let status = registration_status(&store, archive);
                    output["registry"] = json!(status);
                    if let Some(check) = review.registration_check.as_ref()
                        && status == "eligible"
                    {
                        output["registerConfirmation"] = json!(confirmation(
                            node,
                            store.revision,
                            &review.archive_confirmation,
                            check
                        ));
                    }
                }
                output
            }
            Self::Register(id, path, expected) => {
                let (archive, bytes) = Archive::read(Path::new(&path), HOST_VERSION)?;
                let store = Store::load()?;
                if registration_status(&store, &archive) != "eligible" {
                    return Err(DENIED.into());
                }
                // Normal policy, version, pin and permission checks. Pending
                // holds the registry lock through review and the atomic commit.
                let pending = Store::install_with_inspector_grants(
                    &archive,
                    None,
                    prior(&store, &archive),
                    BTreeSet::new(),
                )?;
                if Store::load()?.revision != store.revision {
                    return Err(STALE.into());
                }
                let review = owner
                    .inspect_local_plugin_transaction(&id, Some(&archive))
                    .await
                    .map_err(|e| e.to_string())?;
                let check = review.registration_check.as_ref().ok_or(DENIED)?;
                if confirmation(node, store.revision, &review.archive_confirmation, check)
                    != expected
                {
                    return Err(STALE.into());
                }
                pending.commit_with_archive(&bytes)?;
                let saved = Store::load()?;
                if prior(&saved, &archive).is_none_or(|record| record.sha256 != archive.sha256()) {
                    return Err("plugin_transaction_registration_unconfirmed".into());
                }
                json!({"registered":archive.manifest().id,"sha256":archive.sha256(),"receiptRetained":id})
            }
        };
        println!("{result}");
        Ok(())
    }
}

fn prior<'a>(store: &'a Store, archive: &Archive) -> Option<&'a Record> {
    let id = canonical_plugin_id(&archive.manifest().id);
    store
        .records()
        .iter()
        .find(|record| canonical_plugin_id(&record.manifest.id) == id)
}

fn targets(manifest: &Manifest) -> impl Iterator<Item = (NativeKind, &str)> {
    manifest
        .resources
        .iter()
        .map(|r| (r.kind, r.name.as_str()))
        .chain(
            manifest
                .dependencies
                .iter()
                .map(|d| (d.kind, d.name.as_str())),
        )
}

fn shared(manifest: &Manifest, other: &Manifest) -> bool {
    canonical_plugin_id(&manifest.id) != canonical_plugin_id(&other.id)
        && targets(manifest).any(|(kind, name)| {
            targets(other).any(|(k, n)| k == kind && n.eq_ignore_ascii_case(name))
        })
}

fn registration_status(store: &Store, archive: &Archive) -> &'static str {
    let manifest = archive.manifest();
    if let Some(previous) = prior(store, archive) {
        if previous.sha256 == archive.sha256() {
            return "already_registered";
        }
        if !previous.enabled
            || previous.development
            || previous.source.is_some()
            || !previous.inspector_grants.is_empty()
        {
            return "review_existing_registration";
        }
    }
    if store
        .records()
        .iter()
        .any(|record| shared(manifest, &record.manifest))
    {
        return "shared";
    }
    if manifest.background.is_some()
        || archive
            .inspector_bundle()
            .is_some_and(|bundle| !bundle.actions().is_empty())
    {
        return "review_permissions";
    }
    "eligible"
}

fn confirmation(node: &str, revision: u64, review: &str, check: &str) -> String {
    Archive::digest(
        json!(["register", node, revision, review, check])
            .to_string()
            .as_bytes(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn remote_clients_even_with_local_control_have_no_recovery_access() {
        use work_client::WorkClient;
        let url = "http://127.0.0.1:1/";
        for client in [
            None,
            Some(WorkspaceClient::Remote(WorkClient::new(url).unwrap())),
            Some(WorkspaceClient::Remote(
                WorkClient::local_control(url, &"x".repeat(32)).unwrap(),
            )),
        ] {
            assert_eq!(
                Operation::List
                    .apply(client.as_ref(), "test")
                    .await
                    .unwrap_err(),
                LOCAL_ONLY
            );
        }
    }

    #[test]
    fn only_explicit_digest_confirmations_are_accepted() {
        let digest = "1".repeat(64);
        let parse = |args: &[&str]| {
            Operation::parse(&args.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>())
        };
        assert!(matches!(parse(&[]), Ok(Operation::List)));
        assert!(matches!(
            parse(&["inspect", "install-aBc123", "a.tar"]),
            Ok(Operation::Inspect(_, Some(_)))
        ));
        assert!(matches!(
            parse(&["register", "install-aBc123", "a.tar", &digest]),
            Ok(Operation::Register(..))
        ));
        assert!(matches!(
            parse(&["archive", "install-aBc123", &digest]),
            Ok(Operation::Archive(..))
        ));
        for args in [
            &["register", "install-aBc123", "a.tar"][..],
            &["archive", "install-aBc123", "yes"],
            &["inspect", "--all"],
            &["retry", "install-aBc123"],
            &["archive", "install-aBc123", &digest, "extra"],
        ] {
            assert!(parse(args).is_err());
        }
    }

    #[test]
    fn review_expires_on_owner_registry_or_native_change() {
        let original = confirmation("node", 7, "review", "facts");
        for changed in [
            confirmation("other", 7, "review", "facts"),
            confirmation("node", 8, "review", "facts"),
            confirmation("node", 7, "replaced", "facts"),
            confirmation("node", 7, "review", "changed"),
        ] {
            assert_ne!(original, changed);
        }
    }

    #[test]
    fn dependencies_of_other_plugins_count_as_sharing() {
        let manifest = |id: &str, kind: &str, name: &str| -> Manifest {
            serde_json::from_value(json!({"schemaVersion":2,"id":id,"name":"Fixture","version":"1.0.0","engines":{"work":"*"},"dependencies":[{"kind":kind,"name":name,"version":"^1"}]})).unwrap()
        };
        let original = manifest("alpha", "skill", "helper");
        assert!(shared(&original, &manifest("beta", "skill", "Helper")));
        assert!(!shared(&original, &manifest("beta", "package", "helper")));
        assert!(!shared(&original, &original));
    }
}
