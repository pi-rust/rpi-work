//! One volatile snapshot per node catalog. Only trusted owner adapters call this API.
use super::{mobile, Host, Registry};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, sync::Arc};

type Live = Arc<dyn Fn() -> bool + Send + Sync>;

pub(super) struct Store {
    revision: String,
    publisher: Option<Live>,
    items: Vec<Preference>,
}

impl Default for Store {
    fn default() -> Self {
        Self {
            revision: Registry::fresh_revision(),
            publisher: None,
            items: Vec::new(),
        }
    }
}

// Require objects even for nested entries. Derived structs alone also accept
// positional arrays. Feed the original map to serde to preserve duplicate keys.
macro_rules! object {
    ($name:ident { $($key:ident: $ty:ty),+ }) => {
        #[derive(Clone, Serialize)]
        pub struct $name { $($key: $ty),+ }
        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
                struct Visitor;
                impl<'de> serde::de::Visitor<'de> for Visitor {
                    type Value = $name;
                    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        f.write_str("a mobile visibility object")
                    }
                    fn visit_map<M: serde::de::MapAccess<'de>>(self, map: M) -> Result<Self::Value, M::Error> {
                        #[derive(Deserialize)]
                        #[serde(deny_unknown_fields)]
                        struct Fields { $($key: $ty),+ }
                        let fields = Fields::deserialize(serde::de::value::MapAccessDeserializer::new(map))?;
                        Ok($name { $($key: fields.$key),+ })
                    }
                }
                de.deserialize_map(Visitor)
            }
        }
    };
}
object!(Preference {
    plugin: String,
    id: String,
    sha256: String,
    visible: bool
});
object!(Read { generation: String });
object!(Snapshot { generation: String, revision: String, items: Vec<Preference> });

/// A read cannot be serialized until the publishing lease has been checked.
pub struct Pending {
    generation: String,
    revision: String,
    publisher: Option<Live>,
}

/// A revision reviewed while its publishing login was still valid.
pub struct Publication(Snapshot);

impl Store {
    fn snapshot(&self, generation: String) -> Snapshot {
        Snapshot {
            generation,
            revision: self.revision.clone(),
            items: self.items.clone(),
        }
    }
}

impl Host {
    /// Pin a read under the requesting owner's authorization guard.
    pub fn read_mobile_visibility(&self, request: Read) -> Option<Pending> {
        let r = self.registry.lock().ok()?;
        (r.generation == request.generation).then(|| Pending {
            generation: request.generation,
            revision: r.visibility.revision.clone(),
            publisher: r.visibility.publisher.clone(),
        })
    }

    /// Validate the exact publishing login outside registry and policy locks,
    /// then verify both pins again. Revocation rotates even an empty revision.
    pub fn finish_mobile_visibility(&self, pending: Pending) -> Option<Snapshot> {
        let expired = pending.publisher.is_some_and(|live| !live());
        let mut r = self.registry.lock().ok()?;
        if r.generation != pending.generation || r.visibility.revision != pending.revision {
            return None;
        }
        if expired {
            r.visibility = Store::default();
        }
        Some(r.visibility.snapshot(pending.generation))
    }

    /// Check the reviewed publisher outside authorization locks before a
    /// replacement. The commit still compares both revisions under lock.
    pub fn prepare_mobile_visibility(&self, request: Snapshot) -> Option<Publication> {
        let pending = self.read_mobile_visibility(Read {
            generation: request.generation.clone(),
        })?;
        if pending.revision != request.revision || pending.publisher.is_some_and(|live| !live()) {
            return None;
        }
        Some(Publication(request))
    }

    /// Publish only under the adapter's live owner guard. Bind the snapshot to
    /// that login's revocation check. No projection can change an action grant.
    pub fn publish_mobile_visibility(
        &self,
        Publication(request): Publication,
        live: Live,
    ) -> Option<Snapshot> {
        let mut r = self.registry.lock().ok()?;
        if request.generation != r.generation
            || request.revision != r.visibility.revision
            || request.items.is_empty()
            || request.items.len() > mobile::MAX_ITEMS
        {
            return None;
        }
        let mut allowed = BTreeSet::new();
        for (plugin, record) in &r.records {
            for item in record.granted_items() {
                allowed.insert((plugin, &item.id, &record.bundle.sha256));
            }
        }
        if request.items.len() != allowed.len()
            || !request
                .items
                .iter()
                .all(|item| allowed.remove(&(&item.plugin, &item.id, &item.sha256)))
        {
            return None;
        }
        r.visibility = Store {
            revision: Registry::fresh_revision(),
            publisher: Some(live),
            items: request.items,
        };
        Some(r.visibility.snapshot(request.generation))
    }
}
