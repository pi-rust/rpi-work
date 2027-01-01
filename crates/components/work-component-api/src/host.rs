//! Node-owned package persistence and capability dispatch. No additional owner,
//! HTTP listener, session database or native plugin ABI is introduced.
use crate::mobile::{self, Catalog, Declaration, Item, Reply};
use crate::{valid_id, Bundle, Call, InstallRequest, Installed, MAX_BUNDLE};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    hash::{BuildHasher, RandomState},
    path::PathBuf,
    sync::{Arc, Mutex, Weak},
    task::{Poll, Waker},
};
#[path = "mobile_review.rs"]
pub mod mobile_review;
mod visibility;

pub type Handler = Arc<dyn Fn(Value, bool) -> Result<Value, String> + Send + Sync>;
struct Capability {
    local_only: bool,
    handler: Handler,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    bundle: Bundle,
    grants: BTreeSet<String>,
    #[serde(skip)]
    mobile: Vec<Declaration>,
}
impl Record {
    fn validate(&mut self) -> Result<(), String> {
        self.mobile = self.bundle.validate_settings()?;
        validate_grants(self)
    }

    fn granted_items(&self) -> impl Iterator<Item = &Declaration> {
        self.mobile.iter().filter(|entry| {
            self.bundle
                .manifest
                .actions
                .get(&entry.id)
                .is_some_and(|action| self.grants.contains(&action.capability))
        })
    }
}

struct Registry {
    reviews: mobile_review::Queue,
    visibility: visibility::Store,
    records: BTreeMap<String, Record>,
    generation: String,
    // Pending owner reads only. Dropping a read releases its task immediately.
    watchers: Vec<Weak<Waker>>,
}

impl Registry {
    fn check_capacity(&self, additional: usize) -> Result<(), String> {
        let total = self
            .records
            .values()
            .flat_map(Record::granted_items)
            .count();
        if total + additional > mobile::MAX_ITEMS {
            return Err("mobile_catalog_full".into());
        }
        Ok(())
    }

    fn fresh_revision() -> String {
        // A per-registry freshness marker only. Never used for authentication.
        use std::fmt::Write;
        let mut revision = String::new();
        for part in 0..4 {
            write!(revision, "{:016x}", RandomState::new().hash_one(part))
                .expect("writing to a String cannot fail");
        }
        revision
    }

    fn refresh(&mut self) -> Vec<Weak<Waker>> {
        self.generation = Self::fresh_revision();
        self.visibility = Default::default();
        std::mem::take(&mut self.watchers)
    }
}

// Never call a runtime waker while holding registry locks.
fn notify(watchers: Vec<Weak<Waker>>) {
    for watcher in watchers.into_iter().filter_map(|w| w.upgrade()) {
        watcher.wake_by_ref();
    }
}

pub struct Host {
    root: PathBuf,
    registry: Mutex<Registry>,
    builtins: Mutex<BTreeSet<String>>,
    handlers: Mutex<BTreeMap<String, Capability>>,
}
impl Host {
    pub fn open(root: PathBuf) -> Result<Self, String> {
        std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
        let root = root.canonicalize().map_err(|e| e.to_string())?;
        let mut records = BTreeMap::new();
        for entry in std::fs::read_dir(&root).map_err(|e| e.to_string())? {
            let e = entry.map_err(|e| e.to_string())?;
            if e.path().extension().and_then(|s| s.to_str()) != Some("json") {
                continue;
            }
            if !e.file_type().map_err(|e| e.to_string())?.is_file()
                || e.metadata().map_err(|e| e.to_string())?.len() > (MAX_BUNDLE + 16384) as u64
            {
                return Err("Invalid installed component file".into());
            }
            let mut r: Record =
                serde_json::from_slice(&std::fs::read(e.path()).map_err(|e| e.to_string())?)
                    .map_err(|e| e.to_string())?;
            r.validate()?;
            if e.file_name().to_str() != Some(&format!("{}.json", r.bundle.manifest.id)) {
                return Err("Component filename mismatch".into());
            }
            records.insert(r.bundle.manifest.id.clone(), r);
        }
        let mut registry = Registry {
            reviews: Default::default(),
            visibility: Default::default(),
            records,
            generation: String::new(),
            watchers: Vec::new(),
        };
        registry.check_capacity(0)?;
        notify(registry.refresh());
        Ok(Self {
            root,
            registry: Mutex::new(registry),
            builtins: Mutex::new(BTreeSet::new()),
            handlers: Mutex::new(BTreeMap::new()),
        })
    }
    pub fn register_capability(
        &self,
        name: &str,
        local_only: bool,
        handler: Handler,
    ) -> Result<(), String> {
        if !valid_id(name) || mobile::reserved(name) {
            return Err("Invalid capability".into());
        }
        let mut h = self
            .handlers
            .lock()
            .map_err(|_| "Component host unavailable")?;
        if h.contains_key(name) {
            return Err("Capability already registered".into());
        }
        h.insert(
            name.into(),
            Capability {
                local_only,
                handler,
            },
        );
        Ok(())
    }
    pub fn register_builtin(&self, bundle: Bundle) -> Result<(), String> {
        if !bundle.validate_settings()?.is_empty() {
            return Err("mobile_explicit_grants_required".into());
        }
        let id = bundle.manifest.id.clone();
        let grants = bundle
            .manifest
            .actions
            .values()
            .map(|a| a.capability.clone())
            .collect();
        let mut b = self
            .builtins
            .lock()
            .map_err(|_| "Component host unavailable")?;
        let mut r = self
            .registry
            .lock()
            .map_err(|_| "Component host unavailable")?;
        if r.records.contains_key(&id) {
            return Err("Component identity already installed".into());
        }
        r.records.insert(
            id.clone(),
            Record {
                bundle,
                grants,
                mobile: Vec::new(),
            },
        );
        b.insert(id);
        let watchers = r.refresh();
        drop(r);
        drop(b);
        notify(watchers);
        Ok(())
    }
    pub fn rpidive_providers(&self) -> Result<Vec<crate::RpiDiveProvider>, String> {
        let r = self
            .registry
            .lock()
            .map_err(|_| "Component host unavailable")?;
        Ok(r.records
            .values()
            .flat_map(|record| record.bundle.manifest.rpidive_providers.clone())
            .collect())
    }

