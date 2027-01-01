//! Explicitly approved files for one local conversation run. No tool payloads,
//! file contents or session identifiers are written to layout storage.
use super::super::{Context, READY, Shell, UiScope, UiSlot, Window};
use super::{Plan, Request, Target, bridge, follow, prompt::CapturePrompt};
use crate::data::SessionFrame;
use gpui::{AnyWindowHandle, Div, div, prelude::*};
use uuid::Uuid;
use work_core::{ConnectionState, RunPhase, RunProjection, SettlementOutcome};

// At most 4 MiB of original and final UTF-8 text combined.
const MAX_CAPTURE_FILES: usize = 8;

#[derive(Default, PartialEq, Eq, Debug)]
enum Phase {
    #[default]
    Armed,
    Running,
    AwaitingAccess,
    Reading,
    Complete,
}

#[derive(Default)]
struct Trace {
    phase: Phase,
    generation: u64,
    calls: follow::Calls,
    ids: Vec<String>,
    // Planned paths must begin with one complete write. Only sequential edits
    // may follow. A failed, duplicated or overlapping operation ends eligibility.
    initial_write: bool,
    ambiguous: bool,
}
impl Trace {
    fn planned_chain(&self) -> bool {
        self.initial_write && !self.ambiguous && self.calls.running() == 0
    }
    fn observe(
        &mut self,
        event: &str,
        id: Option<&str>,
        run: &RunProjection,
        access: bool,
        path: &str,
        absolute: &str,
    ) -> Option<bool> {
        if run.generation != self.generation
            || run.connection != ConnectionState::Online
            || matches!(
                event,
                "" | "connection_online"
                    | "resync_required"
                    | "connection_reconnecting"
                    | "connection_offline"
            )
        {
            return None;
        }
        // Settlement deliberately clears SessionAccess. Only its matching refresh
        // may authorize a second read, never the settlement event by itself.
        if !access && event != "agent_settled" && self.phase != Phase::AwaitingAccess {
            return None;
        }
        match event {
            "agent_start" if self.phase == Phase::Armed => self.phase = Phase::Running,
            "agent_start" => return None,
            "agent_settled" if self.phase == Phase::Running => {
                if run.phase != RunPhase::Settled(SettlementOutcome::Completed)
                    || self.ids.is_empty()
                    || self.calls.running() != 0
                {
                    return None;
                }
                self.phase = Phase::AwaitingAccess;
            }
            "access" if self.phase == Phase::AwaitingAccess => {
                if !access || run.phase != RunPhase::Settled(SettlementOutcome::Completed) {
                    return None;
                }
                self.phase = Phase::Reading;
                return Some(true);
            }
            "tool_execution_start" | "tool_execution_end" if self.phase == Phase::Running => {
                let before = self.calls.running();
                let completed = self
                    .calls
                    .observe_file(event, id, run, |file| file == path || file == absolute);
                let active = self.calls.running();
                if active > 1 || (before > active && completed.is_none()) {
                    self.ambiguous = true;
                }
                if completed.is_some() {
                    let id = id?;
                    if self.ids.len() >= 32 || self.ids.iter().any(|i| i == id) {
                        return None;
                    }
                    let receipt = run.blocks.iter().rev().find(|b| b.id() == id);
                    let Some(work_core::MessageBlock::ToolCall { name, .. }) = receipt else {
                        return None;
                    };
                    if self.ids.is_empty() {
                        self.initial_write =
                            work_viewmodel::conversation::tool_display::is_write(name);
                    } else if !work_viewmodel::conversation::tool_display::is_edit(name) {
                        self.ambiguous = true;
                    }
                    self.ids.push(id.to_owned());
                }
            }
            "tool_execution_start" | "tool_execution_end" | "agent_settled" => return None,
            _ => (),
        }
        Some(false)
    }
}

pub(in crate::shell::desktop_plugins::ui::provider) struct Capture {
    pub(super) target: Target,
    pub(super) peers: super::peers::Watch,
    pub(super) ticket: Uuid,
    handle: AnyWindowHandle,
    trace: Trace,
    before: String,
    after: Option<String>,
}

