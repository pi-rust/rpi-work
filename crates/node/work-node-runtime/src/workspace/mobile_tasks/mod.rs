//! Owner-initiated audit of the granted mobile bindings of one installation.
//! No generic jobs, component handlers, panels or session content are accessed.
use super::{LocalError, LocalWorkspace, WorkspaceError};
use std::{
    future::Future,
    sync::{Arc, Mutex, Weak},
    time::{Duration, Instant},
};
use tokio::sync::watch;
use work_component_api::mobile::{
    AUDIT_CANCEL, AUDIT_START, AUDIT_STATUS, AuditCancel, AuditProgress, AuditRead, AuditState,
    Item,
};

// Bound aggregate receipt storage across listeners. An installation has at most
// 32 actions. Rate-limit metadata scans to one per second per running audit.
const MAX_RECEIPTS: usize = 64;
const CHECK_INTERVAL: Duration = Duration::from_secs(1);
const RECEIPT_LIFETIME: Duration = Duration::from_secs(600);
const ID_BYTES: usize = 16;
static RECEIPTS: Mutex<Vec<Receipt>> = Mutex::new(Vec::new());

struct Receipt {
    node: Weak<LocalWorkspace>,
    principal: String,
    created: Instant,
    progress: watch::Sender<AuditProgress>,
}

impl Receipt {
    fn matches(&self, node: &Arc<LocalWorkspace>, principal: &str, item: &Item) -> bool {
        let data = self.progress.borrow();
        self.node.ptr_eq(&Arc::downgrade(node))
            && self.principal == principal
            && data.plugin == item.plugin
            && data.generation == item.generation
    }
}

fn unavailable() -> WorkspaceError {
    LocalError::InvalidInput("mobile_task_unavailable".into()).into()
}

fn receipts() -> Result<std::sync::MutexGuard<'static, Vec<Receipt>>, WorkspaceError> {
    let mut receipts = RECEIPTS.lock().map_err(|_| unavailable())?;
    receipts.retain(|r| r.node.strong_count() != 0 && r.created.elapsed() < RECEIPT_LIFETIME);
    Ok(receipts)
}

fn task_id() -> Result<String, WorkspaceError> {
    let mut bytes = [0; ID_BYTES];
    getrandom::fill(&mut bytes).map_err(|_| unavailable())?;
    Ok(format!("{:032x}", u128::from_be_bytes(bytes)))
}

/// Check the original declaration, never an arbitrary `show` item with the same ID.
fn bindings(
    node: &LocalWorkspace,
    item: &Item,
    permission: &str,
) -> Result<Vec<Item>, WorkspaceError> {
    drop(node.lock()?);
    let mut pinned = item.clone();
    if item.operation != "show" || item.id != AUDIT_STATUS {
        return Err(unavailable());
    }
    pinned.operation = "audit".into();
    let mut catalog = node
        .component_host()
        .mobile_catalog()
        .map_err(|_| unavailable())?
        .items;
    catalog.retain(|other| other.plugin == item.plugin);
    if !catalog.contains(&pinned)
        || !catalog
            .iter()
            .any(|other| other.operation == "audit" && other.id == permission)
    {
        return Err(unavailable());
    }
    Ok(catalog)
}

fn check(node: &LocalWorkspace, status: &Item, target: &Item) -> bool {
    if !bindings(node, status, AUDIT_START).is_ok_and(|items| items.contains(target)) {
        return false;
    }
    let Ok(catalog) = node.component_catalog() else {
        return false;
    };
    let Some(record) = catalog.iter().find(|r| r.manifest.id == target.plugin) else {
        return false;
    };
    record.enabled
        && record.sha256 == target.sha256
        && record
            .manifest
            .actions
            .get(&target.id)
            .is_some_and(|action| {
                !action.local_only
                    && action.capability == format!("node.mobile.{}", target.id)
                    && record.grants.contains(&action.capability)
            })
        && bindings(node, status, AUDIT_START).is_ok_and(|items| items.contains(target))
}