    pub fn catalog(&self) -> Result<Vec<Installed>, String> {
        let b = self
            .builtins
            .lock()
            .map_err(|_| "Component host unavailable")?;
        let r = self
            .registry
            .lock()
            .map_err(|_| "Component host unavailable")?;
        Ok(r.records
            .values()
            .map(|r| Installed {
                manifest: r.bundle.manifest.clone(),
                sha256: r.bundle.sha256.clone(),
                source: if b.contains(&r.bundle.manifest.id) {
                    "bundled"
                } else {
                    "installed"
                }
                .into(),
                enabled: true,
                grants: r.grants.clone(),
            })
            .collect())
    }
    fn stage_component(&self, record: &Record) -> Result<tempfile::NamedTempFile, String> {
        use std::io::Write;
        let mut file = tempfile::NamedTempFile::new_in(&self.root).map_err(|e| e.to_string())?;
        file.write_all(&serde_json::to_vec(record).map_err(|e| e.to_string())?)
            .and_then(|()| file.as_file().sync_all())
            .map_err(|e| e.to_string())?;
        Ok(file)
    }
    pub fn install(&self, request: InstallRequest) -> Result<Installed, String> {
        let id = request.bundle.manifest.id.clone();
        let mut record = Record {
            bundle: request.bundle,
            grants: request.grants,
            mobile: Vec::new(),
        };
        record.validate()?;
        let b = self
            .builtins
            .lock()
            .map_err(|_| "Component host unavailable")?;
        let mut r = self
            .registry
            .lock()
            .map_err(|_| "Component host unavailable")?;
        if b.contains(&id) || r.records.contains_key(&id) {
            return Err("Component already installed; remove before changing versions".into());
        }
        r.check_capacity(record.granted_items().count())?;
        self.stage_component(&record)?
            .persist_noclobber(self.root.join(format!("{id}.json")))
            .map_err(|e| e.to_string())?;
        let installed = Installed {
            manifest: record.bundle.manifest.clone(),
            sha256: record.bundle.sha256.clone(),
            source: "installed".into(),
            enabled: true,
            grants: record.grants.clone(),
        };
        r.records.insert(id, record);
        let watchers = r.refresh();
        drop(r);
        drop(b);
        notify(watchers);
        Ok(installed)
    }
    /// Remove a component on behalf of the local owner.
    pub fn remove(&self, id: &str) -> Result<(), String> {
        self.remove_checked(id, true)
    }

    /// Keep mobile declarations under local control, including packages with no active grants.
    pub fn remove_remote(&self, id: &str) -> Result<(), String> {
        self.remove_checked(id, false)
    }

    fn remove_checked(&self, id: &str, local: bool) -> Result<(), String> {
        if !valid_id(id) {
            return Err("Invalid component identity".into());
        }
        let b = self
            .builtins
            .lock()
            .map_err(|_| "Component host unavailable")?;
        let mut r = self
            .registry
            .lock()
            .map_err(|_| "Component host unavailable")?;
        if b.contains(id) {
            return Err("Bundled component cannot be removed".into());
        }
        // Check the record under the same lock that commits removal. Even an
        // identical ID can be reinstalled with a different declaration.
        let record = r.records.get(id).ok_or("Component not installed")?;
        if !local && record.bundle.requests_mobile() {
            return Err("mobile_local_remove_required".into());
        }
        std::fs::remove_file(self.root.join(format!("{id}.json"))).map_err(|e| e.to_string())?;
        r.records.remove(id);
        let watchers = r.refresh();
        drop(r);
        drop(b);
        notify(watchers);
        Ok(())
    }
    /// Snapshot the currently granted mobile contributions for a verified node owner.
    /// Callers must check owner access on every request.
    pub fn mobile_catalog(&self) -> Result<Catalog, String> {
        self.mobile_snapshot().map(|(_, catalog)| catalog)
    }

