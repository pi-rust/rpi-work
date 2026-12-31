//! Per-mount and per-worker, local activity notifications. No persisted history, arguments or user text.
use super::{InspectorDocument, Shell, UiSlot};
use crate::data::{Node, SessionFrame};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, VecDeque},
    sync::Arc,
    time::{Duration, Instant},
};
use uuid::Uuid;
use work_core::{ConnectionState, MessageBlock, RunPhase, SettlementOutcome, ToolStatus};
use work_plugin_api::{OBSERVE_CORRELATED, OBSERVE_LIFECYCLE};

const MAX_EVENTS: usize = 64;
const LINK_TTL: Duration = Duration::from_secs(300);
const MAX_LINKS: usize = 128;
const MAX_SOURCE_BYTES: usize = 256;
#[derive(Clone, Copy, Serialize, Debug, PartialEq, Eq)]
pub(in crate::shell) enum Lifecycle {
    #[serde(rename = "session.opened")]
    SessionOpened,
    #[serde(rename = "session.closed")]
    SessionClosed,
    #[serde(rename = "session.archived")]
    SessionArchived,
    #[serde(rename = "session.modelChanged")]
    ModelChanged,
    #[serde(rename = "project.opened")]
    ProjectOpened,
    #[serde(rename = "turn.started")]
    TurnStarted,
    #[serde(rename = "turn.completed")]
    TurnCompleted,
    #[serde(rename = "turn.failed")]
    TurnFailed,
    #[serde(rename = "turn.stopped")]
    TurnStopped,
    #[serde(rename = "tool.started")]
    ToolStarted,
    #[serde(rename = "tool.completed")]
    ToolCompleted,
    #[serde(rename = "context.compacted")]
    Compacted,
    #[serde(rename = "file.saved")]
    FileSaved,
    #[serde(rename = "git.changed")]
    GitChanged,
    #[serde(rename = "workspace.idle")]
    Idle,
}
impl Lifecycle {
    fn frame(event: &str, phase: &RunPhase) -> Option<Self> {
        Some(match (event, phase) {
            ("agent_start", _) => Self::TurnStarted,
            ("tool_execution_start", _) => Self::ToolStarted,
            ("tool_execution_end", _) => Self::ToolCompleted,
            ("agent_settled", RunPhase::Settled(outcome)) => match outcome {
                SettlementOutcome::Completed => Self::TurnCompleted,
                SettlementOutcome::Failed => Self::TurnFailed,
                SettlementOutcome::Compacted => Self::Compacted,
                _ => Self::TurnStopped,
            },
            _ => return None,
        })
    }
}
// Only values produced here are added to the legacy envelope. Never serialize a source key.
#[derive(Default)]
struct Correlations {
    session: Option<(String, u64)>,
    turn: Option<(Instant, Uuid)>,
    calls: HashMap<String, Call>,
    jobs: HashMap<Uuid, Job>,
}
struct Call {
    started: Instant,
    tool: Uuid,
    subagent: Option<Uuid>,
}
struct Job {
    observed: Instant,
    token: Uuid,
    attempt: u32,
    status: JobStatus,
}
#[derive(Deserialize, Serialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
enum JobStatus {
    Running,
    Interrupted,
    Cancelled,
    Completed,
    Failed,
    Timeout,
    Paused,
}
#[derive(Deserialize)]
struct Receipt<'a> {
    id: &'a str,
    attempt: u32,
    status: JobStatus,
}

fn valid_source(id: &str) -> bool {
    id.len() <= MAX_SOURCE_BYTES && !id.trim().is_empty() && !id.contains(char::is_control)
}

