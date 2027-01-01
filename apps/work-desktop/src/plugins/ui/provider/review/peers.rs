//! Correlate writes from sibling columns separately for each approved path.
//! No second session subscription, transcript access or provider-facing identity.
use super::{Context, Div, Instance, Shell, Target, Uuid, div, follow};
use crate::{data::SessionFrame, shell::tool_files};
use gpui::prelude::*;
use std::collections::HashMap;
use work_core::{ConnectionState, RunProjection};

#[derive(Default)]
pub(super) struct Watch {
    // Retain only sources which started an edit to the confirmed file.
    active: HashMap<String, (u64, u64, follow::Calls)>,
}
#[derive(Debug, PartialEq)]
enum Outcome {
    Unchanged,
    Pending,
    Cleared,
    Written,
    Uncertain,
}

struct Source<'a> {
    session: &'a str,
    nav: u64,
    event: &'a str,
    call: Option<&'a str>,
    run: &'a RunProjection,
    access: bool,
}
impl Watch {
    #[cfg(all(test, feature = "ui-tests"))]
    pub(super) async fn check_live(
        node: &crate::data::Node,
        project: &str,
        owner: &str,
        root: &str,
    ) {
        use crate::data::{Creation, Prompt};
        let peer = match node
            .create_session(project.to_owned(), None, false, "rpi".into())
            .await
            .unwrap()
        {
            Creation::Created(s) => s,
            Creation::ReadFailed { error, .. } | Creation::WriteFailed(error) => panic!("{error}"),
        };
        assert_ne!(owner, peer.id);
        assert_eq!(project, peer.project_id);
        let (mut stream, watch) = node.watch(peer.id.clone(), None);
        let first = stream.recv().await.unwrap().unwrap();
        assert!(super::snapshot::idle(&first));
        let mut peers = Self::default();
        node.prompt(peer.id.clone(), Prompt::Text("workspace-peer-test".into()))
            .await
            .unwrap()
            .unwrap()
            .response
            .unwrap();
        let mut events = Vec::new();
        loop {
            let f = tokio::time::timeout(std::time::Duration::from_secs(15), stream.recv())
                .await
                .unwrap()
                .unwrap()
                .unwrap();
            assert_eq!(f.session_id, peer.id);
            if f.event == "agent_settled" {
                break;
            }
            if matches!(
                f.event.as_str(),
                "tool_execution_start" | "tool_execution_end"
            ) {
                let source = Source {
                    session: &f.session_id,
                    nav: 0,
                    event: &f.event,
                    call: f.tool_call_id.as_deref(),
                    run: &f.projection,
                    access: f.access.is_some(),
                };
                events.push(peers.observe(root, "README.md", &source));
            }
        }
        assert_eq!(events, [Outcome::Pending, Outcome::Written]);
        watch.abort();
    }

    pub(super) fn pending(&self) -> bool {
        !self.active.is_empty()
    }
    fn missing(&self, mut live: impl FnMut(&str, u64, u64) -> bool) -> Option<String> {
        self.active.iter().find_map(|(id, (nav, generation, _))| {
            (!live(id, *nav, *generation)).then(|| id.clone())
        })
    }
    fn observe(&mut self, root: &str, path: &str, source: &Source<'_>) -> Outcome {
        let previous = self.active.remove(source.session);
        let busy = previous.is_some();
        if !source.access
            || source.run.connection != ConnectionState::Online
            || !matches!(source.event, "tool_execution_start" | "tool_execution_end")
            || previous.as_ref().is_some_and(|(nav, generation, _)| {
                *nav != source.nav || *generation != source.run.generation
            })
        {
            return if busy {
                Outcome::Uncertain
            } else {
                Outcome::Unchanged
            };
        }
        if !busy && source.event != "tool_execution_start" {
            return Outcome::Unchanged;
        }
        let mut calls = previous.map(|(_, _, calls)| calls).unwrap_or_default();
        let change = calls.observe_file(source.event, source.call, source.run, |raw| {
            !raw.split('/').any(|part| part == "..")
                && tool_files::project_path(raw, root).as_deref() == Some(path)
        });
        if change.is_some() {
            return Outcome::Written;
        }
        if calls.running() > 0 {
            self.active.insert(
                source.session.to_owned(),
                (source.nav, source.run.generation, calls),
            );
            if busy {
                Outcome::Unchanged
            } else {
                Outcome::Pending
            }
        } else if busy {
            // A failed or cancelled tool produced no successful receipt.
            let failed=source.run.blocks.iter().any(|block| {
                matches!(block,work_core::MessageBlock::ToolCall{id,status:work_core::ToolStatus::Failed|work_core::ToolStatus::Cancelled,..} if Some(id.as_str())==source.call)
            });
            if source.event == "tool_execution_end" && failed {
                Outcome::Cleared
            } else {
                Outcome::Uncertain
            }
        } else {
            Outcome::Unchanged
        }
    }
}

