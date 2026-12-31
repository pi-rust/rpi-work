//! Per-mount and per-worker, local activity notifications. No persisted history, arguments or user text.
use super::{InspectorDocument, Shell, UiSlot};
use crate::data::{Node, SessionFrame};
use serde::Serialize;
use serde_json::{Value, json};
use std::{collections::VecDeque, sync::Arc};
use work_core::{RunPhase, SettlementOutcome};

const MAX_EVENTS: usize = 64;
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
#[derive(Default)]
struct Pending {
    seq: u64,
    events: VecDeque<(u64, Lifecycle)>,
    dropped: usize,
}
impl Pending {
    fn push(&mut self, event: Lifecycle) {
        if self.events.len() == MAX_EVENTS {
            self.events.pop_front();
            self.dropped = self.dropped.saturating_add(1);
        }
        self.seq = self.seq.wrapping_add(1);
        self.events.push_back((self.seq, event));
    }
    fn drain(&mut self) -> Value {
        let events = self
            .events
            .drain(..)
            .map(|(seq, kind)| json!({"seq":seq,"kind":kind}))
            .collect::<Vec<_>>();
        json!({"events":events,"dropped":std::mem::take(&mut self.dropped)})
    }
}
pub(super) struct Stream {
    node: Node,
    generation: Arc<()>,
    pending: Pending,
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
            navigation: shell.navigation_revision,
            model: shell
                .latest_runtime_state()
                .and_then(|s| s.model_id.clone()),
        })
    }
    pub(super) fn generation(&self) -> Arc<()> {
        self.generation.clone()
    }
    pub(super) fn push(&mut self, event: Lifecycle) {
        self.pending.push(event);
    }
    pub(super) fn has_pending(&mut self, model: Option<String>) -> bool {
        if let Some(model) = model {
            if self.model.as_ref().is_some_and(|old| old != &model) {
                self.push(Lifecycle::ModelChanged);
            }
            self.model = Some(model);
        }
        !self.pending.events.is_empty()
    }
    pub(super) fn take_batch(&mut self, generation: &Arc<()>) -> Option<Value> {
        (Arc::ptr_eq(generation, &self.generation) && !self.pending.events.is_empty())
            .then(|| self.pending.drain())
    }
    fn follow(&mut self, navigation: u64) {
        if navigation != self.navigation {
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
        if let Some(event) = Lifecycle::frame(&frame.event, &frame.projection.phase) {
            self.record_plugin_event(event);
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
        if self.settings.open
            && let Ok(Value::String(kind)) = serde_json::to_value(event)
        {
            self.record_plugin_debug_event(&kind);
        }
        self.record_worker_event(event);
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
                stream.pending.push(event);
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
pub(super) fn pending(shell: &mut Shell, token: &Arc<()>) -> Option<Arc<()>> {
    current(shell, token)?;
    let model = shell
        .latest_runtime_state()
        .and_then(|s| s.model_id.clone());
    let stream = current(shell, token)?.lifecycle.as_mut()?;
    stream.has_pending(model).then(|| stream.generation())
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
mod tests {
    use super::*;
    #[test]
    fn bounded_events_never_replay_or_confuse_turn_end_with_settlement() {
        let mut buffer = Pending::default();
        for _ in 0..=MAX_EVENTS {
            buffer.push(Lifecycle::ToolStarted);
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
            shell.node = Some(Node::share_test_node(root.path()));
            let mut stream = Stream::new(shell).unwrap();
            let mut replacement = Stream::new(shell).unwrap();
            replacement.model = None;
            assert!(!replacement.has_pending(Some("first".into())));
            assert!(replacement.has_pending(Some("next".into())));
            assert!(replacement.take_batch(&stream.generation()).is_none());
            assert_eq!(
                replacement.take_batch(&replacement.generation()).unwrap(),
                json!({"events":[{"seq":1,"kind":"session.modelChanged"}],"dropped":0})
            );
            let old = stream.generation.clone();
            stream.pending.push(Lifecycle::FileSaved);
            stream.follow(shell.navigation_revision + 1);
            stream.pending.push(Lifecycle::SessionOpened);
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
