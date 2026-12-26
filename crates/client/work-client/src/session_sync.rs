//! Incremental recovery for remote desktop sessions. Persisted entry IDs and
//! live event sequences are independent cursors and must never advance each other.
use super::{
    ClientError, MESSAGE_PAGE_SIZE, MessagePageInfo, MessageWindowQuery, SessionAccess,
    SessionConnection, canonical_entry_id, merge_live_message, message_role, realtime_subscribe,
    reconcile_messages, reconnect_sleep,
};
use futures_util::{
    StreamExt,
    future::{Either, select},
};
use serde_json::{Value, json};
use std::{sync::Arc, time::Duration};
use work_core::{ApplyResult, ConnectionState, RunPhase};

const MESSAGE_REFRESH_TIMEOUT: Duration = Duration::from_secs(5);
const RECONNECT_TIMEOUT: Duration = Duration::from_secs(30);

fn bounded<T>(
    duration: Duration,
    read: impl Future<Output = T>,
) -> impl Future<Output = Option<T>> {
    // Keep the nested HTTP/replay futures out of every streaming next() call.
    let read = Box::pin(read);
    async move {
        let timeout = reconnect_sleep(duration);
        futures_util::pin_mut!(timeout);
        match select(read, timeout).await {
            Either::Left((result, _)) => Some(result),
            Either::Right(_) => None,
        }
    }
}

impl SessionConnection {
    // Native RPC can omit the persisted user message at start. At settlement,
    // canonical IDs replace any temporary identities used while streaming.
    pub(super) async fn refresh_messages(&mut self, starting: bool) -> Option<()> {
        bounded(MESSAGE_REFRESH_TIMEOUT, async {
            if self.origin.is_some()
                && !self.client.is_local()
                && self.access.supports_command("get_message_window")
                && self.refresh_tail(starting).await.is_some()
            {
                return Some(());
            }
            let snapshot = self
                .client
                .snapshot_with_limit(&self.session_id, MESSAGE_PAGE_SIZE)
                .await
                .ok()?;
            if snapshot.session_id != self.session_id {
                return None;
            }
            self.message_page_info = MessagePageInfo::from_snapshot(&snapshot);
            self.persisted_tail = self
                .message_page_info
                .first_id
                .as_ref()
                .and(snapshot.last_id);
            if starting {
                // A fast run may already have persisted its answer. Do not skip
                // over it in the next read when only users were merged here.
                if snapshot
                    .messages
                    .last()
                    .is_some_and(|m| message_role(m) != Some("user"))
                {
                    self.persisted_tail = None;
                }
                self.merge_users(snapshot.messages);
            } else {
                reconcile_messages(
                    Arc::make_mut(&mut self.messages),
                    &mut self.projection,
                    snapshot.messages,
                    self.message_page_info.has_more,
                );
            }
            Some(())
        })
        .await?
    }

    fn merge_users(&mut self, messages: Vec<Value>) {
        for message in messages
            .into_iter()
            .filter(|m| message_role(m) == Some("user"))
        {
            merge_live_message(&mut self.messages, &json!({"message":message}), None);
        }
    }

