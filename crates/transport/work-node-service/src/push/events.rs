//! Compare only authoritative inventory snapshots. Never retain messages or errors.
use super::{AuthLease, Kind, Registration, ServerState, owner};
use std::{
    collections::{HashMap, VecDeque},
    sync::Arc,
    time::{Duration, Instant},
};
use work_node_api::api::{SessionActivity, SessionSummary};

const MAX_TARGETS: usize = 128;

pub(super) struct Target {
    pub project_id: String,
    pub session_id: String,
}

struct Delivery {
    event_id: String,
    target: Arc<Target>,
    expires: Instant,
}

#[derive(Default)]
pub(super) struct Targets(VecDeque<Delivery>);

impl Targets {
    pub fn record(&mut self, event_id: String, target: Target, ttl: Duration) {
        if self.0.len() == MAX_TARGETS {
            self.0.pop_front();
        }
        self.0.push_back(Delivery {
            event_id,
            target: Arc::new(target),
            expires: Instant::now() + ttl,
        });
    }

    pub fn lookup(&self, event_id: &str) -> Option<Arc<Target>> {
        self.0
            .iter()
            .find(|d| d.event_id == event_id && d.expires > Instant::now())
            .map(|d| d.target.clone())
    }

    pub fn retain_current(&mut self, tracker: &Tracker) {
        let now = Instant::now();
        self.0.retain(|d| {
            d.expires > now
                && tracker
                    .0
                    .get(&d.target.session_id)
                    .is_some_and(|cursor| !cursor.archived && cursor.project == d.target.project_id)
        });
    }
}

#[derive(Default)]
pub(super) struct Tracker(HashMap<String, Cursor>);

#[derive(Clone)]
struct Cursor {
    seq: u64,
    active: bool,
    waiting: bool,
    archived: bool,
    settlement: Option<String>,
    project: String,
}

impl Cursor {
    fn from(row: &SessionSummary, project: &str) -> Self {
        let waiting = matches!(row.status.as_str(), "awaiting_input" | "waiting_for_input")
            || row.activity == Some(SessionActivity::AwaitingApproval);
        let active = waiting
            || row.activity == Some(SessionActivity::Running)
            || matches!(
                row.status.as_str(),
                "running" | "starting" | "cancelling" | "stopping"
            );
        let settlement = row.latest_settlement.as_ref().and_then(|s| {
            ["runId", "requestId", "seq", "eventId"]
                .iter()
                .find_map(|key| {
                    let value = s.get(key)?;
                    (value.is_string() || value.is_u64()).then(|| format!("{key}:{value}"))
                })
        });
        Self {
            seq: row.last_seq,
            active,
            waiting,
            archived: row.archived,
            settlement,
            project: project.to_owned(),
        }
    }

    fn change(&self, old: &Self, row: &SessionSummary) -> Option<Kind> {
        if self.archived || old.archived || self.project != old.project {
            return None;
        }
        if self.waiting && !old.waiting {
            return Some(Kind::Approval);
        }
        if self.active || self.seq <= old.seq {
            return None;
        }
        let settlement = row.latest_settlement.as_ref()?;
        if settlement
            .get("lane")
            .and_then(|lane| lane.as_str())
            .is_some_and(|lane| lane != "main")
        {
            return None;
        }
        if let Some(seq) = settlement.get("seq") {
            let seq = seq.as_u64()?;
            if seq <= old.seq || seq > self.seq {
                return None;
            }
        }
        if self.settlement == old.settlement && (self.settlement.is_some() || !old.active) {
            return None;
        }
        match settlement["outcome"].as_str()? {
            "completed" => Some(Kind::Completed),
            "failed" | "error" | "interrupted" => Some(Kind::Failed),
            _ => None,
        }
    }
}

impl Tracker {
    pub(super) async fn refresh(
        &mut self,
        state: &ServerState,
        auth: &AuthLease,
        device: &Registration,
        initial: bool,
    ) -> Option<Vec<(Kind, Target)>> {
        let rows = state.workspace.sessions().await.ok()?;
        if !owner(state, auth) {
            return None;
        }
        let policy = crate::scope::Policy::new(state, Some(auth));
        let mut next = HashMap::new();
        let mut changes = Vec::new();
        for row in rows {
            let Some(project) = row.project_id.as_deref() else {
                continue;
            };
            if !policy.session(&row) || device.muted_project_ids.iter().any(|id| id == project) {
                continue;
            }
            let cursor = Cursor::from(&row, project);
            let old = self.0.remove(&row.session_id);
            if let Some(old) = old.as_ref().filter(|old| {
                old.seq > row.last_seq && old.project == project && old.archived == row.archived
            }) {
                next.insert(row.session_id, old.clone());
                continue;
            }
            let change = old
                .as_ref()
                .and_then(|old| cursor.change(old, &row))
                .or_else(|| {
                    (!initial && old.is_none() && cursor.waiting && !row.archived)
                        .then_some(Kind::Approval)
                });
            let change = match change {
                // Native session summaries use the same waiting status for both purposes.
                Some(Kind::Approval)
                    if matches!(row.status.as_str(), "awaiting_input" | "waiting_for_input") =>
                {
                    let snapshot = state
                        .workspace
                        .observer_snapshot(&row.session_id, Some(1))
                        .await
                        .ok();
                    snapshot
                        .as_ref()
                        .and_then(|s| s.pending_dialogs.first().or(s.pending_dialog.as_ref()))
                        .map(dialog_kind)
                }
                other => other,
            };
            if let Some(kind) = change.filter(|k| device.kinds.contains(k)) {
                changes.push((
                    kind,
                    Target {
                        project_id: project.to_owned(),
                        session_id: row.session_id.clone(),
                    },
                ));
            }
            next.insert(row.session_id, cursor);
        }
        self.0 = next;
        Some(changes)
    }
}

fn dialog_kind(dialog: &work_node_api::api::PendingDialog) -> Kind {
    if dialog.ui.purpose.as_deref() == Some("permission")
        || dialog.ui.raw.get("acpPermission").is_some()
    {
        Kind::Approval
    } else {
        Kind::Question
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
