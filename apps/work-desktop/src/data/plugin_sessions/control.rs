//! Session IDs are unique in the device's local node. Remote panels cannot participate.
use super::Request;
use std::{
    collections::HashMap,
    sync::{Arc, LazyLock, Mutex, Weak},
    time::{Duration, Instant},
};
use tokio::sync::watch;

const DENIED: &str = "其他插件正在控制该会话，或用户已接管。请重新申请控制权。";
static REGISTRY: LazyLock<Mutex<HashMap<String, Slot>>> = LazyLock::new(Mutex::default);

#[derive(Default)]
struct Slot {
    epoch: Arc<()>,
    lease: Weak<Lease>,
    busy: Weak<()>,
}

pub(crate) struct Lease {
    plugin: String,
    handle: String,
    until: Instant,
    changed: watch::Receiver<()>,
    revision: u64,
}
impl Lease {
    fn live(&self, revision: u64) -> bool {
        self.revision == revision
            && Instant::now() < self.until
            && matches!(self.changed.has_changed(), Ok(false))
    }
}

pub(crate) fn owner(id: &str, revision: u64) -> Option<String> {
    let lease = REGISTRY.lock().ok()?.get(id)?.lease.upgrade()?;
    lease.live(revision).then(|| lease.plugin.clone())
}

pub(crate) fn take_over(id: &str) {
    if let Ok(mut registry) = REGISTRY.lock() {
        registry.remove(id);
    }
}

/// Hold a serial write permit across admission. A user action invalidates even an open prompt.
pub(crate) struct Permit {
    id: String,
    epoch: Arc<()>,
    _busy: Arc<()>,
    revision: u64,
    owner: Option<Arc<Lease>>,
}
impl Permit {
    pub(crate) fn needed(request: &Request) -> bool {
        matches!(
            request,
            Request::Resource(super::resources::Op::Apply { .. })
                | Request::Acquire { .. }
                | Request::Send { .. }
                | Request::Steer { .. }
                | Request::FollowUp { .. }
                | Request::Stop { .. }
                | Request::CallTool(_)
                | Request::Configure { .. }
                | Request::Archive { .. }
                | Request::Fork { .. }
                | Request::Resume { .. }
        )
    }
    pub(crate) fn begin(
        id: &str,
        handle: &str,
        revision: u64,
        previous: Option<&Arc<Lease>>,
        acquiring: bool,
    ) -> Result<Self, String> {
        let mut registry = REGISTRY.lock().map_err(|_| DENIED)?;
        registry.retain(|_, slot| {
            slot.busy.strong_count() > 0
                || slot
                    .lease
                    .upgrade()
                    .is_some_and(|lease| lease.live(lease.revision))
        });
        let slot = registry.entry(id.to_owned()).or_default();
        if slot.busy.strong_count() > 0 {
            return Err(DENIED.into());
        }
        if slot
            .lease
            .upgrade()
            .is_some_and(|lease| lease.revision > revision)
        {
            return Err(DENIED.into());
        }
        let owner = slot.lease.upgrade().filter(|lease| lease.live(revision));
        if let Some(owner) = &owner {
            if owner.handle != handle || previous.is_none_or(|lease| !Arc::ptr_eq(lease, owner)) {
                return Err(DENIED.into());
            }
        } else if previous.is_some() && !acquiring {
            return Err(DENIED.into());
        }
        let busy = Arc::new(());
        slot.busy = Arc::downgrade(&busy);
        Ok(Self {
            id: id.into(),
            epoch: slot.epoch.clone(),
            _busy: busy,
            revision,
            owner,
        })
    }
    fn check_slot(&self, slot: &Slot) -> Result<(), String> {
        if !Arc::ptr_eq(&self.epoch, &slot.epoch)
            || self
                .owner
                .as_ref()
                .is_some_and(|owner| !owner.live(self.revision))
        {
            return Err(DENIED.into());
        }
        Ok(())
    }
    pub(crate) fn check(&self) -> Result<(), String> {
        let registry = REGISTRY.lock().map_err(|_| DENIED)?;
        self.check_slot(registry.get(&self.id).ok_or(DENIED)?)
    }
    pub(crate) fn acquire(
        &self,
        plugin: String,
        handle: String,
        seconds: u64,
        changed: watch::Receiver<()>,
    ) -> Result<Arc<Lease>, String> {
        let mut registry = REGISTRY.lock().map_err(|_| DENIED)?;
        let slot = registry.get_mut(&self.id).ok_or(DENIED)?;
        self.check_slot(slot)?;
        let lease = Arc::new(Lease {
            plugin,
            handle,
            until: Instant::now() + Duration::from_secs(seconds),
            changed,
            revision: self.revision,
        });
        if !lease.live(self.revision) {
            return Err(DENIED.into());
        }
        slot.lease = Arc::downgrade(&lease);
        Ok(lease)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn concurrent_handles_never_steal_control_or_survive_manual_takeover() {
        let id = "exclusive";
        let (navigation, changed) = watch::channel(());
        let begin = |handle, owner| Permit::begin(id, handle, 7, owner, false);
        let grant = begin("one", None).unwrap();
        assert!(begin("two", None).is_err());
        let lease = grant
            .acquire("first".into(), "one".into(), 30, changed.clone())
            .unwrap();
        drop(grant);
        assert!(begin("two", None).is_err());
        assert!(Permit::begin(id, "other", 6, None, false).is_err());
        assert!(begin("two", None).is_err());
        let pending = begin("one", Some(&lease)).unwrap();
        assert_eq!(owner(id, 7).as_deref(), Some("first"));
        take_over(id);
        assert!(owner(id, 7).is_none());
        assert!(pending.check().is_err());
        assert!(begin("one", Some(&lease)).is_err());
        let permit = begin("two", None).unwrap();
        let other = permit
            .acquire("second".into(), "two".into(), 30, changed)
            .unwrap();
        drop(permit);
        drop(navigation);
        assert!(begin("two", Some(&other)).is_err());
        assert!(begin("three", None).is_ok());
    }
}