    async fn refresh_tail(&mut self, starting: bool) -> Option<()> {
        let after = self.persisted_tail.as_deref()?;
        let boundary = self
            .messages
            .iter()
            .rposition(|m| canonical_entry_id(m) == Some(after))?
            + 1;
        let query = MessageWindowQuery {
            after_id: Some(after.to_owned()),
            // Only the incoming user entry is needed before the live reply.
            limit: if starting { 1 } else { MESSAGE_PAGE_SIZE },
            ..Default::default()
        };
        let page = self
            .client
            .message_window(&self.session_id, &query)
            .await
            .ok()?;
        if page.messages.is_empty() {
            return Some(());
        }
        // Never splice a partial long turn or a page overlapping the old prefix.
        // The bounded snapshot fallback also handles hosts ignoring afterId.
        if !page.has_more_before
            || (!starting && page.has_more_after)
            || page.messages.iter().any(|m| {
                self.messages[..boundary]
                    .iter()
                    .any(|old| canonical_entry_id(old) == canonical_entry_id(m))
            })
        {
            return None;
        }
        if starting && message_role(&page.messages[0]) != Some("user") {
            // Custom entries and tool results must be reconciled at settlement.
            return None;
        }
        let added = page.messages.len() as u64;
        if starting {
            self.merge_users(page.messages);
        } else {
            let messages = Arc::make_mut(&mut self.messages);
            let mut live = messages.split_off(boundary);
            reconcile_messages(&mut live, &mut self.projection, page.messages, false);
            messages.extend(live);
        }
        self.message_page_info.total = self.message_page_info.total.saturating_add(added);
        self.message_page_info.leaf_id = page.leaf_id;
        self.persisted_tail = page.last_id;
        Some(())
    }

    pub(super) async fn restore_subscription(&mut self) -> Result<(), ClientError> {
        let restore = async {
            let access = self.client.session_access(&self.session_id).await?;
            if let Some(resumed) = bounded(MESSAGE_REFRESH_TIMEOUT, self.resume(&access))
                .await
                .flatten()
            {
                return Ok(resumed);
            }
            self.client
                .subscribe_open_session(self.session_id.clone(), &access)
                .await
        };
        let mut restored = bounded(RECONNECT_TIMEOUT, restore)
            .await
            .ok_or_else(|| ClientError::RequestTimeout("Session reconnection".into()))??;
        if restored.projection.connection != ConnectionState::Online {
            return Err(ClientError::Protocol(
                "Session went offline while restoring its subscription".into(),
            ));
        }
        restored.reconnect_attempt = self.reconnect_attempt;
        restored.connection_epoch = self.connection_epoch;
        *self = restored;
        Ok(())
    }

    async fn resume(&mut self, access: &SessionAccess) -> Option<Self> {
        let origin = self.origin.as_ref()?;
        let cursor = self.projection.cursor?;
        if self.client.is_local()
            || self.projection.connection != ConnectionState::Reconnecting
            || !access.snapshot_limit
            || !self.access.snapshot_limit
        {
            return None;
        }
        let client = self.client.remote_client()?;
        let stream = realtime_subscribe(client, &self.session_id, cursor)
            .await
            .ok()?;
        if stream.origin.as_ref() != Some(origin) {
            return None;
        }
        // Subscribe first so events arriving during the summary read are queued.
        let summary = client.get_session(&self.session_id).await.ok()?;
        if summary.session_id != self.session_id || summary.last_seq < cursor {
            return None;
        }
        let mut candidate = Self {
            client: self.client.clone(),
            session_id: self.session_id.clone(),
            projection: self.projection.clone(),
            settlement: self.settlement.clone(),
            stream: stream.events.peekable(),
            origin: stream.origin,
            persisted_tail: self.persisted_tail.clone(),
            access: access.clone(),
            message_page_info: self.message_page_info.clone(),
            history_len: self.history_len,
            messages: self.messages.clone(),
            pending_dialogs: self.pending_dialogs.clone(),
            pending_resume: self.pending_resume,
            reconnect_attempt: self.reconnect_attempt,
            reconnecting: false,
            connection_epoch: self.connection_epoch,
            identity: self.identity.clone(),
        };
        candidate
            .catch_up(summary.last_seq, &summary.status)
            .await?;
        (client.realtime_epoch() == origin.0).then_some(candidate)
    }

