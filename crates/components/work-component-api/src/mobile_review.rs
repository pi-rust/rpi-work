//! In-memory mobile change requests. Only the local owner can turn a preview
//! into a registry mutation. No bundle or file path crosses the wire.
use super::{mobile, notify, valid_id, Host, Item, Record, Registry};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    hash::{BuildHasher, RandomState},
    sync::Arc,
    time::{Duration, Instant},
};

const MAX_REVIEWS: usize = 64;
const MAX_PRINCIPAL_BYTES: usize = 256;
const LIFETIME: Duration = Duration::from_secs(10 * 60);
const INVALID: &str = "mobile_review_invalid";
const UNAVAILABLE: &str = "mobile_review_unavailable";
const STALE: &str = "mobile_review_expired";

/// A mobile owner may ask for installation by ID or reduce existing grants.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(
    remote = "Self",
    tag = "operation",
    rename_all = "lowercase",
    deny_unknown_fields
)]
pub enum Request {
    /// Names only. The local owner chooses the file and each grant.
    Install { plugin: String },
    /// Remove a mobile-only installation. Items must be empty.
    Remove {
        plugin: String,
        sha256: String,
        generation: String,
        items: Vec<String>,
    },
    /// Keep exactly this strict subset of granted item IDs.
    Grants {
        plugin: String,
        sha256: String,
        generation: String,
        items: Vec<String>,
    },
}

impl Serialize for Request {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        Self::serialize(self, serializer)
    }
}

// Internally tagged serde enums also accept positional sequences. Only maps
// are a valid HTTP request. Preserve duplicates for the derived visitor.
impl<'de> Deserialize<'de> for Request {
    fn deserialize<D: serde::Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        struct Object;
        impl<'de> serde::de::Visitor<'de> for Object {
            type Value = Request;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a mobile review request object")
            }
            fn visit_map<M: serde::de::MapAccess<'de>>(self, map: M) -> Result<Request, M::Error> {
                Request::deserialize(serde::de::value::MapAccessDeserializer::new(map))
            }
        }
        de.deserialize_map(Object)
    }
}

/// Status for the originating login only.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Pending,
    Approved,
    Rejected,
    Expired,
}

/// An opaque receipt carries neither package data nor the caller identity.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Receipt {
    pub review_id: String,
    pub state: State,
}

/// The operation shown to the local owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    Install,
    Remove,
    Grants,
}

/// An immutable target and scope. Install selections are initially empty.
#[derive(Clone)]
pub struct Review {
    id: String,
    plugin: String,
    generation: String,
    operation: Operation,
    items: Vec<Item>,
    keep: BTreeSet<String>,
    install: Option<Arc<crate::Bundle>>,
}
impl Review {
    /// Receipt identity used to bind the confirmation to the original request.
    pub fn id(&self) -> &str {
        &self.id
    }
    /// Validated package identity.
    pub fn plugin(&self) -> &str {
        &self.plugin
    }
    /// Requested operation.
    pub fn operation(&self) -> Operation {
        self.operation
    }
    /// Current grants or all declarations in the owner's chosen package.
    pub fn items(&self) -> &[Item] {
        &self.items
    }
    /// Item IDs that will remain granted after approval.
    pub fn keep(&self) -> &BTreeSet<String> {
        &self.keep
    }
    /// Version of the selected local package, if present.
    pub fn install_version(&self) -> Option<&str> {
        self.install.as_ref().map(|b| b.manifest.version.as_str())
    }
    /// Validate a local mobile.json file and pin its exact bytes for confirmation.
    pub fn preview_install(
        &self,
        plugin: &str,
        version: &str,
        document: String,
    ) -> Result<Self, String> {
        if self.operation != Operation::Install
            || self.plugin != plugin
            || document.len() > crate::MAX_BUNDLE
        {
            return Err(INVALID.into());
        }
        // Project IDs only to build the package. install_request validates the
        // original document again, including duplicate keys and unknown fields.
        #[derive(Deserialize)]
        struct Id {
            id: String,
        }
        #[derive(Deserialize)]
        struct Entries {
            items: Vec<Id>,
        }
        let entries: Entries = serde_json::from_str(&document).map_err(|_| INVALID)?;
        let all = entries.items.into_iter().map(|item| item.id).collect();
        let bundle = mobile::install_request(plugin, version, document, &all)?.bundle;
        let mut preview = self.clone();
        preview.items = bundle
            .validate_settings()?
            .iter()
            .map(|entry| entry.item(&bundle, &self.generation))
            .collect();
        preview.install = Some(Arc::new(bundle));
        preview.keep.clear();
        Ok(preview)
    }
    /// Change a single grant on a local installation preview only.
    pub fn toggle_install_item(&mut self, id: &str) -> Result<(), String> {
        if self.install.is_none() || !self.items.iter().any(|item| item.id == id) {
            return Err(INVALID.into());
        }
        if !self.keep.remove(id) {
            self.keep.insert(id.into());
        }
        Ok(())
    }
}