pub(in crate::shell::desktop_plugins::ui::provider) struct Notice {
    pub(super) target: Target,
    source: String,
    written: bool,
    ticket: Uuid,
}
// A captured file and the active review have distinct tickets. A missing
// ticket also denies a delayed confirmation after the review has closed.
fn clear_for<'a>(mut watches: impl Iterator<Item = (Uuid, &'a Watch)>, ticket: Uuid) -> bool {
    watches.any(|(id, watch)| id == ticket && !watch.pending())
}
impl Instance {
    pub(super) fn peer_clear(&self, ticket: Uuid) -> bool {
        clear_for(self.watches(), ticket)
    }
    fn peer_busy(&self) -> bool {
        self.watches().any(|(_, watch)| watch.pending())
    }
    fn stop_after_peer(&mut self, ticket: Uuid, source: String, written: bool) {
        let target = if let Some(index) = self.captures.iter().position(|c| c.ticket == ticket) {
            self.captures.remove(index).target
        } else if let Some(review) = self.review.as_ref().filter(|r| r.ticket == ticket) {
            let target = review.target.clone();
            self.finish_review(true);
            target
        } else {
            return;
        };
        self.conflict = Some(Notice {
            target,
            source,
            written,
            ticket: Uuid::new_v4(),
        });
    }
    fn watched(&self) -> Option<&Target> {
        self.captures
            .first()
            .map(|c| &c.target)
            .or_else(|| self.review.as_ref().map(|r| &r.target))
    }
    fn watches(&self) -> impl Iterator<Item = (Uuid, &Watch)> {
        self.captures
            .iter()
            .map(|c| (c.ticket, &c.peers))
            .chain(self.review.iter().map(|r| (r.ticket, &r.peers)))
    }
}

impl Shell {
    // A column can disappear without an end event. Never leave a review paused
    // indefinitely or count the missing receipt as a successful write.
    pub(in crate::shell::desktop_plugins::ui::provider) fn check_peer_sources(
        &mut self,
        cx: &mut Context<Self>,
    ) {
        let Some(app) = self
            .plugin_ui
            .provider
            .running
            .as_ref()
            .filter(|app| app.peer_busy())
        else {
            return;
        };
        let Some(target) = app.watched().filter(|t| t.current(self)) else {
            return;
        };
        let columns = self.other_columns(cx);
        let missing: Vec<_> = app
            .watches()
            .filter_map(|(ticket, watch)| {
                watch
                    .missing(|session, nav, generation| {
                        columns.iter().any(|column| {
                            let peer = column.read(cx);
                            peer.navigation_revision == nav
                                && peer
                                    .project
                                    .and_then(|i| peer.snapshot.projects.get(i))
                                    .is_some_and(|p| {
                                        !p.removed
                                            && p.id == target.project
                                            && p.path == target.root
                                    })
                                && peer
                                    .session
                                    .and_then(|i| peer.snapshot.sessions.get(i))
                                    .is_some_and(|s| {
                                        s.id == session
                                            && s.visible()
                                            && !s.project_removed
                                            && s.project_id == target.project
                                    })
                                && peer.runtime.frame.as_ref().is_some_and(|f| {
                                    f.access.is_some()
                                        && f.session_id == session
                                        && f.projection.connection == ConnectionState::Online
                                        && f.projection.generation == generation
                                })
                        })
                    })
                    .map(|source| (ticket, source))
            })
            .collect();
        if !missing.is_empty()
            && let Some(app) = self.plugin_ui.provider.running.as_mut()
        {
            for (ticket, source) in missing {
                app.stop_after_peer(ticket, source, false);
            }
            cx.notify();
        }
    }