    // Replay privately. No partially recovered projection can enable controls,
    // consume a draft, or leak into the next snapshot on failure.
    async fn catch_up(&mut self, target: u64, status: &str) -> Option<()> {
        let ready = self.stream.next().await?.ok()?;
        if ready.event_type != "ready" || ready.seq.is_some() {
            return None;
        }
        self.projection.connection = ConnectionState::Online;
        let mut cursor = self.projection.cursor?;
        let mut boundary = false;
        while cursor < target {
            let wire = self.stream.next().await?.ok()?;
            if matches!(
                wire.event_type.as_str(),
                "resync_required"
                    | "host_closed"
                    | "connection_offline"
                    | "connection_reconnecting"
            ) {
                return None;
            }
            let seq = wire.seq?;
            if seq <= cursor {
                continue;
            }
            if seq != cursor.checked_add(1)? || self.apply_wire(&wire).ok()? != ApplyResult::Applied
            {
                return None;
            }
            boundary |= matches!(wire.event_type.as_str(), "agent_start" | "agent_settled");
            cursor = seq;
        }
        let active = !matches!(
            self.projection.phase,
            RunPhase::Ready | RunPhase::Settled(_)
        );
        let expected = match status {
            "ready" | "idle" => false,
            "running" | "awaiting_input" | "waiting_for_input" | "cancelling" => true,
            _ => return None,
        };
        if active != expected {
            return None;
        }
        if boundary && self.access.snapshot_limit {
            // Reconcile the entire replay once, including any persisted user
            // messages missing from the event log, in their original order.
            self.refresh_messages(false).await?;
        }
        Some(())
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::{WireEvent, tests::fixture_connection};

    fn event(seq: Option<u64>, kind: &str) -> WireEvent {
        WireEvent {
            id: None,
            seq,
            event_type: kind.into(),
            data: json!({"type":kind, "eventType":"text_delta", "delta":"b", "messageId":"reply", "contentIndex":0}),
        }
    }

    fn disconnected(events: Vec<WireEvent>) -> SessionConnection {
        let stream = futures_util::stream::iter(events.into_iter().map(Ok));
        let mut session = fixture_connection(Box::pin(stream));
        session.origin = Some((1, "owner".into()));
        session.projection.cursor = Some(4);
        session.projection.connection = ConnectionState::Reconnecting;
        session
    }

    #[tokio::test]
    async fn replay_skips_duplicates_and_leaves_live_events_queued() {
        let mut session = disconnected(vec![
            event(None, "ready"),
            event(Some(4), "message_update"),
            event(Some(5), "message_update"),
            event(Some(6), "agent_settled"),
        ]);
        session.catch_up(5, "running").await.unwrap();
        assert_eq!(session.projection.cursor, Some(5));
        assert!(
            matches!(session.projection.blocks.as_slice(), [work_core::MessageBlock::Text {text, ..}] if text == "b")
        );
        assert_eq!(session.next().await.unwrap().unwrap().wire.seq, Some(6));
        assert_eq!(session.latest_settlement().unwrap().seq, Some(6));
    }

    #[tokio::test]
    async fn invalid_replay_or_divergent_status_requires_snapshot() {
        for failed in [
            event(Some(6), "message_update"),
            event(None, "resync_required"),
            event(Some(5), "host_closed"),
        ] {
            let mut session = disconnected(vec![event(None, "ready"), failed]);
            assert!(session.catch_up(5, "running").await.is_none());
            assert_eq!(session.projection.cursor, Some(4));
        }
        for status in ["running", "closed", "offline"] {
            let mut session = disconnected(vec![event(None, "ready")]);
            assert!(session.catch_up(4, status).await.is_none());
        }
    }

    #[tokio::test]
    async fn live_sequence_gap_does_not_apply_partial_text() {
        let mut session = disconnected(vec![event(Some(6), "message_update")]);
        session.projection.connection = ConnectionState::Online;
        assert_eq!(
            session.next().await.unwrap().unwrap().applied,
            ApplyResult::RebuiltForResync
        );
        assert!(session.reconnecting);
        assert_eq!(
            session.projection.blocks,
            [] as [work_core::MessageBlock; 0]
        );
    }
}