pub(super) fn checked_plan(
    path: &str,
    before: &str,
    after: &str,
    current: &str,
    patches: &[String],
) -> Option<Plan> {
    if current != after {
        return None;
    }
    let plan = Plan::build(path, after, patches, Some(before))?;
    (plan.render(None, true) == before && plan.render(None, false) == after).then_some(plan)
}
impl Capture {
    pub(super) fn pair(&self) -> Option<(Uuid, String, String)> {
        Some((self.ticket, self.before.clone(), self.after.clone()?))
    }
    pub(super) fn valid_frame(&self, frame: &SessionFrame) -> bool {
        frame.projection.connection == ConnectionState::Online
            && frame.projection.generation == self.trace.generation
            && (frame.access.is_some() || self.trace.phase == Phase::AwaitingAccess)
    }
    fn matches(&self, path: &str, ids: &[String]) -> bool {
        self.target.path == path
            && !self.peers.pending()
            && self.trace.phase == Phase::Complete
            && !ids.is_empty()
            && (!self.target.planned || self.trace.planned_chain())
            && self.trace.ids == ids
    }
}

pub(super) fn idle(frame: &SessionFrame) -> bool {
    frame.access.is_some()
        && frame.projection.connection == ConnectionState::Online
        && matches!(
            frame.projection.phase,
            RunPhase::Ready | RunPhase::Settled(_)
        )
}
fn bounded(text: &str) -> bool {
    text.len() <= 256 * 1024 && !text.contains('\0') && text.lines().take(32769).count() <= 32768
}
fn accepts_file<'a>(
    mut files: impl ExactSizeIterator<Item = (&'a str, &'a Phase, bool)>,
    path: &str,
) -> bool {
    files.len() < MAX_CAPTURE_FILES
        && bridge::safe_path(path)
        && !path.split('/').any(|part| part.starts_with('.'))
        && !path.chars().any(|ch| {
            ch.is_control() || matches!(ch,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
        })
        && files.all(|(other, phase, pending)| *phase == Phase::Armed && other != path && !pending)
}
fn can_add(captures: &[Capture], path: &str) -> bool {
    accepts_file(
        captures
            .iter()
            .map(|c| (c.target.path.as_str(), &c.trace.phase, c.peers.pending())),
        path,
    )
}

impl Shell {
    pub(in crate::shell) fn workspace_recorded(&self, path: &str, ids: &[String]) -> Option<Uuid> {
        self.plugin_ui
            .provider
            .running
            .as_ref()
            .filter(|app| app.review.is_none())
            .and_then(|a| {
                a.captures
                    .iter()
                    .find(|c| c.target.current(self) && c.matches(path, ids))
            })
            .map(|c| c.ticket)
    }
    pub(in crate::shell::desktop_plugins::ui::provider) fn capture_controls(
        &self,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let app = self.plugin_ui.provider.running.as_ref()?;
        if !app.can_review || app.review.is_some() {
            return None;
        }
        let mut row = div().flex().flex_wrap().items_center().gap_1();
        if let Some(first) = app.captures.first() {
            let status = if app.captures.iter().any(|c| c.trace.phase == Phase::Reading) {
                self.tr("核对中", "Checking")
            } else {
                match first.trace.phase {
                    Phase::Armed => self.tr("等待下一轮", "Waiting for next turn"),
                    Phase::Running => self.tr("记录本轮", "Recording turn"),
                    Phase::AwaitingAccess | Phase::Reading => self.tr("核对中", "Checking"),
                    Phase::Complete => self.tr("快照已就绪", "Snapshots ready"),
                }
            };
            let tickets: Vec<_> = app.captures.iter().map(|c| c.ticket).collect();
            let active = app
                .captures
                .iter()
                .find(|c| Some(&c.target.path) == app.active_file.as_ref())
                .unwrap_or(first);
            let label = format!(
                "{status} · {}/{} · {}",
                tickets.len(),
                MAX_CAPTURE_FILES,
                active.target.path
            );
            row = row
                .child(self.text(label, 12., self.palette.muted).truncate())
                .child(
                    self.button(
                        "workspace-forget",
                        self.tr("丢弃全部快照", "Discard all snapshots"),
                    )
                    .on_click(cx.listener(move |s, _, _, cx| {
                        if let Some(app) = s.plugin_ui.provider.running.as_mut()
                            && app
                                .captures
                                .iter()
                                .map(|c| c.ticket)
                                .eq(tickets.iter().copied())
                        {
                            app.captures.clear();
                            cx.notify();
                        }
                    })),
                );
        }
        let can_plan = app.resume.is_some()
            && app.last_state == READY
            && self.runtime.frame.as_ref().is_some_and(idle)
            && app.captures.len() < MAX_CAPTURE_FILES
            && app
                .captures
                .iter()
                .all(|c| c.trace.phase == Phase::Armed && !c.peers.pending());
        if can_plan {
            row = row.child(
                self.button(
                    "workspace-plan",
                    self.tr("预登记新路径…", "Watch a new path…"),
                )
                .on_click(cx.listener(|s, _, w, cx| s.choose_planned(w, cx))),
            );
        }
        if let Some(path) = app.active_file.clone()
            && can_plan
            && can_add(&app.captures, &path)
        {
            let label = if app.captures.is_empty() {
                self.tr("记录下轮文件快照…", "Record next turn…")
            } else {
                self.tr("添加当前文件…", "Add current file…")
            };
            return Some(
                row.child(
                    self.button("workspace-record", label).on_click(
                        cx.listener(move |s, _, w, cx| s.arm_capture(&path, false, w, cx)),
                    ),
                ),
            );
        }
        (can_plan || !app.captures.is_empty()).then_some(row)
    }

    pub(super) fn arm_capture(
        &mut self,
        path: &str,
        planned: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(app) = self.plugin_ui.provider.running.as_ref() else {
            return;
        };
        let Some(frame) = self.runtime.frame.as_ref().filter(|f| idle(f)) else {
            return;
        };
        let Some(session) = self.plugin_binding(UiScope::Session) else {
            return;
        };
        let Some(project) = session.project.clone() else {
            return;
        };
        let Some(node) = self.node.clone().filter(crate::data::Node::is_local) else {
            return;
        };
        let target = Target {
            planned,
            session,
            nav: self.navigation_revision,
            generation: frame.projection.generation,
            revision: self.desktop_plugins.archives.revision,
            started: app.started,
            node,
            project,
            root: app.root.clone(),
            path: path.to_owned(),
            plugin: app.surface.key.plugin.clone(),
            digest: app.digest.clone(),
        };
        let (generation, cursor) = (frame.projection.generation, frame.projection.cursor);
        let tickets: Vec<_> = app.captures.iter().map(|c| c.ticket).collect();
        let Some(request) = CapturePrompt::start(self) else {
            return;
        };
        let current = move |s: &Shell, w: &Window, t: &Target| {
            request.current(s)
                && t.ready(s, w)
                && s.runtime.frame.as_ref().is_some_and(|f| {
                    idle(f)
                        && f.projection.generation == generation
                        && f.projection.cursor == cursor
                        && t.session.session.as_deref() == Some(&f.session_id)
                })
                && s.plugin_ui.provider.running.as_ref().is_some_and(|a| {
                    a.captures
                        .iter()
                        .map(|c| c.ticket)
                        .eq(tickets.iter().copied())
                        && can_add(&a.captures, &t.path)
                        && a.resume.is_some()
                        && a.review.is_none()
                        && (t.planned || a.active_file.as_ref() == Some(&t.path))
                })
        };
        if !current(self, window, &target) {
            return;
        }
        let handle = window.window_handle();
        let answer = CapturePrompt::confirm(self, path, planned, window, cx);
        let pool = cx.background_executor().clone();
        cx.spawn_in(window, async move |shell, cx| {
            if !answer.await
                || !matches!(
                    cx.update(|w, cx| shell.update(cx, |s, _| current(s, w, &target))),
                    Ok(Ok(true))
                )
            {
                return;
            }
            if !planned {
                let Ok(Ok(Some(rx))) = cx.update(|w, cx| {
                    shell.update(cx, |s, _| {
                        if !current(s, w, &target) {
                            return None;
                        }
                        Some(
                            s.plugin_ui
                                .provider
                                .running
                                .as_ref()?
                                .view
                                .read(Request::Snapshot),
                        )
                    })
                }) else {
                    return;
                };
                let live = bridge::receive(rx, &pool).await;
                if !live
                    .as_deref()
                    .is_some_and(|v| bridge::confirms_file(v, &target.path))
                {
                    return;
                }
            }
            let guard = target.clone();
            let grant = pool
                .spawn(async move {
                    if planned {
                        let auth = guard.authorize()?;
                        guard.missing_leaf().then_some(auth)
                    } else {
                        guard.admit()
                    }
                })
                .await;
            if !matches!(
                cx.update(|w, cx| shell.update(cx, |s, _| current(s, w, &target))),
                Ok(Ok(true))
            ) {
                return;
            }
            let before = if planned && grant.is_some() {
                Some(String::new())
            } else if grant.is_some() {
                target.read().await.filter(|v| bounded(v))
            } else {
                None
            };
            drop(grant);
            let _ = cx.update(|w, cx| {
                shell.update(cx, |s, cx| {
                    if !current(s, w, &target) {
                        return;
                    }
                    let Some(before) = before else {
                        s.review_warning(cx);
                        return;
                    };
                    if let Some(app) = s.plugin_ui.provider.running.as_mut() {
                        app.conflict = None;
                        app.captures.push(Capture {
                            peers: Default::default(),
                            target,
                            handle,
                            ticket: Uuid::new_v4(),
                            before,
                            after: None,
                            trace: Trace {
                                generation,
                                ..Default::default()
                            },
                        });
                        cx.notify();
                    }
                })
            });
        })
        .detach();
    }

    pub(in crate::shell::desktop_plugins::ui::provider) fn observe_capture(
        &mut self,
        index: usize,
        frame: &SessionFrame,
        cx: &mut Context<Self>,
    ) {
        let Some(app) = self
            .plugin_ui
            .provider
            .running
            .as_ref()
            .filter(|a| !a.captures.is_empty())
        else {
            return;
        };
        let valid = self.session == Some(index)
            && self.provider_selected()
            && app.captures.iter().all(|c| {
                c.target.current(self)
                    && c.target.session.session.as_deref() == Some(&frame.session_id)
            });
        let Some(app) = self.plugin_ui.provider.running.as_mut() else {
            return;
        };
        let count = app.captures.len();
        let mut reads = Vec::new();
        app.captures.retain_mut(|c| {
            if !valid {
                return false;
            }
            let read = c.trace.observe(
                &frame.event,
                frame.tool_call_id.as_deref(),
                &frame.projection,
                frame.access.is_some(),
                &c.target.path,
                &format!("{}/{}", c.target.root, c.target.path),
            );
            if read == Some(true) {
                if c.target.planned && !c.trace.planned_chain() {
                    return false;
                }
                reads.push((c.target.clone(), c.handle, c.ticket));
            }
            read.is_some()
        });
        if count != app.captures.len()
            || !reads.is_empty()
            || matches!(frame.event.as_str(), "agent_start" | "agent_settled")
        {
            cx.notify();
        }
        for (target, handle, ticket) in reads {
            Self::read_capture(target, handle, ticket, cx);
        }
    }

    fn read_capture(target: Target, handle: AnyWindowHandle, ticket: Uuid, cx: &mut Context<Self>) {
        let pool = cx.background_executor().clone();
        cx.spawn(async move |shell, cx| {
            let owner = target.clone();
            let grant = pool.spawn(async move { owner.admit() }).await;
            let current = |s: &Shell, w: &Window| {
                target.ready(s, w)
                    && s.plugin_panel_visible(UiSlot::InspectorTabs, w)
                    && s.plugin_ui.provider.running.as_ref().is_some_and(|a| {
                        a.captures.iter().any(|c| {
                            c.ticket == ticket
                                && c.trace.phase == Phase::Reading
                                && !c.peers.pending()
                        })
                    })
            };
            let allowed = handle.update(cx, |_, w, cx| shell.update(cx, |s, _| current(s, w)));
            let after = if matches!(allowed, Ok(Ok(true))) && grant.is_some() {
                target.read().await.filter(|v| bounded(v))
            } else {
                None
            };
            drop(grant);
            let _ = handle.update(cx, |_, w, cx| {
                shell.update(cx, |s, cx| {
                    let valid = current(s, w);
                    let Some(app) = s.plugin_ui.provider.running.as_mut() else {
                        return;
                    };
                    let Some(c) = app.captures.iter_mut().find(|c| c.ticket == ticket) else {
                        return;
                    };
                    if valid && after.is_some() {
                        c.after = after;
                        c.trace.phase = Phase::Complete;
                    } else {
                        app.captures.retain(|c| c.ticket != ticket);
                    }
                    cx.notify();
                })
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use work_core::{MessageBlock, ToolStatus};
    const FILE: &str = "demo.txt";
    const ABS: &str = "/project/demo.txt";
    #[test]
    fn add_only_distinct_safe_paths_to_a_waiting_turn() {
        let names: Vec<_> = (0..MAX_CAPTURE_FILES)
            .map(|i| format!("src/f{i}.rs"))
            .collect();
        let files = |count| {
            names
                .iter()
                .take(count)
                .map(|p| (p.as_str(), &Phase::Armed, false))
        };
        assert!(accepts_file(files(MAX_CAPTURE_FILES - 1), "extra.rs"));
        assert!(!accepts_file(files(MAX_CAPTURE_FILES), "extra.rs"));
        for path in [
            "src/f0.rs",
            ".env",
            "src/.git/config",
            "../outside",
            "a\u{202e}txt",
        ] {
            assert!(!accepts_file(files(1), path));
        }
        for phase in [
            Phase::Running,
            Phase::AwaitingAccess,
            Phase::Reading,
            Phase::Complete,
        ] {
            assert!(!accepts_file(
                [("file", &phase, false)].into_iter(),
                "other"
            ));
        }
        assert!(!accepts_file(
            [("file", &Phase::Armed, true)].into_iter(),
            "other"
        ));
    }

    fn step(trace: &mut Trace, run: &mut RunProjection, event: &str, access: bool) -> Option<bool> {
        run.cursor = Some(run.cursor.unwrap_or(0) + 1);
        trace.observe(event, Some("call"), run, access, FILE, ABS)
    }
    fn edited(path: &str) -> (Trace, RunProjection) {
        let mut run = RunProjection::new("turn");
        let mut trace = Trace::default();
        assert_eq!(step(&mut trace, &mut run, "agent_start", true), Some(false));
        for (event, status) in [
            ("tool_execution_start", ToolStatus::Running),
            ("tool_execution_end", ToolStatus::Completed),
        ] {
            run.blocks = vec![MessageBlock::ToolCall {
                id: "call".into(),
                name: "edit".into(),
                arguments: serde_json::json!({"path":path}).to_string(),
                output: String::new(),
                status,
            }];
            assert_eq!(step(&mut trace, &mut run, event, true), Some(false));
        }
        run.phase = RunPhase::Settled(SettlementOutcome::Completed);
        (trace, run)
    }
    #[test]
    fn planned_path_accepts_one_write_only() {
        let mut run = RunProjection::new("turn");
        let mut trace = Trace::default();
        assert_eq!(step(&mut trace, &mut run, "agent_start", true), Some(false));
        for id in ["first", "next"] {
            for (event, status) in [
                ("tool_execution_start", ToolStatus::Running),
                ("tool_execution_end", ToolStatus::Completed),
            ] {
                run.cursor = Some(run.cursor.unwrap() + 1);
                run.blocks = vec![MessageBlock::ToolCall {
                    id: id.into(),
                    name: "write".into(),
                    arguments: serde_json::json!({"path":FILE,"content":"x"}).to_string(),
                    output: String::new(),
                    status,
                }];
                assert_eq!(
                    trace.observe(event, Some(id), &run, true, FILE, ABS),
                    Some(false)
                );
            }
            assert_eq!(trace.planned_chain(), id == "first");
        }
    }
    #[test]
    fn planned_chain_requires_ordered_successful_edits_after_creation() {
        for mode in [
            "serial",
            "overlap",
            "failure",
            "cancelled",
            "pending",
            "edit-first",
        ] {
            let mut run = RunProjection::new("turn");
            let mut trace = Trace::default();
            step(&mut trace, &mut run, "agent_start", true).unwrap();
            let mut event = |id: &str, name: &str, status: ToolStatus| {
                let kind = if status == ToolStatus::Running {
                    "tool_execution_start"
                } else {
                    "tool_execution_end"
                };
                run.cursor = Some(run.cursor.unwrap() + 1);
                run.blocks = vec![MessageBlock::ToolCall {
                    id: id.into(),
                    name: name.into(),
                    arguments: serde_json::json!({"path":FILE}).to_string(),
                    output: String::new(),
                    status,
                }];
                trace
                    .observe(kind, Some(id), &run, true, FILE, ABS)
                    .unwrap();
            };
            let first = if mode == "edit-first" {
                "edit"
            } else {
                "write"
            };
            event("one", first, ToolStatus::Running);
            if mode == "overlap" {
                event("two", "edit", ToolStatus::Running);
            }
            event("one", first, ToolStatus::Completed);
            if mode != "overlap" {
                event("two", "edit", ToolStatus::Running);
            }
            match mode {
                "failure" => event("two", "edit", ToolStatus::Failed),
                "cancelled" => event("two", "edit", ToolStatus::Cancelled),
                "pending" => (),
                _ => event("two", "edit", ToolStatus::Completed),
            }
            assert_eq!(trace.planned_chain(), mode == "serial", "{mode}");
        }
    }
    #[test]
    fn settlement_requires_a_fresh_access_frame_before_the_second_read() {
        for path in [FILE, ABS] {
            let (mut trace, mut run) = edited(path);
            assert_eq!(trace.ids, ["call"]);
            assert!(!trace.planned_chain());
            assert_eq!(
                step(&mut trace, &mut run, "agent_settled", false),
                Some(false)
            );
            assert_eq!(trace.phase, Phase::AwaitingAccess);
            assert_eq!(step(&mut trace, &mut run, "access", true), Some(true));
            assert_eq!(step(&mut trace, &mut run, "access", true), Some(false));
            assert_eq!(step(&mut trace, &mut run, "agent_start", true), None);
        }
    }
    #[test]
    fn other_checkout_unpaired_failure_and_stale_generation_are_rejected() {
        let (mut trace, mut run) = edited("/other/demo.txt");
        assert!(trace.ids.is_empty());
        assert_eq!(step(&mut trace, &mut run, "agent_settled", false), None);
        for event in [
            "connection_offline",
            "resync_required",
            "agent_start",
            "access",
        ] {
            let (mut trace, mut run) = edited(FILE);
            assert_eq!(
                step(&mut trace, &mut run, "agent_settled", false),
                Some(false)
            );
            assert_eq!(step(&mut trace, &mut run, event, false), None);
        }
        let (mut trace, mut run) = edited(FILE);
        run.phase = RunPhase::Settled(SettlementOutcome::Failed);
        assert_eq!(step(&mut trace, &mut run, "agent_settled", false), None);
        let (mut trace, mut run) = edited(FILE);
        run.generation += 1;
        assert_eq!(step(&mut trace, &mut run, "agent_settled", false), None);
        assert_eq!(
            step(
                &mut Trace::default(),
                &mut RunProjection::new("other"),
                "tool_execution_end",
                true
            ),
            None
        );
    }
    #[test]
    fn only_a_verified_empty_original_can_be_restored_to_zero_bytes() {
        let added = "--- demo.txt\n+++ demo.txt\n@@ -0,0 +1 @@\n+content\n".to_owned();
        let next = "--- demo.txt\n+++ demo.txt\n@@ -1 +1 @@\n-content\n+final\n".to_owned();
        let patches = [added, next];
        let disk = "final\n";
        let plan = checked_plan(FILE, "", disk, disk, &patches).unwrap();
        assert_eq!(plan.len(), 1);
        assert_eq!(plan.render(None, true), "");
        assert_eq!(plan.render(None, false), disk);
        assert!(checked_plan(FILE, "old", disk, disk, &patches).is_none());
        assert!(checked_plan(FILE, "", disk, "external", &patches).is_none());
        assert!(checked_plan(FILE, "", disk, disk, &patches[1..]).is_none());
        assert!(checked_plan("other", "", disk, disk, &patches).is_none());
    }

    #[test]
    fn reject_edits_outside_patch_even_if_the_visible_hunk_matches() {
        let patch = ["--- demo.txt\n+++ demo.txt\n@@ -1 +1 @@\n-old\n+new\n".to_owned()];
        let before = "old\nunchanged\n";
        let after = "new\nunchanged\n";
        let outside = "new\nexternal edit\n";
        assert!(checked_plan(FILE, before, after, after, &patch).is_some());
        assert!(Plan::build(FILE, outside, &patch, None).is_some());
        assert!(checked_plan(FILE, before, outside, outside, &patch).is_none());
        assert!(checked_plan(FILE, before, after, outside, &patch).is_none());
        assert!(checked_plan(FILE, before, after, after, &[]).is_none());
        assert!(bounded(&"a".repeat(256 * 1024)));
        assert!(!bounded(&"a".repeat(256 * 1024 + 1)));
        assert!(!bounded("x\0y"));
        assert!(!bounded(&"\n".repeat(32769)));
    }
}

#[cfg(all(test, feature = "ui-tests"))]
#[test]
#[ignore = "run via tests/e2e/workspace-snapshots.py with a local provider and temporary project"]
fn live_turn_snapshot() {
    use crate::data::{Creation, Node, Prompt};
    let base = std::env::current_dir().unwrap();
    assert_eq!(
        base,
        std::path::PathBuf::from(std::env::var_os("WORKSPACE_SNAPSHOT_FIXTURE").unwrap())
    );
    let (snapshot, node) = Node::project_worker_fixture();
    let project = snapshot.projects[0].id.clone();
    let path = "README.md";
    let absolute = base.join("worker-project").join(path);
    let multi = std::env::var_os("WORKSPACE_MULTI_FIXTURE").is_some();
    let planned = std::env::var_os("WORKSPACE_PLANNED_FIXTURE").is_some();
    let amended = std::env::var_os("WORKSPACE_AMEND_FIXTURE").is_some();
    let second_original = if planned || std::env::var_os("WORKSPACE_EMPTY_FIXTURE").is_some() {
        ""
    } else {
        "second original\n"
    };
    let other = "second.txt";
    let extra = base.join("worker-project").join(other);
    if planned {
        assert!(super::planned::absent(
            extra.parent().unwrap().to_str().unwrap(),
            other
        ));
    } else if multi {
        std::fs::write(&extra, second_original).unwrap();
    }
    let runtime = node.provider_request_runtime();
    runtime.block_on(async {
        let session = match node
            .create_session(project, None, false, "rpi".into())
            .await
            .unwrap()
        {
            Creation::Created(s) => s,
            Creation::ReadFailed { error, .. } | Creation::WriteFailed(error) => panic!("{error}"),
        };
        let (mut stream, watch) = node.watch(session.id.clone(), None);
        let first = stream.recv().await.unwrap().unwrap();
        assert!(idle(&first));
        let mut trace = Trace {
            generation: first.projection.generation,
            ..Default::default()
        };
        let mut second = Trace {
            generation: first.projection.generation,
            ..Default::default()
        };
        let mut extra_location = None;
        let mut navigation = follow::Calls::default();
        let mut location = None;
        let read = || {
            node.read_project(
                session.project_id.clone(),
                super::Route::Source(path.into()),
            )
        };
        let super::Contents::Source(file) = read().await.unwrap().unwrap() else {
            panic!()
        };
        let before = file.content;
        assert_eq!(before, "fixture");
        let read_second = || {
            node.read_project(
                session.project_id.clone(),
                super::Route::Source(other.into()),
            )
        };
        if multi && !planned {
            let super::Contents::Source(file) = read_second().await.unwrap().unwrap() else {
                panic!()
            };
            assert_eq!(file.content, second_original);
        }
        node.prompt(
            session.id.clone(),
            Prompt::Text("workspace-file-test".into()),
        )
        .await
        .unwrap()
        .unwrap()
        .response
        .unwrap();
        let history = loop {
            let f = tokio::time::timeout(std::time::Duration::from_secs(15), stream.recv())
                .await
                .unwrap()
                .unwrap()
                .unwrap();
            assert_eq!(f.session_id, session.id);
            let id = f.tool_call_id.as_deref();
            let event = &f.event;
            if let Some(target) = navigation.observe(event, id, &f.projection) {
                if multi && target.path == other {
                    let previous = extra_location.replace(target);
                    assert_eq!(
                        previous.is_some(),
                        amended && id == Some("workspace-amend-call")
                    );
                } else {
                    assert!(location.replace(target).is_none());
                }
            }
            let read = trace.observe(
                event,
                id,
                &f.projection,
                f.access.is_some(),
                path,
                absolute.to_str().unwrap(),
            );
            assert!(
                read.is_some(),
                "Unexpected frame {event} in {:?}",
                trace.phase
            );
            if multi {
                let extra_read = second.observe(
                    event,
                    id,
                    &f.projection,
                    f.access.is_some(),
                    other,
                    extra.to_str().unwrap(),
                );
                assert_eq!(
                    extra_read, read,
                    "both file reads must wait for refreshed access"
                );
            }
            if read == Some(true) {
                break f.history;
            }
        };
        let super::Contents::Source(file) = read().await.unwrap().unwrap() else {
            panic!()
        };
        let after = file.content;
        assert_eq!(after, "fixture changed\n");
        assert_eq!(location.unwrap().path, path);
        assert_eq!(trace.ids, ["workspace-file-call"]);
        let receipt = history
            .iter()
            .find(|msg| msg["role"] == "toolResult" && msg["toolCallId"] == trace.ids[0])
            .unwrap();
        let patch = receipt["details"]["patch"]
            .as_str()
            .expect("runtime did not return a patch");
        let plan = checked_plan(path, &before, &after, &after, &[patch.into()])
            .expect("patch and snapshots must match");
        assert_eq!(plan.render(None, true), before);
        if multi {
            if amended {
                assert_eq!(
                    second.ids,
                    ["workspace-second-call", "workspace-amend-call"]
                );
            } else {
                assert_eq!(second.ids, ["workspace-second-call"]);
            }
            assert!(second.planned_chain());
            assert_eq!(extra_location.unwrap().path, other);
            let super::Contents::Source(file) = read_second().await.unwrap().unwrap() else {
                panic!()
            };
            assert_eq!(
                file.content,
                if amended {
                    "second revised\n"
                } else {
                    "second changed\n"
                }
            );
            let receipt = history
                .iter()
                .find(|m| m["role"] == "toolResult" && m["toolCallId"] == second.ids[0])
                .unwrap();
            let other_patch = receipt["details"]["patch"].as_str().unwrap();
            let compare = |change: &str| {
                checked_plan(
                    other,
                    second_original,
                    &file.content,
                    &file.content,
                    &[change.into()],
                )
            };
            assert!(compare(patch).is_none());
            if amended {
                assert!(compare(other_patch).is_none());
                let last = history
                    .iter()
                    .find(|m| m["role"] == "toolResult" && m["toolCallId"] == second.ids[1])
                    .unwrap();
                let edit = last["details"]["patch"].as_str().unwrap();
                assert!(compare(edit).is_none());
                let changes = [other_patch.into(), edit.into()];
                let plan = checked_plan(
                    other,
                    second_original,
                    &file.content,
                    &file.content,
                    &changes,
                )
                .unwrap();
                assert_eq!(plan.len(), 1);
                assert_eq!(plan.render(None, true), second_original);
                assert_eq!(plan.render(None, false), file.content);
                let reversed = [edit.into(), other_patch.into()];
                assert!(
                    checked_plan(
                        other,
                        second_original,
                        &file.content,
                        &file.content,
                        &reversed
                    )
                    .is_none()
                );
            } else {
                assert_eq!(
                    compare(other_patch).unwrap().render(None, true),
                    second_original
                );
            }
        }
        super::peers::Watch::check_live(
            &node,
            &session.project_id,
            &session.id,
            absolute.parent().unwrap().to_str().unwrap(),
        )
        .await;
        let super::Contents::Source(file) = read().await.unwrap().unwrap() else {
            panic!()
        };
        assert_eq!(file.content, "peer changed\n");
        assert!(checked_plan(path, &before, &after, &file.content, &[patch.into()]).is_none());
        watch.abort();
        node.resource_client().shutdown().await;
    });
}
