//! Bounded, workspace-owned receipts. No draft storage or prompt execution.
use super::{LocalWorkspace, WorkspaceEventStream};
use futures_util::StreamExt;
use std::collections::HashSet;
use std::{
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};
use work_node_api::api::{
    HANDOFF_CAPACITY, HandoffItem, HandoffReply, HandoffRequest, HandoffState, NodeError,
    NodeErrorKind as Kind, valid_handoff_id,
};

const TTL: Duration = Duration::from_secs(300);
type Result<T> = std::result::Result<T, NodeError>;
fn error(kind: Kind) -> NodeError {
    NodeError::new(kind, "handoff.unavailable")
}
fn missing() -> NodeError {
    error(Kind::NotFound)
}

/// A non-bearer identity and revocation probe supplied only by the App listener.
#[derive(Clone)]
pub struct HandoffPeer {
    principal: String,
    live: Arc<dyn Fn() -> bool + Send + Sync>,
}
impl HandoffPeer {
    /// Bind a transfer to one exact, authenticated login, never a client-supplied ID.
    pub fn new(principal: String, live: impl Fn() -> bool + Send + Sync + 'static) -> Self {
        Self {
            principal,
            live: Arc::new(live),
        }
    }
}
type Owners = Arc<dyn Fn() -> Vec<HandoffPeer> + Send + Sync>;
#[derive(Default)]
pub(super) struct Mailbox {
    owners: Mutex<Option<Owners>>,
    subscriptions: Arc<Mutex<Vec<Arc<Connection>>>>,
    entries: Arc<Mutex<Vec<Entry>>>,
}
// Only the exact subscribed stream owns this guard. No TTL, activity log or device labels.
struct Connection {
    session: String,
    phone: Option<String>,
    live: Box<dyn Fn() -> bool + Send + Sync>,
}
struct Subscription {
    connections: Arc<Mutex<Vec<Arc<Connection>>>>,
    connection: Arc<Connection>,
}
impl Drop for Subscription {
    fn drop(&mut self) {
        if let Ok(mut connections) = self.connections.lock() {
            connections.retain(|other| !Arc::ptr_eq(other, &self.connection));
        }
    }
}

impl Mailbox {
    fn presence(&self, session: &str, caller: Option<&HandoffPeer>) -> Result<HandoffReply> {
        let subscriptions = self
            .subscriptions
            .lock()
            .map_err(|_| error(Kind::Unavailable))?;
        let mut phones = HashSet::new();
        let mut desktop_connected = false;
        for connection in subscriptions
            .iter()
            .filter(|c| c.session == session && (c.live)())
        {
            if let Some(phone) = &connection.phone {
                phones.insert(phone.as_str());
            } else {
                desktop_connected = true;
            }
        }
        // A paired phone cannot probe unrelated sessions by guessing identifiers.
        if let Some(peer) = caller
            && !phones.remove(peer.principal.as_str())
        {
            return Err(missing());
        }
        Ok(HandoffReply::Presence {
            desktop_connected,
            other_phones: phones
                .len()
                .try_into()
                .map_err(|_| error(Kind::LimitExceeded))?,
        })
    }
}

struct Entry {
    id: String,
    mobile_sender: bool,
    peers: Vec<HandoffPeer>,
    deadline: Instant,
    item: Option<HandoffItem>,
}
impl Entry {
    fn visible(&self, peer: Option<&HandoffPeer>, inbound: bool) -> bool {
        self.mobile_sender == (peer.is_some() != inbound)
            && match peer {
                // The transport holds this caller's authorization across the commit.
                Some(peer) => self.peers.iter().any(|p| p.principal == peer.principal),
                None => self.peers.iter().any(|p| (p.live)()),
            }
    }
}
impl Mailbox {
    fn entries(&self) -> Result<MutexGuard<'_, Vec<Entry>>> {
        // A mobile commit holds the authorization read guard. Never wait for a
        // desktop reader that may itself be waiting behind a sharing update.
        let mut entries = self
            .entries
            .try_lock()
            .map_err(|_| error(Kind::Unavailable))?;
        entries.retain(|entry| entry.deadline > Instant::now());
        Ok(entries)
    }
    fn owners(&self) -> Result<Vec<HandoffPeer>> {
        let list = self
            .owners
            .lock()
            .map_err(|_| error(Kind::Unavailable))?
            .clone()
            .ok_or_else(|| error(Kind::Unavailable))?;
        let owners = list();
        if owners.is_empty() {
            return Err(error(Kind::Unavailable));
        }
        Ok(owners)
    }
    fn expire(&self, deadline: Instant) {
        let entries = Arc::downgrade(&self.entries);
        tokio::spawn(async move {
            tokio::time::sleep_until(deadline.into()).await;
            if let Some(entries) = entries.upgrade()
                && let Ok(mut entries) = entries.lock()
            {
                entries.retain(|entry| entry.deadline > Instant::now());
            }
        });
    }
}