struct Entry {
    principal: String,
    current: Arc<dyn Fn() -> bool + Send + Sync>,
    review: Review,
    state: State,
    since: Instant,
}
impl Entry {
    fn check(&mut self, generation: &str) {
        if self.state == State::Pending
            && (self.since.elapsed() >= LIFETIME
                || self.review.generation != generation
                || !(self.current)())
        {
            self.finish(State::Expired);
        }
    }
    fn finish(&mut self, state: State) {
        self.state = state;
        self.since = Instant::now();
    }
    fn receipt(&self) -> Receipt {
        Receipt {
            review_id: self.review.id.clone(),
            state: self.state,
        }
    }
}
#[derive(Default)]
pub(super) struct Queue(BTreeMap<String, Entry>);
impl Registry {
    fn expire_reviews(&mut self) {
        self.reviews.0.retain(|_, entry| {
            entry.check(&self.generation);
            entry.state == State::Pending || entry.since.elapsed() < LIFETIME
        });
    }
    fn pending(&mut self, id: &str) -> Result<&mut Entry, String> {
        let entry = self.reviews.0.get_mut(id).ok_or(UNAVAILABLE)?;
        entry.check(&self.generation);
        if entry.state != State::Pending {
            return Err(STALE.into());
        }
        Ok(entry)
    }

    fn review(&self, request: Request) -> Result<Review, String> {
        let (plugin, operation) = match &request {
            Request::Install { plugin } => (plugin, Operation::Install),
            Request::Remove { plugin, .. } => (plugin, Operation::Remove),
            Request::Grants { plugin, .. } => (plugin, Operation::Grants),
        };
        if !valid_id(plugin) {
            return Err(INVALID.into());
        }
        let mut review = Review {
            id: String::new(),
            plugin: plugin.clone(),
            generation: self.generation.clone(),
            operation,
            items: Vec::new(),
            keep: BTreeSet::new(),
            install: None,
        };
        let record = self.records.get(plugin);
        match request {
            Request::Install { .. } => {
                if record.is_some() {
                    return Err(INVALID.into());
                }
            }
            Request::Remove {
                sha256,
                generation,
                items,
                ..
            }
            | Request::Grants {
                sha256,
                generation,
                items,
                ..
            } => {
                let record = record.ok_or(INVALID)?;
                if generation != self.generation
                    || sha256 != record.bundle.sha256
                    || items.len() > mobile::MAX_ITEMS
                    || (operation == Operation::Remove && !items.is_empty())
                {
                    return Err(INVALID.into());
                }
                review.items = record
                    .granted_items()
                    .map(|e| e.item(&record.bundle, &self.generation))
                    .collect();
                if review.items.is_empty() || items.len() >= review.items.len() {
                    return Err(INVALID.into());
                }
                for id in items {
                    if !review.items.iter().any(|item| item.id == id) || !review.keep.insert(id) {
                        return Err(INVALID.into());
                    }
                }
                // Never remove a mixed package or alter generic grants through
                // mobile review. Require exactly the canonical data-only bundle.
                let document = record.bundle.files.get(mobile::FILE).ok_or(INVALID)?;
                let granted = review.items.iter().map(|item| item.id.clone()).collect();
                let canonical = mobile::install_request(
                    &review.plugin,
                    &record.bundle.manifest.version,
                    document.clone(),
                    &granted,
                )?;
                if canonical.bundle.sha256 != sha256 || canonical.grants != record.grants {
                    return Err(INVALID.into());
                }
            }
        }
        Ok(review)
    }
}

impl Host {
    /// Submit only for a verified login. Use an opaque, login-specific principal.
    /// `current` must be nonblocking, never reenter the host and return false
    /// permanently on revocation. It runs under the component registry lock.
    pub fn request_review(
        &self,
        principal: &str,
        request: Request,
        current: Arc<dyn Fn() -> bool + Send + Sync>,
    ) -> Result<Receipt, String> {
        if principal.trim().is_empty() || principal.len() > MAX_PRINCIPAL_BYTES || !current() {
            return Err(UNAVAILABLE.into());
        }
        let mut r = self.registry.lock().map_err(|_| UNAVAILABLE)?;
        r.expire_reviews();
        if r.reviews.0.len() >= MAX_REVIEWS {
            return Err("mobile_review_full".into());
        }
        let mut review = r.review(request)?;
        if r.reviews.0.values().any(|e| {
            e.state == State::Pending
                && e.principal == principal
                && e.review.plugin == review.plugin
        }) {
            return Err("mobile_review_duplicate".into());
        }
        // Correlation only. A receipt ID never confers access.
        let random = RandomState::new();
        review.id = format!("{:016x}{:016x}", random.hash_one(0), random.hash_one(1));
        if r.reviews.0.contains_key(&review.id) || !current() {
            return Err(UNAVAILABLE.into());
        }
        let entry = Entry {
            principal: principal.into(),
            current,
            review,
            state: State::Pending,
            since: Instant::now(),
        };
        let receipt = entry.receipt();
        r.reviews.0.insert(receipt.review_id.clone(), entry);
        Ok(receipt)
    }

