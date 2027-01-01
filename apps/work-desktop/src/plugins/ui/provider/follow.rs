//! Opt-in, session-bound navigation. No history, tool arguments or output leave the host.
use super::{Binding, Context, READY, Shell, Store, UiScope, UiSlot, Window, bridge};
use crate::{data::SessionFrame, shell::tool_files::FileLocation};
use gpui::AnyWindowHandle;
use std::{collections::HashMap, path::Path, time::Duration};
use work_core::{ConnectionState, MessageBlock, RunProjection, ToolStatus};
use work_plugin_api::WORKSPACE_FOLLOW;
use work_viewmodel::{conversation::tool_display, diff_view};

#[derive(Default)]
pub(super) struct Calls {
    cursor: Option<u64>,
    // None marks a duplicate or an already completed call until the turn ends.
    started: HashMap<String, Option<(String, String)>>,
}

impl Calls {
    pub(super) fn running(&self) -> usize {
        self.started
            .values()
            .filter(|entry| entry.is_some())
            .count()
    }
    pub(super) fn observe(
        &mut self,
        event: &str,
        id: Option<&str>,
        run: &RunProjection,
    ) -> Option<FileLocation> {
        self.observe_file(event, id, run, |_| true)
    }
    pub(super) fn observe_file(
        &mut self,
        event: &str,
        id: Option<&str>,
        run: &RunProjection,
        include: impl FnOnce(&str) -> bool,
    ) -> Option<FileLocation> {
        if let Some(cursor) = run.cursor {
            if self.cursor.is_some_and(|seen| cursor <= seen) {
                return None;
            }
            self.cursor = Some(cursor);
        }
        if matches!(event, "agent_start" | "agent_settled") {
            self.started.clear();
            return None;
        }
        if !matches!(event, "tool_execution_start" | "tool_execution_end") {
            return None;
        }
        let id = id.filter(|v| !v.is_empty() && v.len() <= 256)?;
        let prior = self.started.get_mut(id).and_then(Option::take);
        let mut found = run.blocks.iter().rev().filter(|b| b.id() == id);
        let MessageBlock::ToolCall {
            name,
            arguments,
            status,
            output,
            ..
        } = found.next()?
        else {
            return None;
        };
        if found.next().is_some()
            || arguments.len() > 1024 * 1024
            || name.len() > 64
            || !(tool_display::is_write(name) || tool_display::is_edit(name))
        {
            return None;
        }
        let args: serde_json::Value = serde_json::from_str(arguments).ok()?;
        if ["path", "filePath", "file_path", "file"]
            .iter()
            .filter(|k| args.get(**k).is_some())
            .count()
            != 1
        {
            return None;
        }
        let location = FileLocation {
            path: FileLocation::from_arguments(&args)?,
            line: None,
        };
        if location.path.len() > 4096 || location.path.starts_with('@') || !include(&location.path)
        {
            return None;
        }
        match (event, status) {
            ("tool_execution_start", ToolStatus::Running)
                if self.started.len() < 256 && !self.started.contains_key(id) =>
            {
                self.started
                    .insert(id.to_owned(), Some((name.clone(), location.path)));
                None
            }
            ("tool_execution_end", ToolStatus::Completed) => {
                let (tool, path) = prior?;
                if tool != *name || path != location.path {
                    return None;
                }
                Some(FileLocation {
                    path,
                    line: changed_line(output, &location.path),
                })
            }
            _ => None,
        }
    }
}