    pub(in crate::shell::desktop_plugins::ui::provider) fn observe_peer_writes(
        &self,
        index: usize,
        frame: &SessionFrame,
        cx: &mut Context<Self>,
    ) {
        if !matches!(
            frame.event.as_str(),
            "tool_execution_start"
                | "tool_execution_end"
                | "agent_start"
                | "agent_settled"
                | "connection_offline"
                | "connection_reconnecting"
                | "resync_required"
                | ""
        ) || self.session != Some(index)
            || !self.node.as_ref().is_some_and(|n| n.is_local())
        {
            return;
        }
        let Some(session) = self
            .snapshot
            .sessions
            .get(index)
            .filter(|s| s.id == frame.session_id && s.visible() && !s.project_removed)
        else {
            return;
        };
        let Some(project) = self
            .project
            .and_then(|i| self.snapshot.projects.get(i))
            .filter(|p| !p.removed && p.id == session.project_id)
        else {
            return;
        };
        for peer in self.other_columns(cx) {
            let s = peer.read(cx);
            let Some(target) = s
                .plugin_ui
                .provider
                .running
                .as_ref()
                .and_then(Instance::watched)
            else {
                continue;
            };
            if target.project != project.id
                || target.root != project.path
                || target.session.session.as_deref() == Some(&session.id)
                || !target.current(s)
                || !s.provider_selected()
            {
                continue;
            }
            let source = Source {
                session: &session.id,
                nav: self.navigation_revision,
                event: &frame.event,
                call: frame.tool_call_id.as_deref(),
                run: &frame.projection,
                access: frame.access.is_some(),
            };
            peer.update(cx, |s, cx| {
                let Some(app) = s.plugin_ui.provider.running.as_mut() else {
                    return;
                };
                let mut changed = false;
                let mut stopped = Vec::new();
                let watches = app
                    .captures
                    .iter_mut()
                    .map(|c| (c.ticket, &c.target, &mut c.peers))
                    .chain(
                        app.review
                            .iter_mut()
                            .map(|r| (r.ticket, &r.target, &mut r.peers)),
                    );
                for (ticket, target, watch) in watches {
                    let outcome = watch.observe(&target.root, &target.path, &source);
                    changed |= outcome != Outcome::Unchanged;
                    if matches!(outcome, Outcome::Written | Outcome::Uncertain) {
                        stopped.push((ticket, outcome == Outcome::Written));
                    }
                }
                if !changed {
                    return;
                }
                for (ticket, written) in stopped {
                    app.stop_after_peer(ticket, session.id.clone(), written);
                }
                cx.notify();
            });
        }
    }

    pub(in crate::shell::desktop_plugins::ui::provider) fn peer_notice(
        &self,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let app = self.plugin_ui.provider.running.as_ref()?;
        if app.peer_busy() {
            return Some(div().child(self.text(
                self.tr(
                    "其他分栏正在写入，相关文件的审核已暂停。",
                    "Another column is writing. Review is paused for the affected files.",
                ),
                12.,
                self.palette.muted,
            )));
        }
        let conflict = app.conflict.as_ref().filter(|n| n.target.current(self))?;
        let source = self
            .snapshot
            .sessions
            .iter()
            .find(|s| {
                s.id == conflict.source
                    && s.visible()
                    && !s.project_removed
                    && s.project_id == conflict.target.project
            })
            .map(|s| s.title.as_str())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(self.tr("其他分栏", "Another column"));
        let source: String = source
            .chars()
            .filter(|c| {
                !c.is_control() && !matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
            })
            .take(80)
            .collect();
        let label = if conflict.written {
            self.tr(
                "其他会话已写入，审核已停止",
                "Another session wrote this file. Review stopped",
            )
        } else {
            self.tr(
                "其他会话写入结果未知，审核已停止",
                "Another session’s write is unconfirmed. Review stopped",
            )
        };
        let ticket = conflict.ticket;
        Some(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(self.text(label, 12., self.palette.danger))
                .child(
                    self.text(
                        format!("{} · {}", conflict.target.path, source),
                        12.,
                        self.palette.text,
                    )
                    .truncate(),
                )
                .child(
                    self.button("workspace-dismiss-conflict", self.tr("知道了", "Dismiss"))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            if let Some(app) = s.plugin_ui.provider.running.as_mut()
                                && app.conflict.as_ref().is_some_and(|n| n.ticket == ticket)
                            {
                                app.conflict = None;
                                cx.notify();
                            }
                        })),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use work_core::{MessageBlock, ToolStatus};