    /// Read a receipt only from its original, still valid login.
    pub fn review_receipt(&self, principal: &str, id: &str) -> Result<Receipt, String> {
        let mut r = self.registry.lock().map_err(|_| UNAVAILABLE)?;
        r.expire_reviews();
        let entry = r
            .reviews
            .0
            .get(id)
            .filter(|e| e.principal == principal && (e.current)())
            .ok_or(UNAVAILABLE)?;
        Ok(entry.receipt())
    }

    /// Nonblocking hint for the local owner UI. Always recheck before decisions.
    pub fn has_pending_reviews(&self) -> bool {
        self.registry.try_lock().is_ok_and(|mut r| {
            r.expire_reviews();
            r.reviews.0.values().any(|e| e.state == State::Pending)
        })
    }

    /// Local owner only. No principal, content or file location is exposed.
    pub fn pending_reviews(&self) -> Result<Vec<Review>, String> {
        let mut r = self.registry.lock().map_err(|_| UNAVAILABLE)?;
        r.expire_reviews();
        Ok(r.reviews
            .0
            .values()
            .filter(|e| e.state == State::Pending)
            .map(|e| e.review.clone())
            .collect())
    }

    /// Local owner only. A late decision never changes a terminal receipt.
    pub fn reject_review(&self, review: &Review) -> Result<(), String> {
        let mut r = self.registry.lock().map_err(|_| UNAVAILABLE)?;
        r.pending(&review.id)?.finish(State::Rejected);
        Ok(())
    }

    /// Local owner only. Commit the exact preview once, with a last lease check
    /// after staging and immediately before the atomic filesystem operation.
    pub fn approve_review(&self, review: &Review) -> Result<(), String> {
        let b = self.builtins.lock().map_err(|_| UNAVAILABLE)?;
        let mut r = self.registry.lock().map_err(|_| UNAVAILABLE)?;
        let entry = r.pending(&review.id)?;
        let id = &review.plugin;
        if b.contains(id)
            || entry.review.plugin != *id
            || entry.review.generation != review.generation
            || entry.review.operation != review.operation
        {
            return Err(INVALID.into());
        }
        let target = self.root.join(format!("{id}.json"));
        let existing = r.records.get(id);
        if let Some(record) = existing {
            if !review.items.first().is_some_and(|item| {
                item.sha256 == record.bundle.sha256 && item.generation == r.generation
            }) {
                return Err(STALE.into());
            }
        } else if review.operation != Operation::Install {
            return Err(STALE.into());
        }
        if review.operation == Operation::Remove {
            r.pending(&review.id)?;
            std::fs::remove_file(target).map_err(|_| UNAVAILABLE)?;
            r.records.remove(id);
        } else {
            let bundle = match existing {
                Some(record) if review.operation == Operation::Grants => record.bundle.clone(),
                None if !review.keep.is_empty() => {
                    review.install.as_deref().ok_or(INVALID)?.clone()
                }
                _ => return Err(INVALID.into()),
            };
            let grants = review
                .keep
                .iter()
                .map(|item| {
                    bundle
                        .manifest
                        .actions
                        .get(item)
                        .map(|a| a.capability.clone())
                        .ok_or(INVALID)
                })
                .collect::<Result<_, _>>()?;
            let mut record = Record {
                bundle,
                grants,
                mobile: Vec::new(),
            };
            record.validate()?;
            if existing.is_none() {
                r.check_capacity(record.granted_items().count())?;
            }
            let staged = self.stage_component(&record).map_err(|_| UNAVAILABLE)?;
            r.pending(&review.id)?;
            if review.operation == Operation::Install {
                staged.persist_noclobber(target).map_err(|_| UNAVAILABLE)?;
            } else {
                staged.persist(target).map_err(|_| UNAVAILABLE)?;
            }
            r.records.insert(id.clone(), record);
        }
        r.reviews
            .0
            .get_mut(&review.id)
            .expect("locked pending review")
            .finish(State::Approved);
        let watchers = r.refresh();
        drop(r);
        drop(b);
        notify(watchers);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capacity_and_expiration_cover_pending_and_terminal_receipts() {
        let root = tempfile::tempdir().unwrap();
        let host = Host::open(root.path().into()).unwrap();
        let submit = |index| {
            host.request_review(
                "login",
                Request::Install {
                    plugin: format!("plugin-{index}"),
                },
                Arc::new(|| true),
            )
        };
        for index in 0..MAX_REVIEWS {
            submit(index).unwrap();
        }
        assert!(submit(MAX_REVIEWS).is_err());
        let review = host.pending_reviews().unwrap().remove(0);
        let age = || {
            host.registry
                .lock()
                .unwrap()
                .reviews
                .0
                .get_mut(review.id())
                .unwrap()
                .since -= LIFETIME
        };
        age();
        assert!(host.reject_review(&review).is_err());
        assert_eq!(
            host.review_receipt("login", review.id()).unwrap().state,
            State::Expired
        );
        age();
        assert!(host.review_receipt("login", review.id()).is_err());
        submit(MAX_REVIEWS).unwrap();
    }
}