fn changed_line(output: &str, path: &str) -> Option<u32> {
    if output.len() > crate::shell::tool_preview::MAX_PATCH_BYTES
        || !(output.starts_with("diff --git ") || output.starts_with("--- "))
        || output
            .lines()
            .take(crate::shell::tool_preview::MAX_PATCH_ROWS + 1)
            .count()
            > crate::shell::tool_preview::MAX_PATCH_ROWS
    {
        return None;
    }
    let mut names = output.lines().filter_map(|line| line.strip_prefix("+++ "));
    let file = names.next()?;
    if names.next().is_some() || (file != path && file.strip_prefix("b/") != Some(path)) {
        return None;
    }
    let diff = diff_view::present(output, "");
    diff.line_counts()?;
    diff.rows
        .iter()
        .find(|r| r.line.kind == "add")?
        .new_number
        .filter(|line| *line > 0)
}

pub(super) fn ordinary_file(root: &Path, path: &str) -> bool {
    if path.contains([
        '\u{202a}', '\u{202b}', '\u{202c}', '\u{202d}', '\u{202e}', '\u{2066}', '\u{2067}',
        '\u{2068}', '\u{2069}',
    ]) || !bridge::safe_path(path)
        || path.split('/').any(|s| s.starts_with('.'))
    {
        return false;
    }
    let Ok(root) = root.canonicalize() else {
        return false;
    };
    let file = root.join(path);
    file.canonicalize().is_ok_and(|p| p == file && p.is_file())
}

#[derive(PartialEq, Eq)]
struct Scope {
    binding: Binding,
    nav: u64,
    revision: u64,
}

impl Scope {
    fn capture(shell: &Shell) -> Option<Self> {
        let binding = shell.plugin_binding(UiScope::Session)?;
        let session = shell.snapshot.sessions.get(shell.session?)?;
        if !session.visible() || session.project_removed || !shell.node.as_ref()?.is_local() {
            return None;
        }
        Some(Self {
            binding,
            nav: shell.navigation_revision,
            revision: shell.desktop_plugins.archives.revision,
        })
    }
}

pub(super) struct Follow {
    scope: Scope,
    generation: u64,
    window: AnyWindowHandle,
    calls: Calls,
    latest: Option<uuid::Uuid>,
}
impl Follow {
    pub(super) fn running(&self) -> usize {
        self.calls.running()
    }
    pub(super) fn current(&self, shell: &Shell) -> bool {
        Scope::capture(shell).as_ref() == Some(&self.scope)
            && shell.provider_selected()
            && shell.window_active
    }
}