fn delegated(name: &str, arguments: &str) -> bool {
    match name.strip_prefix("functions.").unwrap_or(name) {
        "delegate_task" | "subagent" | "spawn_agent" => true,
        // Planning a flow does not execute any children.
        "agent_flow" => {
            #[derive(Deserialize)]
            struct Flow<'a> {
                action: &'a str,
            }
            serde_json::from_str::<Flow<'_>>(arguments).is_ok_and(|args| args.action == "run")
        }
        _ => false,
    }
}
impl Correlations {
    fn reset_turn(&mut self) {
        self.turn = None;
        self.calls.clear();
        self.session = None;
    }
    fn expire(&mut self, now: Instant) {
        if self
            .turn
            .is_some_and(|(at, _)| now.duration_since(at) >= LINK_TTL)
        {
            self.turn = None;
        }
        self.calls
            .retain(|_, call| now.duration_since(call.started) < LINK_TTL);
        self.jobs
            .retain(|_, job| now.duration_since(job.observed) < LINK_TTL);
        if self.turn.is_none() && self.calls.is_empty() {
            self.session = None;
        }
    }
    fn frame(&mut self, event: &mut Value, frame: &SessionFrame, now: Instant) {
        self.expire(now);
        let run = &frame.projection;
        if run.connection != ConnectionState::Online || !valid_source(&frame.session_id) {
            self.reset_turn();
            return;
        }
        if self
            .session
            .as_ref()
            .is_none_or(|(id, generation)| *id != frame.session_id || *generation != run.generation)
            || frame.event == "agent_start"
        {
            self.reset_turn();
            self.session = Some((frame.session_id.clone(), run.generation));
        }
        // The projection's run_id may be the session ID. Only a witnessed start opens a turn.
        if frame.event == "agent_start" {
            self.turn = Some((now, Uuid::new_v4()));
        }
        if let Some((_, turn)) = self.turn {
            event["turnId"] = json!(turn.to_string());
        }
        if frame.event == "agent_settled" {
            self.reset_turn();
            return;
        }
        let Some(id) = frame.tool_call_id.as_deref().filter(|id| valid_source(id)) else {
            return;
        };
        let mut matches = run.blocks.iter().filter(|block| block.id() == id);
        let Some(MessageBlock::ToolCall {
            name,
            status,
            arguments,
            ..
        }) = matches.next()
        else {
            return;
        };
        if matches.next().is_some() {
            return;
        }
        match (frame.event.as_str(), status) {
            ("tool_execution_start", ToolStatus::Running) => {
                // Overlapping starts with the same key make a later completion ambiguous.
                if self.calls.remove(id).is_some() || self.calls.len() >= MAX_LINKS {
                    return;
                }
                let call = Call {
                    started: now,
                    tool: Uuid::new_v4(),
                    subagent: delegated(name, arguments).then(Uuid::new_v4),
                };
                call.attach(event);
                self.calls.insert(id.to_owned(), call);
            }
            (
                "tool_execution_end",
                ToolStatus::Completed | ToolStatus::Failed | ToolStatus::Cancelled,
            ) => {
                let Some(call) = self.calls.remove(id) else {
                    return;
                };
                if call.subagent.is_some() == delegated(name, arguments) {
                    call.attach(event);
                }
            }
            _ => (),
        }
    }
    fn job(&mut self, value: &Value, now: Instant) -> Option<Value> {
        let Receipt {
            id,
            attempt,
            status,
        } = Receipt::deserialize(value).ok()?;
        let id = Uuid::parse_str(id).ok()?;
        if id.is_nil() || attempt == 0 {
            return None;
        }
        self.expire(now);
        let (token, observed) = if let Some(old) = self.jobs.get(&id) {
            // An older snapshot must not roll a finished attempt back to running.
            if attempt < old.attempt
                || (attempt == old.attempt
                    && (old.status == status || old.status != JobStatus::Running))
            {
                return None;
            }
            (old.token, old.observed)
        } else {
            if self.jobs.len() >= MAX_LINKS {
                return None;
            }
            (Uuid::new_v4(), now)
        };
        self.jobs.insert(
            id,
            Job {
                observed,
                token,
                attempt,
                status,
            },
        );
        Some(json!({"kind":"job.status","jobId":token.to_string(),"status":status}))
    }
}
impl Call {
    fn attach(&self, event: &mut Value) {
        event["toolId"] = json!(self.tool.to_string());
        if let Some(id) = self.subagent {
            event["subagentId"] = json!(id.to_string());
        }
    }
}