    fn step(
        watch: &mut Watch,
        session: &str,
        nav: u64,
        cursor: u64,
        path: &str,
        status: ToolStatus,
    ) -> Outcome {
        let mut run = RunProjection::new(session);
        run.cursor = Some(cursor);
        let event = if status == ToolStatus::Running {
            "tool_execution_start"
        } else {
            "tool_execution_end"
        };
        run.blocks.push(MessageBlock::ToolCall {
            id: "call".into(),
            name: "write".into(),
            arguments: serde_json::json!({"path":path,"content":"fixture"}).to_string(),
            output: String::new(),
            status,
        });
        watch.observe(
            "/repo",
            "a.rs",
            &Source {
                session,
                nav,
                event,
                call: Some("call"),
                run: &run,
                access: true,
            },
        )
    }
    #[test]
    fn pending_writes_pause_only_the_matching_ticket() {
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        let mut first = Watch::default();
        let second = Watch::default();
        assert_eq!(
            step(&mut first, "peer", 1, 1, "a.rs", ToolStatus::Running),
            Outcome::Pending
        );
        let watches = [(a, &first), (b, &second)];
        assert!(!clear_for(watches.into_iter(), a));
        assert!(clear_for(watches.into_iter(), b));
        assert!(!clear_for(watches.into_iter(), Uuid::new_v4()));
        assert_eq!(
            step(&mut first, "peer", 1, 2, "a.rs", ToolStatus::Cancelled),
            Outcome::Cleared
        );
        assert!(clear_for([(a, &first), (b, &second)].into_iter(), a));
        assert!(!clear_for([(b, &second)].into_iter(), a));
    }
    #[test]
    fn only_witnessed_same_checkout_writes_block_the_review() {
        let mut watch = Watch::default();
        for path in [
            "b.rs",
            "/other/a.rs",
            "../a.rs",
            "/repo-old/a.rs",
            "/repo/link/../a.rs",
            ".env",
        ] {
            assert_eq!(
                step(&mut watch, "one", 1, 1, path, ToolStatus::Running),
                Outcome::Unchanged
            );
            assert_eq!(
                step(&mut watch, "one", 1, 2, path, ToolStatus::Completed),
                Outcome::Unchanged
            );
        }
        assert!(!watch.pending());
        assert_eq!(
            step(&mut watch, "one", 1, 1, "a.rs", ToolStatus::Completed),
            Outcome::Unchanged
        );
        assert_eq!(
            step(&mut watch, "one", 1, 2, "./a.rs", ToolStatus::Running),
            Outcome::Pending
        );
        assert_eq!(
            step(&mut watch, "two", 1, 3, "./a.rs", ToolStatus::Completed),
            Outcome::Unchanged
        );
        assert_eq!(
            step(&mut watch, "one", 1, 2, "./a.rs", ToolStatus::Completed),
            Outcome::Unchanged
        );
        assert!(watch.pending());
        assert_eq!(
            step(&mut watch, "one", 1, 4, "./a.rs", ToolStatus::Completed),
            Outcome::Written
        );
        assert!(!watch.pending());
    }
    #[test]
    fn switching_or_removing_a_pending_source_invalidates_its_receipt() {
        let mut watch = Watch::default();
        assert_eq!(
            step(&mut watch, "peer", 2, 4, "a.rs", ToolStatus::Running),
            Outcome::Pending
        );
        assert_eq!(
            watch.missing(|id, nav, generation| id == "peer" && nav == 2 && generation == 0),
            None
        );
        assert_eq!(watch.missing(|_, nav, _| nav == 3).as_deref(), Some("peer"));
        assert_eq!(
            watch.missing(|_, _, generation| generation == 1).as_deref(),
            Some("peer")
        );
        assert_eq!(watch.missing(|_, _, _| false).as_deref(), Some("peer"));
    }
    #[test]
    fn independent_sources_failures_and_lost_generation_are_not_successes() {
        let mut watch = Watch::default();
        for session in ["one", "two"] {
            assert_eq!(
                step(&mut watch, session, 1, 1, "/repo/a.rs", ToolStatus::Running),
                Outcome::Pending
            );
        }
        assert_eq!(
            step(&mut watch, "one", 1, 2, "/repo/a.rs", ToolStatus::Failed),
            Outcome::Cleared
        );
        assert!(watch.pending());
        assert_eq!(
            step(&mut watch, "two", 1, 2, "/repo/a.rs", ToolStatus::Cancelled),
            Outcome::Cleared
        );
        assert!(!watch.pending());
        assert_eq!(
            step(&mut watch, "one", 1, 3, "a.rs", ToolStatus::Running),
            Outcome::Pending
        );
        assert_eq!(
            step(&mut watch, "one", 2, 4, "a.rs", ToolStatus::Completed),
            Outcome::Uncertain
        );
        assert_eq!(
            step(&mut watch, "two", 1, 5, "a.rs", ToolStatus::Running),
            Outcome::Pending
        );
        let run = RunProjection::new("two");
        assert_eq!(
            watch.observe(
                "/repo",
                "a.rs",
                &Source {
                    session: "two",
                    nav: 1,
                    event: "connection_offline",
                    call: None,
                    run: &run,
                    access: false
                }
            ),
            Outcome::Uncertain
        );
        assert!(!watch.pending());
    }
}
