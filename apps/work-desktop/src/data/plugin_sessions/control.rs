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
    node: std::sync::OnceLock<NodeGrant>,
    lost: std::sync::atomic::AtomicBool,
    plugin: String,
    handle: String,
    until: Instant,
    changed: watch::Receiver<()>,
    revision: u64,
}
impl Lease {
    fn live(&self, revision: u64) -> bool {
        !self.lost.load(std::sync::atomic::Ordering::Acquire)
            && self.revision == revision
            && Instant::now() < self.until
            && matches!(self.changed.has_changed(), Ok(false))
    }
}

pub(crate) fn owner(id: &str, revision: u64) -> Option<String> {
    let lease = REGISTRY.lock().ok()?.get(id)?.lease.upgrade()?;
    lease.live(revision).then(|| lease.plugin.clone())
}

pub(crate) fn take_over(id: &str) {
    if let Ok(mut registry) = REGISTRY.lock()
        && let Some(slot) = registry.remove(id)
        && let Some(owner) = slot.lease.upgrade()
        && let Some(grant) = owner.node.get()
    {
        grant.release();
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
            node: std::sync::OnceLock::new(),
            lost: std::sync::atomic::AtomicBool::new(false),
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

use super::{Node, Target};
use work_client::WorkspaceClient;
use work_core::api::{SessionControlRequest as Op, SessionWrite};

/// Kept entirely on the host. Cancellation drops a reservation even if the panel closes in a prompt.
pub(crate) struct NodeGrant {
    client: WorkspaceClient,
    runtime: tokio::runtime::Handle,
    session: String,
    project: String,
    key: String,
    lease: bool,
}
impl NodeGrant {
    fn release(&self) {
        let client = self.client.clone();
        let project = self.project.clone();
        let session = self.session.clone();
        let key = self.key.clone();
        let op = if self.lease {
            Op::Release { lease: key }
        } else {
            Op::Abandon { ticket: key }
        };
        self.runtime.spawn(async move {
            let _ = client.plugin_control(&project, &session, op).await;
        });
    }
    async fn request(
        client: WorkspaceClient,
        project: String,
        session: String,
        op: Op,
        lease: bool,
    ) -> Result<Self, String> {
        let result = client
            .plugin_control(&project, &session, op)
            .await
            .map_err(|_| DENIED)?;
        let key = result[if lease { "lease" } else { "ticket" }]
            .as_str()
            .ok_or(DENIED)?
            .to_owned();
        Ok(Self {
            client,
            project,
            session,
            key,
            lease,
            runtime: tokio::runtime::Handle::current(),
        })
    }
    pub(crate) async fn acquire(&self, seconds: u64) -> Result<Self, String> {
        Self::request(
            self.client.clone(),
            self.project.clone(),
            self.session.clone(),
            Op::Acquire {
                ticket: self.key.clone(),
                seconds,
            },
            true,
        )
        .await
    }
}
impl Drop for NodeGrant {
    fn drop(&mut self) {
        self.release();
    }
}
impl Permit {
    pub(crate) async fn reserve(
        &self,
        node: &Node,
        project: &str,
    ) -> Result<Arc<NodeGrant>, String> {
        self.check()?;
        let lease = self
            .owner
            .as_ref()
            .and_then(|l| l.node.get())
            .map(|grant| grant.key.clone());
        let client = node.client.clone();
        let id = self.id.clone();
        let project = project.to_owned();
        let grant = node
            .provider_request_runtime()
            .spawn(NodeGrant::request(
                client,
                project,
                id,
                Op::Prepare { lease },
                false,
            ))
            .await
            .map_err(|_| DENIED)??;
        self.check()?;
        Ok(Arc::new(grant))
    }
}
impl Lease {
    pub(crate) async fn release(&self) -> Result<bool, String> {
        let Some(grant) = self.node.get() else {
            return Ok(false);
        };
        let client = grant.client.clone();
        let project = grant.project.clone();
        let id = grant.session.clone();
        let lease = grant.key.clone();
        let result = grant
            .runtime
            .spawn(async move {
                client
                    .plugin_control(&project, &id, Op::Release { lease })
                    .await
            })
            .await
            .map_err(|_| DENIED)?
            .map_err(|_| DENIED)?;
        self.lost.store(true, std::sync::atomic::Ordering::Release);
        Ok(result["released"] == true)
    }
    pub(crate) fn attach(self: &Arc<Self>, grant: NodeGrant) -> Result<(), String> {
        let runtime = grant.runtime.clone();
        self.node.set(grant).map_err(|_| DENIED.to_owned())?;
        let weak = Arc::downgrade(self);
        runtime.spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(1)).await;
                let Some(owner) = weak.upgrade() else {
                    break;
                };
                let Some(grant) = owner.node.get() else {
                    break;
                };
                if !owner.live(owner.revision) {
                    grant.release();
                    break;
                }
                let status = grant
                    .client
                    .plugin_control(
                        &grant.project,
                        &grant.session,
                        Op::Check {
                            lease: grant.key.clone(),
                        },
                    )
                    .await;
                if !status.is_ok_and(|value| value["active"] == true) {
                    owner.lost.store(true, std::sync::atomic::Ordering::Release);
                    grant.release();
                    break;
                }
            }
        });
        Ok(())
    }
}
impl Target {
    pub(super) async fn write<T: serde::de::DeserializeOwned>(
        &self,
        client: &WorkspaceClient,
        project: &str,
        write: SessionWrite,
    ) -> Result<T, String> {
        let ticket = if let Some(ticket) = &self.ticket {
            ticket.clone()
        } else {
            // Direct internal requests without a panel still use a node ticket.
            Arc::new(
                NodeGrant::request(
                    client.clone(),
                    project.to_owned(),
                    self.id.clone(),
                    Op::Prepare { lease: None },
                    false,
                )
                .await?,
            )
        };
        if ticket.project != project || ticket.session != self.id || ticket.lease {
            return Err(DENIED.into());
        }
        let result = client
            .plugin_control(
                project,
                &self.id,
                Op::Execute {
                    ticket: ticket.key.clone(),
                    write: Box::new(write),
                },
            )
            .await
            .map_err(|_| DENIED)?;
        serde_json::from_value(result).map_err(|_| "节点写入回执无效。".into())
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