#[derive(Default)]
struct Pending {
    seq: u64,
    events: VecDeque<(Instant, Value)>,
    dropped: usize,
}
impl Pending {
    fn push(&mut self, mut event: Value, now: Instant) {
        if self.events.len() == MAX_EVENTS {
            self.events.pop_front();
            self.dropped = self.dropped.saturating_add(1);
        }
        self.seq = self.seq.wrapping_add(1);
        event["seq"] = json!(self.seq);
        self.events.push_back((now, event));
    }
    fn expire(&mut self, now: Instant) {
        while self
            .events
            .front()
            .is_some_and(|(at, _)| now.duration_since(*at) >= LINK_TTL)
        {
            self.events.pop_front();
            self.dropped = self.dropped.saturating_add(1);
        }
    }
    fn drain(&mut self) -> Value {
        let events = self
            .events
            .drain(..)
            .map(|(_, event)| event)
            .collect::<Vec<_>>();
        json!({"events":events,"dropped":std::mem::take(&mut self.dropped)})
    }
}
pub(super) struct Stream {
    node: Node,
    generation: Arc<()>,
    pending: Pending,
    links: Option<Correlations>,
    navigation: u64,
    model: Option<String>,
}
impl Stream {
    pub(super) fn new(shell: &Shell) -> Result<Self, String> {
        let node = shell
            .node
            .as_ref()
            .filter(|n| n.is_local())
            .ok_or("Local workspace required")?
            .clone();
        Ok(Self {
            node,
            generation: Arc::new(()),
            pending: Pending::default(),
            links: None,
            navigation: shell.navigation_revision,
            model: shell
                .latest_runtime_state()
                .and_then(|s| s.model_id.clone()),
        })
    }
    pub(super) fn new_correlated(shell: &Shell) -> Result<Self, String> {
        Ok(Self {
            links: Some(Correlations::default()),
            ..Self::new(shell)?
        })
    }
    pub(super) fn capability(&self) -> &'static str {
        if self.links.is_some() {
            OBSERVE_CORRELATED
        } else {
            OBSERVE_LIFECYCLE
        }
    }
    pub(super) fn generation(&self) -> Arc<()> {
        self.generation.clone()
    }
    pub(super) fn push(&mut self, kind: Option<Lifecycle>, frame: Option<&SessionFrame>) {
        let Some(kind) = kind else {
            if let Some(links) = &mut self.links {
                links.reset_turn();
            }
            return;
        };
        let mut event = json!({"kind":kind});
        let now = Instant::now();
        if let Some(links) = &mut self.links {
            if let Some(frame) = frame {
                links.frame(&mut event, frame, now);
            } else if matches!(
                kind,
                Lifecycle::SessionOpened
                    | Lifecycle::SessionClosed
                    | Lifecycle::SessionArchived
                    | Lifecycle::ProjectOpened
            ) {
                links.reset_turn();
            }
        }
        self.pending.push(event, now);
    }
    // Only pass successful, scope-checked host responses for this exact mount or worker.
    pub(super) fn observe_jobs(&mut self, capability: &str, value: &Value) {
        let Some(links) = &mut self.links else {
            return;
        };
        let now = Instant::now();
        let mut observe = |job: &Value| {
            if let Some(event) = links.job(job, now) {
                self.pending.push(event, now);
            }
        };
        match capability {
            "desktop.jobs.create"
            | "desktop.jobs.get"
            | "desktop.jobs.progress"
            | "desktop.jobs.resume"
            | "desktop.jobs.retry"
            | "desktop.jobs.archive" => observe(value),
            "desktop.jobs.list" => {
                if let Some(jobs) = value["jobs"].as_array() {
                    for job in jobs.iter().take(MAX_LINKS) {
                        observe(job);
                    }
                }
            }
            "desktop.jobs.subscribe" if value["kind"] == "job" => observe(&value["job"]),
            _ => (),
        }
    }
    fn expire(&mut self) {
        if let Some(links) = &mut self.links {
            let now = Instant::now();
            links.expire(now);
            self.pending.expire(now);
        }
    }
    pub(super) fn has_pending(&mut self, model: Option<String>) -> bool {
        self.expire();
        if let Some(model) = model {
            if self.model.as_ref().is_some_and(|old| old != &model) {
                self.push(Some(Lifecycle::ModelChanged), None);
            }
            self.model = Some(model);
        }
        !self.pending.events.is_empty()
    }
    pub(super) fn take_batch(&mut self, generation: &Arc<()>) -> Option<Value> {
        self.expire();
        (Arc::ptr_eq(generation, &self.generation) && !self.pending.events.is_empty())
            .then(|| self.pending.drain())
    }
    fn follow(&mut self, navigation: u64) {
        if navigation != self.navigation {
            if let Some(links) = &mut self.links {
                *links = Correlations::default();
                self.pending.seq = 0;
            }
            self.pending.events.clear();
            self.pending.dropped = 0;
            self.model = None;
            self.navigation = navigation;
            self.generation = Arc::new(());
        }
    }
}
impl Shell {
    pub(in crate::shell) fn record_plugin_frame(&mut self, index: usize, frame: &SessionFrame) {
        if self.session != Some(index)
            || !self
                .snapshot
                .sessions
                .get(index)
                .is_some_and(|s| s.visible() && s.id == frame.session_id)
        {
            return;
        }
        if matches!(
            frame.event.as_str(),
            "" | "connection_offline"
                | "connection_reconnecting"
                | "connection_online"
                | "resync_required"
        ) {
            self.record_activity(None, None);
        }
        if let Some(event) = Lifecycle::frame(&frame.event, &frame.projection.phase) {
            self.record_activity(Some(event), Some(frame));
            if frame.event == "agent_settled"
                && !self
                    .snapshot
                    .sessions
                    .iter()
                    .enumerate()
                    .any(|(i, s)| i != index && s.visible() && self.sidebar_session_running(i, s))
            {
                self.record_plugin_event(Lifecycle::Idle);
            }
        } else if frame.compaction_active == Some(false)
            && self
                .runtime
                .frame
                .as_ref()
                .is_some_and(|old| old.projection.compaction_active == Some(true))
        {
            self.record_plugin_event(Lifecycle::Compacted);
        }
    }
    pub(in crate::shell) fn record_plugin_event(&mut self, event: Lifecycle) {
        self.record_activity(Some(event), None);
    }
    fn record_activity(&mut self, event: Option<Lifecycle>, frame: Option<&SessionFrame>) {
        if self.settings.open
            && let Some(event) = event
            && let Ok(Value::String(kind)) = serde_json::to_value(event)
        {
            self.record_plugin_debug_event(&kind);
        }
        self.record_worker_event(event, frame);
        let Some(node) = self.node.as_ref().filter(|node| node.is_local()) else {
            return;
        };
        for &slot in UiSlot::PANELS {
            let Some(doc) = self.plugin_ui.document(slot) else {
                continue;
            };
            if doc.revision != self.desktop_plugins.archives.revision
                || self.plugin_surface(&doc.surface, slot).is_none()
            {
                continue;
            }
            let Some(stream) = self
                .plugin_ui
                .document_mut(slot)
                .as_mut()
                .and_then(InspectorDocument::interactive)
                .and_then(|p| p.mount.as_mut())
                .and_then(|m| m.lifecycle.as_mut())
            else {
                continue;
            };
            if stream.node.same_connection(node) {
                stream.follow(self.navigation_revision);
                stream.push(event, frame);
            }
        }
    }
}
fn current<'a>(shell: &'a mut Shell, token: &Arc<()>) -> Option<&'a mut super::Mount> {
    let node = shell.node.as_ref().filter(|n| n.is_local())?;
    let mount = shell
        .plugin_ui
        .document_for_mut(token)?
        .interactive()?
        .mount
        .as_mut()?;
    let stream = mount.lifecycle.as_mut()?;
    if !stream.node.same_connection(node) {
        mount.lifecycle = None;
        return None;
    }
    stream.follow(shell.navigation_revision);
    Some(mount)
}
// Called after the panel's own job permission and live scope have been rechecked.
pub(super) fn panel_stream<'a>(shell: &'a mut Shell, token: &Arc<()>) -> Option<&'a mut Stream> {
    current(shell, token)?.lifecycle.as_mut()
}
pub(super) fn pending(shell: &mut Shell, token: &Arc<()>) -> Option<(Arc<()>, &'static str)> {
    current(shell, token)?;
    let model = shell
        .latest_runtime_state()
        .and_then(|s| s.model_id.clone());
    let stream = panel_stream(shell, token)?;
    stream
        .has_pending(model)
        .then(|| (stream.generation(), stream.capability()))
}
pub(super) fn deliver(shell: &mut Shell, token: &Arc<()>, generation: &Arc<()>, admitted: bool) {
    let Some(mount) = current(shell, token) else {
        return;
    };
    let Some(stream) = mount
        .lifecycle
        .as_mut()
        .filter(|s| Arc::ptr_eq(&s.generation, generation))
    else {
        return;
    };
    if !admitted {
        mount.lifecycle = None;
        return;
    }
    let Some(value) = stream.take_batch(generation) else {
        return;
    };
    mount
        .view
        .event(&json!({"type":"hostState","field":"lifecycle","value":value}));
}
#[cfg(test)]
pub(super) fn test_frame(event: &str, call: Option<(&str, &str)>) -> SessionFrame {
    let mut projection = work_core::RunProjection::new("private-session");
    projection.phase = match event {
        "agent_start" => RunPhase::Accepted,
        "agent_settled" => RunPhase::Settled(SettlementOutcome::Completed),
        _ => RunPhase::Tool,
    };
    if let Some((id, name)) = call {
        projection.blocks.push(MessageBlock::ToolCall {
            id: id.into(),
            name: name.into(),
            arguments: r#"{"task":"private input"}"#.into(),
            output: "private output".into(),
            status: if event == "tool_execution_start" {
                ToolStatus::Running
            } else {
                ToolStatus::Completed
            },
        });
    }
    SessionFrame {
        session_id: "private-session".into(),
        history: Default::default(),
        message_page: Default::default(),
        projection,
        settlement: None,
        access: None,
        dialogs: vec![],
        pending_resume: false,
        event: event.into(),
        tool_call_id: call.map(|(id, _)| id.to_owned()),
        thinking_boundary: None,
        compaction_active: None,
        output_tokens: None,
        observed_at: Instant::now(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fields(links: &mut Correlations, frame: &SessionFrame, now: Instant) -> Value {
        let mut event = json!({});
        links.frame(&mut event, frame, now);
        assert!(!event.to_string().contains("private"));
        event
    }
    #[test]
    fn only_witnessed_calls_link_and_expire_with_their_turn() {
        let now = Instant::now();
        let mut links = Correlations::default();
        let start = test_frame("agent_start", None);
        let turn = fields(&mut links, &start, now);
        assert!(turn["turnId"].is_string());
        let call = Some(("private-tool", "functions.delegate_task"));
        let begin = test_frame("tool_execution_start", call);
        let end = test_frame("tool_execution_end", call);
        let tool = fields(&mut links, &begin, now);
        assert!(tool["toolId"].is_string() && tool["subagentId"].is_string());
        assert_eq!(turn["turnId"], tool["turnId"]);
        assert_eq!(fields(&mut links, &end, now), tool);
        assert_eq!(fields(&mut links, &end, now), turn);
        fields(&mut links, &begin, now);
        assert_eq!(fields(&mut links, &begin, now), turn);
        assert_eq!(fields(&mut links, &end, now), turn);
        let mut unknown = begin;
        unknown.tool_call_id = Some("other".into());
        assert_eq!(fields(&mut links, &unknown, now), turn);
        unknown.tool_call_id = None;
        assert_eq!(fields(&mut links, &unknown, now), turn);
        assert!(!delegated("subagent_log", ""));
        assert!(!delegated("agent_flow", r#"{"action":"plan"}"#));
        assert!(delegated("functions.agent_flow", r#"{"action":"run"}"#));
        let next = fields(&mut links, &start, now);
        assert_ne!(next, turn);
        let begin = test_frame("tool_execution_start", call);
        fields(&mut links, &begin, now);
        assert_eq!(
            fields(&mut links, &test_frame("agent_settled", None), now),
            next
        );
        assert_eq!(fields(&mut links, &end, now), json!({}));
        fields(&mut links, &start, now);
        fields(&mut links, &begin, now);
        let mut rebuilt = test_frame("tool_execution_end", call);
        rebuilt.projection.generation += 1;
        assert_eq!(fields(&mut links, &rebuilt, now), json!({}));
        fields(&mut links, &start, now);
        fields(&mut links, &begin, now);
        assert_eq!(fields(&mut links, &end, now + LINK_TTL), json!({}));
        assert!(links.calls.is_empty() && links.turn.is_none());
        let mut pending = Pending::default();
        pending.push(tool, now);
        pending.expire(now + LINK_TTL);
        assert_eq!(pending.drain(), json!({"events":[],"dropped":1}));
    }
    #[test]
    fn job_receipts_omit_details_and_cannot_replay_an_older_attempt() {
        let now = Instant::now();
        let id = Uuid::new_v4().to_string();
        let receipt = |attempt: u32, status: &str| json!({"id":id,"attempt":attempt,"status":status,"result":"private","task":"private"});
        let mut links = Correlations::default();
        let first = links.job(&receipt(1, "running"), now).unwrap();
        let token = &first["jobId"];
        assert_ne!(token.as_str(), Some(id.as_str()));
        assert!(links.job(&receipt(1, "running"), now).is_none());
        assert!(links.job(&receipt(1, "unverified"), now).is_none());
        assert!(links.job(&json!({"requested":true}), now).is_none());
        assert_eq!(
            links.job(&receipt(1, "failed"), now).unwrap(),
            json!({"kind":"job.status","status":"failed","jobId":token})
        );
        assert!(links.job(&receipt(1, "running"), now).is_none());
        assert_eq!(links.job(&receipt(2, "running"), now).unwrap(), first);
        assert!(links.job(&receipt(1, "failed"), now).is_none());
        assert_ne!(
            links.job(&receipt(2, "completed"), now + LINK_TTL).unwrap()["jobId"],
            *token
        );
    }
    #[test]
    fn bounded_events_never_replay_or_confuse_turn_end_with_settlement() {
        let mut buffer = Pending::default();
        for _ in 0..=MAX_EVENTS {
            buffer.push(json!({"kind":Lifecycle::ToolStarted}), Instant::now());
        }
        let batch = buffer.drain();
        assert_eq!(batch["dropped"], 1);
        assert_eq!(batch["events"][0], json!({"seq":2,"kind":"tool.started"}));
        assert_eq!(buffer.drain(), json!({"dropped":0,"events":[]}));
        let phase = RunPhase::Settled(SettlementOutcome::Failed);
        assert_eq!(Lifecycle::frame("turn_end", &phase), None);
        assert_eq!(
            Lifecycle::frame("agent_settled", &phase),
            Some(Lifecycle::TurnFailed)
        );
        assert_eq!(
            Lifecycle::frame(
                "agent_settled",
                &RunPhase::Settled(SettlementOutcome::Interrupted)
            ),
            Some(Lifecycle::TurnStopped)
        );
    }
}

#[cfg(all(test, feature = "ui-tests"))]
#[gpui::test]
fn lifecycle_is_local_and_cannot_deliver_across_navigation(cx: &mut gpui::TestAppContext) {
    use crate::shell::workbench::Workbench;
    let root = tempfile::tempdir().unwrap();
    let cx = super::super::plugin_tabs_fixture(cx, false, false);
    cx.update(|window, cx| {
        let view = Workbench::from_window(window, cx)
            .unwrap()
            .read(cx)
            .active();
        view.update(cx, |shell, _| {
            shell.node = None;
            assert!(Stream::new(shell).is_err());
            assert!(Stream::new_correlated(shell).is_err());
            shell.node = Some(Node::share_test_node(root.path()));
            let mut stream = Stream::new(shell).unwrap();
            let mut replacement = Stream::new(shell).unwrap();
            let mut correlated = Stream::new_correlated(shell).unwrap();
            let mut independent = Stream::new_correlated(shell).unwrap();
            assert_eq!(correlated.capability(), OBSERVE_CORRELATED);
            assert_eq!(stream.capability(), OBSERVE_LIFECYCLE);
            let receipt = json!({"id":Uuid::new_v4(),"status":"running","attempt":1});
            stream.observe_jobs("desktop.jobs.create", &receipt);
            assert!(!stream.has_pending(None));
            let generation = correlated.generation();
            let observe = |stream: &mut Stream| {
                stream.observe_jobs("desktop.jobs.create", &receipt);
                stream.take_batch(&stream.generation()).unwrap()["events"][0]["jobId"].clone()
            };
            let id = observe(&mut correlated);
            assert!(id.is_string());
            assert_ne!(observe(&mut independent), id);
            correlated.follow(shell.navigation_revision + 1);
            assert_ne!(observe(&mut correlated), id);
            correlated.push(Some(Lifecycle::FileSaved), None);
            assert!(correlated.take_batch(&generation).is_none());
            assert!(correlated.take_batch(&independent.generation()).is_none());
            replacement.model = None;
            assert!(!replacement.has_pending(Some("first".into())));
            assert!(replacement.has_pending(Some("next".into())));
            assert!(replacement.take_batch(&stream.generation()).is_none());
            assert_eq!(
                replacement.take_batch(&replacement.generation()).unwrap(),
                json!({"events":[{"seq":1,"kind":"session.modelChanged"}],"dropped":0})
            );
            let old = stream.generation.clone();
            stream.push(Some(Lifecycle::FileSaved), None);
            stream.follow(shell.navigation_revision + 1);
            stream.push(Some(Lifecycle::SessionOpened), None);
            assert!(stream.take_batch(&old).is_none());
            let current = stream.generation.clone();
            let batch = stream.take_batch(&current).unwrap();
            assert_eq!(
                batch,
                json!({"events":[{"seq":2,"kind":"session.opened"}],"dropped":0})
            );
            assert!(stream.take_batch(&current).is_none());
        });
    });
}