impl Shell {
    pub(super) fn toggle_workspace_follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .plugin_ui
            .provider
            .running
            .as_mut()
            .and_then(|app| app.follow.take())
            .is_some()
        {
            cx.notify();
            return;
        }
        let Some(scope) = Scope::capture(self) else {
            self.show_workbench_notice(
                self.tr(
                    "请先选择当前项目的会话。",
                    "Select a conversation in this project first.",
                ),
                Duration::from_secs(3),
                cx,
            );
            return;
        };
        let Some(frame) = self.runtime.frame.as_ref() else {
            return;
        };
        if scope.binding.session.as_deref() != Some(frame.session_id.as_str())
            || frame.projection.connection != ConnectionState::Online
            || !self.provider_selected()
            || !self.plugin_panel_visible(UiSlot::InspectorTabs, window)
        {
            return;
        }
        let Some(app) = self.plugin_ui.provider.running.as_mut() else {
            return;
        };
        if !app.can_follow || app.review.is_some() || app.last_state < READY {
            return;
        }
        app.follow = Some(Follow {
            scope,
            generation: frame.projection.generation,
            window: window.window_handle(),
            calls: Calls {
                cursor: frame.projection.cursor,
                ..Default::default()
            },
            latest: None,
        });
        cx.notify();
    }

    pub(in crate::shell) fn observe_workspace_edit(
        &mut self,
        index: usize,
        frame: &SessionFrame,
        cx: &mut Context<Self>,
    ) {
        self.observe_peer_writes(index, frame, cx);
        self.observe_capture(index, frame, cx);
        let Some(follow) = self
            .plugin_ui
            .provider
            .running
            .as_ref()
            .and_then(|a| a.follow.as_ref())
        else {
            return;
        };
        if self.session != Some(index)
            || !follow.current(self)
            || follow.scope.binding.session.as_deref() != Some(&frame.session_id)
            || frame.projection.generation != follow.generation
            || frame.projection.connection != ConnectionState::Online
            || matches!(
                frame.event.as_str(),
                "" | "connection_online"
                    | "resync_required"
                    | "connection_reconnecting"
                    | "connection_offline"
            )
        {
            if let Some(app) = self.plugin_ui.provider.running.as_mut() {
                app.follow = None;
            }
            cx.notify();
            return;
        }
        let Some(app) = self.plugin_ui.provider.running.as_mut() else {
            return;
        };
        let Some(follow) = app.follow.as_mut() else {
            return;
        };
        if frame.event == "agent_start" {
            follow.latest = None;
        }
        let running = follow.calls.running();
        let changed = follow.calls.observe(
            &frame.event,
            frame.tool_call_id.as_deref(),
            &frame.projection,
        );
        if running != follow.calls.running() {
            cx.notify();
        }
        let Some(location) = changed else { return };
        follow.latest = None;
        if app.last_state != READY {
            return;
        }
        let Some(path) = self.tool_plugin_path(&location) else {
            return;
        };
        let Some(app) = self.plugin_ui.provider.running.as_mut() else {
            return;
        };
        let Some(follow) = app.follow.as_mut() else {
            return;
        };
        let ticket = uuid::Uuid::new_v4();
        follow.latest = Some(ticket);
        let (handle, revision) = (follow.window, follow.scope.revision);
        let (id, digest, root) = (
            app.surface.key.plugin.clone(),
            app.digest.clone(),
            app.root.clone(),
        );
        let pool = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            let check = path.clone();
            let admission = pool.spawn(async move {
                let grant = Store::admit_inspector_call(revision, &id, &digest, WORKSPACE_FOLLOW).ok()?;
                ordinary_file(Path::new(&root), &check).then_some(grant)
            }).await;
            let Some(_grant) = admission else { return };
            let _ = handle.update(cx, |_, window, cx| {
                let _ = this.update(cx, |s, _| {
                    let Some(app) = s.plugin_ui.provider.running.as_ref() else { return };
                    let Some(follow) = app.follow.as_ref() else { return };
                    if follow.latest != Some(ticket)
                        || !follow.current(s)
                        || !s.plugin_panel_visible(UiSlot::InspectorTabs, window)
                        || s.provider_root(&app.surface) != Some(&app.root)
                        || !s.provider_granted(&app.surface, &app.digest)
                        || app.view.state() != READY
                        || s.retained_edits().any(|(e, _)| e.id.path == path && Some(&e.id.project) == app.surface.binding.project.as_ref())
                    {
                        return;
                    }
                    app.view.event(serde_json::json!({"kind":"file", "follow":true, "path":path, "line":location.line}));
                });
            });
        }).detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const PATCH: &str =
        "--- a/test.rs\n+++ b/test.rs\n@@ -12,2 +12,3 @@\n keep\n-old\n+new\n+more\n";
    fn event(seq: u64, name: &str, args: &str, status: ToolStatus) -> RunProjection {
        let mut run = RunProjection::new("session");
        run.cursor = Some(seq);
        run.blocks.push(MessageBlock::ToolCall {
            id: "call".into(),
            name: name.into(),
            arguments: args.into(),
            output: PATCH.into(),
            status,
        });
        run
    }
    #[test]
    fn only_a_witnessed_success_yields_a_location_once() {
        let args = r#"{"path":"test.rs","oldText":"not shared"}"#;
        let mut calls = Calls::default();
        let start = event(1, "functions.edit", args, ToolStatus::Running);
        let done = event(2, "functions.edit", args, ToolStatus::Completed);
        let id = Some("call");
        assert!(calls.observe("tool_execution_start", id, &start).is_none());
        assert_eq!(calls.running(), 1);
        let file = calls.observe("tool_execution_end", id, &done).unwrap();
        assert_eq!(file.path, "test.rs");
        assert_eq!(file.line, Some(13));
        assert_eq!(calls.running(), 0);
        assert!(calls.observe("tool_execution_end", id, &done).is_none());
        assert!(calls.observe("tool_execution_start", id, &start).is_none());
        assert!(
            calls
                .observe(
                    "tool_execution_end",
                    id,
                    &event(3, "functions.edit", args, ToolStatus::Completed)
                )
                .is_none()
        );
        assert_eq!(changed_line(PATCH, "different.rs"), None);
        assert_eq!(changed_line(&PATCH.repeat(2), "test.rs"), None);
        assert_eq!(changed_line("success", "test.rs"), None);
    }
    #[test]
    fn no_unobserved_failed_or_ambiguous_writes() {
        let args = r#"{"path":"test.rs"}"#;
        let id = Some("call");
        for (tool, end, args2, status) in [
            ("write", "edit", args, ToolStatus::Completed),
            ("edit", "edit", r#"{"path":"other"}"#, ToolStatus::Completed),
            (
                "edit",
                "edit",
                r#"{"path":"test.rs","file":"other"}"#,
                ToolStatus::Completed,
            ),
            ("read", "read", args, ToolStatus::Completed),
            ("apply_patch", "apply_patch", args, ToolStatus::Completed),
            ("write", "write", args, ToolStatus::Failed),
            ("write", "write", args, ToolStatus::Cancelled),
        ] {
            let mut calls = Calls::default();
            calls.observe(
                "tool_execution_start",
                id,
                &event(1, tool, args, ToolStatus::Running),
            );
            assert!(
                calls
                    .observe("tool_execution_end", id, &event(2, end, args2, status))
                    .is_none()
            );
        }
        for event_name in ["agent_start", "agent_settled", "tool_execution_start"] {
            let mut calls = Calls::default();
            let finish = event(3, "write", args, ToolStatus::Completed);
            assert!(
                Calls::default()
                    .observe("tool_execution_end", id, &finish)
                    .is_none()
            );
            calls.observe(
                "tool_execution_start",
                id,
                &event(1, "write", args, ToolStatus::Running),
            );
            calls.observe(
                event_name,
                id,
                &event(2, "write", args, ToolStatus::Running),
            );
            assert!(calls.observe("tool_execution_end", id, &finish).is_none());
        }
    }
    #[test]
    fn a_follow_binding_cannot_cross_navigation_or_grant_revisions() {
        let make = |node: &str, project: &str, session: &str, nav, revision| Scope {
            binding: Binding {
                node: node.to_string(),
                project: Some(project.to_owned()),
                session: Some(session.to_owned()),
                scope: UiScope::Session,
            },
            nav,
            revision,
        };
        let start = make("n", "p", "s", 1, 1);
        for other in [
            make("other", "p", "s", 1, 1),
            make("n", "q", "s", 1, 1),
            make("n", "p", "other", 1, 1),
            make("n", "p", "s", 2, 1),
            make("n", "p", "s", 1, 2),
        ] {
            assert!(start != other);
        }
    }
    #[test]
    fn navigation_rejects_hidden_linked_missing_and_outside_files() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("demo");
        std::fs::create_dir(&root).unwrap();
        for name in ["ok.rs", ".hidden", "../outside", "a\u{202e}rs"] {
            std::fs::write(root.join(name), "demo").unwrap();
        }
        std::os::unix::fs::symlink(root.join("ok.rs"), root.join("link")).unwrap();
        assert!(ordinary_file(&root, "ok.rs"));
        for name in [
            "../outside",
            ".hidden",
            "link",
            "absent",
            "a\u{202e}rs",
            "/ok.rs",
        ] {
            assert!(!ordinary_file(&root, name));
        }
    }
}