/// Result of asynchronous target checks, ready for one guarded synchronous commit.
pub struct PreparedHandoff<'a> {
    mailbox: &'a Mailbox,
    request: HandoffRequest,
    peer: Option<HandoffPeer>,
    checked: Option<Instant>,
}
impl PreparedHandoff<'_> {
    /// Run inside the transport's exact authorization lease. No I/O or awaits.
    pub fn commit(self) -> Result<HandoffReply> {
        let peer = self.peer.as_ref();
        match self.request {
            HandoffRequest::Presence { session_id, .. } => self.mailbox.presence(&session_id, peer),
            HandoffRequest::Send { id, item } => {
                let mobile_sender = self.peer.is_some();
                let peers = match self.peer {
                    Some(peer) => vec![peer],
                    None => self.mailbox.owners()?,
                };
                let mut entries = self.mailbox.entries()?;
                if entries.iter().any(|e| e.id == id) {
                    return Err(error(Kind::Conflict));
                }
                if entries.len() >= HANDOFF_CAPACITY {
                    return Err(error(Kind::LimitExceeded));
                }
                let deadline = Instant::now() + TTL;
                self.mailbox.expire(deadline);
                entries.push(Entry {
                    id: id.clone(),
                    mobile_sender,
                    peers,
                    deadline,
                    item: Some(item),
                });
                Ok(HandoffReply::Status {
                    id,
                    state: HandoffState::Pending,
                })
            }
            HandoffRequest::Status { id } => {
                let entries = self.mailbox.entries()?;
                let entry = entries
                    .iter()
                    .find(|e| e.id == id && e.visible(peer, false))
                    .ok_or_else(missing)?;
                Ok(HandoffReply::Status {
                    id,
                    state: if entry.item.is_some() {
                        HandoffState::Pending
                    } else {
                        HandoffState::Accepted
                    },
                })
            }
            HandoffRequest::Inbox {} => {
                let items = self
                    .mailbox
                    .entries()?
                    .iter()
                    .rev()
                    .filter(|e| e.visible(peer, true))
                    .filter_map(|e| Some(e.item.as_ref()?.summary(&e.id)))
                    .collect();
                Ok(HandoffReply::Inbox { items })
            }
            HandoffRequest::Accept { id } => {
                let mut entries = self.mailbox.entries()?;
                let entry = entries
                    .iter_mut()
                    .find(|e| {
                        e.id == id && Some(e.deadline) == self.checked && e.visible(peer, true)
                    })
                    .ok_or_else(missing)?;
                let item = entry.item.take().ok_or_else(|| error(Kind::Conflict))?;
                Ok(HandoffReply::Accept { id, item })
            }
        }
    }
}