    /// Return one atomic revision and catalog, even when no item is granted.
    pub fn mobile_snapshot(&self) -> Result<(String, Catalog), String> {
        let registry = self
            .registry
            .lock()
            .map_err(|_| "mobile_host_unavailable")?;
        let mut items = Vec::new();
        for record in registry.records.values() {
            items.extend(
                record
                    .granted_items()
                    .map(|entry| entry.item(&record.bundle, &registry.generation)),
            );
        }
        Ok((
            registry.generation.clone(),
            Catalog {
                schema_version: mobile::SCHEMA_VERSION,
                items,
            },
        ))
    }

    /// Wait for a change since an owner snapshot. Registration and comparison
    /// share the commit lock. The caller bounds the wait and rechecks access.
    pub async fn mobile_changed(&self, after: &str) -> Result<(), String> {
        let mut current: Option<Arc<Waker>> = None;
        std::future::poll_fn(|cx| {
            let mut registry = self
                .registry
                .lock()
                .map_err(|_| "mobile_host_unavailable")?;
            if registry.generation != after {
                return Poll::Ready(Ok(()));
            }
            if !current.as_ref().is_some_and(|w| w.will_wake(cx.waker())) {
                let next = Arc::new(cx.waker().clone());
                current = Some(next.clone());
                registry.watchers.retain(|w| w.strong_count() != 0);
                registry.watchers.push(Arc::downgrade(&next));
            }
            Poll::Pending
        })
        .await
    }

    /// Resolve an owner-authorized click under the same lock as install and removal.
    /// No handler, panel, or client-supplied arguments participate in execution.
    pub fn mobile_invoke(&self, item: Item) -> Result<Reply, String> {
        let registry = self
            .registry
            .lock()
            .map_err(|_| "mobile_host_unavailable")?;
        let record = registry
            .records
            .get(&item.plugin)
            .ok_or("mobile_item_unavailable")?;
        let entry = record
            .granted_items()
            .find(|entry| entry.id == item.id)
            .filter(|entry| entry.item(&record.bundle, &registry.generation) == item)
            .ok_or("mobile_item_unavailable")?;
        entry.reply(
            item,
            &record.bundle.manifest.version,
            record.granted_items().count(),
        )
    }

    pub fn panel(&self, id: &str, panel: &str) -> Result<String, String> {
        let r = self
            .registry
            .lock()
            .map_err(|_| "Component host unavailable")?;
        let r = r.records.get(id).ok_or("Component unavailable")?;
        let p = r
            .bundle
            .manifest
            .panels
            .iter()
            .find(|p| p.id == panel)
            .ok_or("Panel unavailable")?;
        r.bundle
            .files
            .get(&p.entry)
            .cloned()
            .ok_or("Panel resource missing".into())
    }
    pub fn call(&self, id: &str, call: Call, local: bool) -> Result<Value, String> {
        let cap = {
            let r = self
                .registry
                .lock()
                .map_err(|_| "Component host unavailable")?;
            let r = r.records.get(id).ok_or("Component unavailable")?;
            if call
                .expected_sha256
                .as_ref()
                .is_some_and(|expected| *expected != r.bundle.sha256)
            {
                return Err("Component changed; resolve its capability again".into());
            }
            let a = r
                .bundle
                .manifest
                .actions
                .get(&call.action)
                .ok_or("Action not declared")?;
            if mobile::reserved(&a.capability) {
                return Err("mobile_invocation_required".into());
            }
            if a.local_only && !local {
                return Err("Action requires the local owner".into());
            }
            if !r.grants.contains(&a.capability) {
                return Err("Capability not granted".into());
            }
            a.capability.clone()
        };
        let handler = {
            let h = self
                .handlers
                .lock()
                .map_err(|_| "Component host unavailable")?;
            let c = h.get(&cap).ok_or("Capability unavailable")?;
            if c.local_only && !local {
                return Err("Capability requires the local owner".into());
            }
            c.handler.clone()
        };
        handler(call.arguments, local)
    }
}
fn validate_grants(r: &Record) -> Result<(), String> {
    let requested: BTreeSet<_> = r
        .bundle
        .manifest
        .actions
        .values()
        .map(|a| &a.capability)
        .collect();
    if r.grants.iter().any(|g| !requested.contains(g)) {
        return Err("Grant not requested by component".into());
    }
    Ok(())
}