async fn run(
    node: Weak<LocalWorkspace>,
    status: Item,
    items: Vec<Item>,
    progress: watch::Sender<AuditProgress>,
) {
    for item in items {
        tokio::time::sleep(CHECK_INTERVAL).await;
        if progress.borrow().state != AuditState::Running {
            return;
        }
        let ok = node
            .upgrade()
            .is_some_and(|node| check(&node, &status, &item));
        progress.send_modify(|data| {
            if data.state != AuditState::Running {
                return;
            }
            if ok {
                data.completed += 1;
                if data.completed == data.total {
                    data.state = AuditState::Completed;
                }
            } else {
                data.state = AuditState::Failed;
            }
        });
        if !ok {
            return;
        }
    }
}

fn stop(progress: &watch::Sender<AuditProgress>) {
    progress.send_if_modified(|data| {
        if data.state != AuditState::Running {
            return false;
        }
        data.state = AuditState::Cancelled;
        true
    });
}

impl LocalWorkspace {
    /// Start only on explicit request with both status and start grants. The
    /// transport supplies the authenticated login and its invalidation signal.
    pub fn mobile_task_start(
        self: &Arc<Self>,
        principal: &str,
        item: Item,
        revoked: impl Future<Output = ()> + Send + 'static,
    ) -> Result<AuditProgress, WorkspaceError> {
        let mut receipts = receipts()?;
        let items = bindings(self, &item, AUDIT_START)?;
        let node = Arc::downgrade(self);
        receipts
            .retain(|r| !r.node.ptr_eq(&node) || r.progress.borrow().generation == item.generation);
        if principal.is_empty()
            || receipts.iter().any(|r| {
                r.matches(self, principal, &item)
                    && r.progress.borrow().state == AuditState::Running
            })
        {
            return Err(unavailable());
        }
        let data = AuditProgress {
            plugin: item.plugin.clone(),
            generation: item.generation.clone(),
            task_id: task_id()?,
            state: AuditState::Running,
            completed: 0,
            total: items.len(),
        };
        receipts.retain(|r| !r.matches(self, principal, &item));
        if receipts.len() >= MAX_RECEIPTS {
            return Err(unavailable());
        }
        let progress = watch::channel(data.clone()).0;
        receipts.push(Receipt {
            node: node.clone(),
            principal: principal.into(),
            created: Instant::now(),
            progress: progress.clone(),
        });
        tokio::spawn(async move {
            tokio::select! {
                biased;
                () = revoked => stop(&progress),
                () = run(node, item, items, progress.clone()) => (),
            }
        });
        Ok(data)
    }

    /// Resolve a pinned task and subscribe under the same lock. The caller must
    /// re-read under a fresh lease after waking, including on timeout.
    pub fn mobile_task_read(
        self: &Arc<Self>,
        principal: &str,
        read: &AuditRead,
    ) -> Result<(AuditProgress, Option<watch::Receiver<AuditProgress>>), WorkspaceError> {
        let receipts = receipts()?;
        let item = &read.item;
        bindings(self, item, AUDIT_STATUS)?;
        if principal.is_empty() || (read.task_id.is_empty() && read.after != 0) {
            return Err(unavailable());
        }
        let Some(receipt) = receipts.iter().find(|r| r.matches(self, principal, item)) else {
            if !read.task_id.is_empty() {
                return Err(unavailable());
            }
            return Ok((
                AuditProgress {
                    plugin: item.plugin.clone(),
                    generation: item.generation.clone(),
                    task_id: String::new(),
                    state: AuditState::Idle,
                    completed: 0,
                    total: 0,
                },
                None,
            ));
        };
        let mut next = receipt.progress.subscribe();
        let data = next.borrow_and_update().clone();
        if (!read.task_id.is_empty() && read.task_id != data.task_id) || read.after > data.completed
        {
            return Err(unavailable());
        }
        let wait = !read.task_id.is_empty()
            && read.after == data.completed
            && data.state == AuditState::Running;
        Ok((data, wait.then_some(next)))
    }

    /// Cancel exactly one task of this login after independent authorization.
    pub fn mobile_task_cancel(
        self: &Arc<Self>,
        principal: &str,
        cancel: &AuditCancel,
    ) -> Result<AuditProgress, WorkspaceError> {
        let receipts = receipts()?;
        bindings(self, &cancel.item, AUDIT_CANCEL)?;
        let receipt = receipts
            .iter()
            .find(|r| {
                r.matches(self, principal, &cancel.item)
                    && r.progress.borrow().task_id == cancel.task_id
            })
            .ok_or_else(unavailable)?;
        stop(&receipt.progress);
        let data = receipt.progress.borrow().clone();
        Ok(data)
    }
}