impl LocalWorkspace {
    /// Attach a verified owner lease to a successful conversation subscription.
    /// The caller supplies a server-side login principal for App TLS, or None for
    /// private desktop control. Observer streams must never use this adapter.
    pub fn handoff_stream(
        &self,
        session: String,
        phone: Option<String>,
        live: impl Fn() -> bool + Send + Sync + 'static,
        mut source: WorkspaceEventStream,
    ) -> WorkspaceEventStream {
        let connections = self.inner.handoffs.subscriptions.clone();
        // Lazy registration excludes cancelled requests, failed snapshots and
        // unacknowledged streams. ACP subscriptions can start with no ready event.
        Box::pin(async_stream::stream! {
            let connection = Arc::new(Connection { session, phone, live: Box::new(live) });
            let mut guard = if (connection.live)() && connections.lock().map(|mut list| list.push(connection.clone())).is_ok() {
                Some(Subscription { connections, connection })
            } else { None };
            while let Some(item) = source.next().await {
                if !matches!(&item, Ok(event) if !matches!(event.event_type.as_str(), "host_closed" | "connection_offline" | "resync_required")) {
                    guard.take();
                }
                yield item;
            }
        })
    }
    /// Install the active TLS listener's owner snapshot. The listener is held weakly.
    pub fn set_handoff_owners(&self, list: impl Fn() -> Vec<HandoffPeer> + Send + Sync + 'static) {
        if let Ok(mut owners) = self.inner.handoffs.owners.lock() {
            *owners = Some(Arc::new(list));
        }
    }
    /// In-process desktop adapter. Network callers must use the guarded commit.
    pub async fn handoff(&self, request: HandoffRequest) -> Result<HandoffReply> {
        self.prepare_handoff(request, None).await?.commit()
    }
    /// Check both ends against the current workspace without ever opening a client path.
    pub async fn prepare_handoff(
        &self,
        request: HandoffRequest,
        peer: Option<HandoffPeer>,
    ) -> Result<PreparedHandoff<'_>> {
        self.lock()
            .map(|_| ())
            .map_err(|_| error(Kind::Unavailable))?;
        let mailbox = &self.inner.handoffs;
        let checked = match &request {
            HandoffRequest::Presence {
                project_id,
                session_id,
            } => {
                // Metadata lookup only. Never call open, subscribe or session_access here.
                self.check_handoff(&HandoffItem::Session {
                    project_id: project_id.clone(),
                    session_id: session_id.clone(),
                    message_id: None,
                })
                .await?;
                None
            }
            HandoffRequest::Send { id, .. }
            | HandoffRequest::Accept { id }
            | HandoffRequest::Status { id }
                if !valid_handoff_id(id) =>
            {
                return Err(error(Kind::InvalidInput));
            }
            HandoffRequest::Send { item, .. } => {
                self.check_handoff(item).await?;
                None
            }
            HandoffRequest::Accept { id } => {
                let (item, deadline) = {
                    let entries = mailbox.entries()?;
                    let entry = entries
                        .iter()
                        .find(|e| e.id == *id && e.visible(peer.as_ref(), true))
                        .ok_or_else(missing)?;
                    (
                        entry.item.clone().ok_or_else(|| error(Kind::Conflict))?,
                        entry.deadline,
                    )
                };
                self.check_handoff(&item).await?;
                Some(deadline)
            }
            HandoffRequest::Inbox {} | HandoffRequest::Status { .. } => None,
        };
        Ok(PreparedHandoff {
            mailbox,
            request,
            peer,
            checked,
        })
    }
    async fn check_handoff(&self, item: &HandoffItem) -> Result<()> {
        if !item.valid() {
            return Err(error(Kind::InvalidInput));
        }
        match item {
            HandoffItem::File {
                project_id, path, ..
            } => {
                let file = self
                    .file_location(project_id, path)
                    .await
                    .map_err(|_| missing())?;
                if file.worktree || file.path != *path {
                    return Err(missing());
                }
            }
            HandoffItem::Session {
                project_id,
                session_id,
                ..
            }
            | HandoffItem::Draft {
                project_id,
                session_id,
                ..
            } => {
                let session = self.get_session(session_id).await.map_err(|_| missing())?;
                if session.archived
                    || session.session_id != *session_id
                    || session.project_id.as_ref() != Some(project_id)
                {
                    return Err(missing());
                }
                if let HandoffItem::Draft { image, .. } = item {
                    let access = self
                        .session_access(session_id)
                        .await
                        .map_err(|_| error(Kind::Unavailable))?;
                    if !access.descriptor.supports("prompt")
                        || !access.supports_command("prompt")
                        || (image.is_some() && !access.supports_prompt_content())
                    {
                        return Err(error(Kind::AccessDenied));
                    }
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use work_node_api::api::HANDOFF_TEXT_BYTES;

    #[tokio::test]
    async fn handoff_bounds_receipts_and_expires_private_payloads() {
        let mailbox = Mailbox::default();
        let peer = HandoffPeer::new("phone".into(), || true);
        let send = |n| {
            PreparedHandoff {
                mailbox: &mailbox,
                request: HandoffRequest::Send {
                    id: format!("{n:032x}"),
                    item: HandoffItem::Session {
                        project_id: "project".into(),
                        session_id: "session".into(),
                        message_id: None,
                    },
                },
                peer: Some(peer.clone()),
                checked: None,
            }
            .commit()
        };
        for i in 0..HANDOFF_CAPACITY {
            assert!(send(i).is_ok());
        }
        assert!(matches!(send(HANDOFF_CAPACITY), Err(e) if e.kind==Kind::LimitExceeded));
        mailbox.entries().unwrap()[0].deadline = Instant::now();
        assert!(send(HANDOFF_CAPACITY).is_ok());
        assert_eq!(mailbox.entries().unwrap().len(), HANDOFF_CAPACITY);
    }

    #[tokio::test]
    async fn handoff_presence_releases_failed_and_unpolled_streams() {
        use super::super::{LocalError, WorkspaceError};
        use futures_util::stream;
        let root = tempfile::tempdir().unwrap();
        let owner = LocalWorkspace::new("unused".into(), root.path().join("data")).unwrap();
        let mailbox = &owner.inner.handoffs;
        let connected = || {
            matches!(
                mailbox.presence("s", None).unwrap(),
                HandoffReply::Presence {
                    desktop_connected: true,
                    ..
                }
            )
        };
        let error = WorkspaceError::Local(LocalError::NotFound("test".into()));
        let source = stream::iter([
            Ok(super::super::WireEvent {
                id: None,
                seq: None,
                event_type: "ready".into(),
                data: serde_json::json!({}),
            }),
            Err(error),
        ])
        .chain(stream::pending());
        let mut stream = owner.handoff_stream("s".into(), None, || true, Box::pin(source));
        assert!(!connected());
        assert!(stream.next().await.unwrap().is_ok());
        assert!(connected());
        assert!(stream.next().await.unwrap().is_err());
        assert!(!connected());
        assert!(mailbox.subscriptions.lock().unwrap().is_empty());
    }

    #[test]
    fn handoff_rejects_identity_spoofing_and_oversized_utf8() {
        assert!(
            serde_json::from_str::<HandoffRequest>(r#"{"op":"inbox","principal":"desktop"}"#)
                .is_err()
        );
        assert!(!valid_handoff_id("ABC"));
        let draft = |text: String| HandoffItem::Draft {
            project_id: "p".into(),
            session_id: "s".into(),
            text,
            image: None,
        };
        assert!(draft("x".repeat(HANDOFF_TEXT_BYTES)).valid());
        assert!(!draft("🐟".repeat(HANDOFF_TEXT_BYTES / 4 + 1)).valid());
        assert!(!draft(" \t\n".into()).valid());
    }
}
