//! Project-bound contributions in the file and changes panes.

use gpui::{AnyElement, Context, div, prelude::*, px};

use super::{ActionTarget, Contents, Shell, Tab, UiSlot, plugin_relative_path};

pub(super) const SECTION_MAX_HEIGHT: f32 = 112.;

// Both history endpoints use git log %H (full SHA-1 or SHA-256 object ID).
pub(in crate::shell) fn plugin_commit_id(id: &str) -> Option<&str> {
    (matches!(id.len(), 40 | 64) && id.bytes().all(|byte| byte.is_ascii_hexdigit())).then_some(id)
}

impl Shell {
    pub(in crate::shell) fn project_outlet(
        &self,
        slot: UiSlot,
        key: Option<&str>,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        if !self.has_plugin_slot(slot) {
            return None;
        }
        self.file_plugin_scope()?;
        let outlet = self.plugin_outlet(slot, key, cx)?;
        Some(
            div()
                .min_w_0()
                .debug_selector(move || slot.wire_name().to_owned())
                .child(outlet)
                .into_any_element(),
        )
    }

    pub(in crate::shell) fn git_outlet_project(&self) -> Option<&str> {
        let scope = self.file_plugin_scope()?;
        match self.files.tab {
            Tab::Changes if self.files.changes.as_ref()?.is_repository => Some(&scope.project),
            Tab::Git if self.git_plugin_available() => Some(&scope.project),
            _ => None,
        }
    }

    // A project identifies the current worktree without exporting repository
    // roots, absolute checkout paths or upstream URLs.
    pub(super) fn git_project_outlet(
        &self,
        slot: UiSlot,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let project = self.git_outlet_project()?;
        let key = (plugin_relative_path(project) && !project.contains('/')).then_some(project);
        self.project_outlet(slot, key, cx)
    }

    pub(in crate::shell) fn git_overview_plugins(
        &self,
        branch: Option<&str>,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        self.git_outlet_project()?;
        let branch = branch
            .filter(|name| plugin_relative_path(name))
            .and_then(|name| self.project_outlet(UiSlot::GitBranchActions, Some(name), cx));
        let worktree = self.git_project_outlet(UiSlot::GitWorktreeActions, cx);
        match (branch, worktree) {
            (Some(branch), Some(worktree)) => Some(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .child(branch)
                    .child(worktree)
                    .into_any_element(),
            ),
            (branch, worktree) => branch.or(worktree),
        }
    }

    fn project_slot_target(&self, slot: UiSlot) -> Option<ActionTarget> {
        let scope = self.file_plugin_scope()?;
        match slot {
            UiSlot::GitReviewSections | UiSlot::GitCommitActions => {
                (matches!(self.files.tab, Tab::Changes | Tab::Git)
                    && self.files.changes.as_ref()?.is_repository)
                    .then_some(ActionTarget::Git)
            }
            UiSlot::EditorDiagnostics
            | UiSlot::EditorCodeActions
            | UiSlot::EditorPreviewProviders => {
                let id = self.active_document_id()?;
                if !matches!(self.files.tab, Tab::Files | Tab::Changes)
                    || id.project != scope.project
                    || !plugin_relative_path(&id.path)
                {
                    return None;
                }
                // A failed built-in read (e.g. binary data) must not hide alternate
                // previews. Providers receive the path only, never the buffer or error.
                let preview = slot == UiSlot::EditorPreviewProviders;
                let available = match &self.files.result {
                    Some(Ok(Contents::Source(file))) => {
                        file.path == id.path
                            && (preview || self.text_preview_mode(&id.path).is_none())
                    }
                    Some(Ok(Contents::Image(_)) | Err(_)) | None => preview,
                    _ => false,
                };
                available.then_some(ActionTarget::Editor { path: id.path })
            }
            _ => None,
        }
    }

    pub(super) fn project_plugin_slot(
        &self,
        slot: UiSlot,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        if !self.has_plugin_slot(slot) {
            return None;
        }
        let target = self.project_slot_target(slot)?;
        let title = match slot {
            UiSlot::EditorDiagnostics => self.tr("诊断", "Diagnostics"),
            UiSlot::EditorCodeActions => self.tr("快速修复", "Quick Fix"),
            UiSlot::EditorPreviewProviders => self.tr("自定义预览", "Custom Preview"),
            UiSlot::GitReviewSections => self.tr("变更审阅", "Change Review"),
            UiSlot::GitCommitActions => self.tr("提交操作", "Commit Actions"),
            _ => return None,
        };
        let section = matches!(slot, UiSlot::EditorDiagnostics | UiSlot::GitReviewSections);
        let content = if section {
            self.plugin_component_group(slot, target, cx)?
        } else {
            self.plugin_context_group(slot, target, cx)?
        };
        Some(
            div()
                .id(slot.wire_name())
                .debug_selector(move || slot.wire_name().into())
                .flex()
                .min_w_0()
                .px_2()
                .gap_1()
                .when(section, |group| {
                    group
                        .flex_col()
                        .py_1()
                        .max_h(px(SECTION_MAX_HEIGHT))
                        .overflow_y_scroll()
                })
                .when(!section, |group| group.items_center())
                .child(self.text(title, 11., self.palette.muted).flex_none())
                .child(content)
                .into_any_element(),
        )
    }

    pub(super) fn editor_plugin_actions(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let fixes = self.project_plugin_slot(UiSlot::EditorCodeActions, cx);
        let previews = self.project_plugin_slot(UiSlot::EditorPreviewProviders, cx);
        if fixes.is_none() && previews.is_none() {
            return None;
        }
        Some(
            div()
                .flex()
                .flex_none()
                .flex_wrap()
                .children(fixes)
                .children(previews)
                .into_any_element(),
        )
    }
}

#[cfg(test)]
#[test]
fn history_keys_require_full_git_object_ids() {
    for size in [40, 64] {
        let id = "a".repeat(size);
        assert_eq!(plugin_commit_id(&id), Some(id.as_str()));
    }
    assert!(plugin_commit_id("deadbeef").is_none());
    assert!(plugin_commit_id(&"/".repeat(40)).is_none());
}

#[cfg(all(test, feature = "ui-tests"))]
pub(super) mod tests {
    use super::*;
    use crate::{
        Workbench,
        data::{Node, Snapshot},
        shell::{desktop_plugins::Store, project_files::Route},
    };
    use serde_json::json;
    use work_client::{FileContent, GitStatus};
    use work_plugin_api::TAKE_UI_ACTION;

    const EDITOR: [UiSlot; 3] = [
        UiSlot::EditorDiagnostics,
        UiSlot::EditorCodeActions,
        UiSlot::EditorPreviewProviders,
    ];
    const GIT: [UiSlot; 2] = [UiSlot::GitReviewSections, UiSlot::GitCommitActions];

    fn catalog(grants: &[&str]) -> Store {
        catalog_with_outlets(grants, &[])
    }

    pub(in crate::shell::project_files) fn catalog_with_outlets(
        grants: &[&str],
        slots: &[UiSlot],
    ) -> Store {
        let mut contributions = vec![json!({"type":"ui", "id":"panel", "scope":"project",
            "slot":UiSlot::BottomPanels, "title":"Tools"})];
        for (slot, id) in EDITOR
            .into_iter()
            .chain(GIT)
            .zip(["issues", "fix", "preview", "review", "commit"])
        {
            contributions.push(
                json!({"type":"ui", "id":id, "slot":slot, "title":id, "scope":"project",
                "action":{"type":"runAction", "target":"panel"}}),
            );
        }
        for (index, slot) in slots.iter().enumerate() {
            contributions.push(json!({"type":"ui", "id":format!("tool-{index}"), "slot":slot,
                "title":"Tool", "scope":"project", "action":{"type":"openPanel", "target":"panel"}}));
        }
        Store(serde_json::from_value(json!({"revision":1,"records":[{
            "manifest":{"schemaVersion":2, "id":"project-kit", "name":"Tools", "version":"1.0.0",
                "engines":{"work":"*"}, "contributions":contributions},
            "enabled":true, "sha256":"a".repeat(64), "inspector_grants":grants
        }]})).unwrap())
    }

    pub(in crate::shell::project_files) fn fixture<'a>(
        cx: &'a mut gpui::TestAppContext,
        root: &std::path::Path,
    ) -> (gpui::Entity<Shell>, &'a mut gpui::VisualTestContext) {
        cx.update(|cx| {
            gpui_component::init(cx);
            crate::updates::Updates::initialize(vec![], cx);
        });
        let (_, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| Shell::new(Snapshot::fixture(), None, window.appearance(), cx));
            crate::prepare_node_view(&view, window, cx, false);
            Workbench::root(view, window, cx)
        });
        cx.simulate_resize(gpui::size(px(1600.), px(900.)));
        cx.run_until_parked();
        let view = cx.update(|window, cx| {
            let view = Workbench::from_window(window, cx)
                .unwrap()
                .read(cx)
                .active();
            view.update(cx, |shell, _| {
                shell.node = Some(Node::share_test_node(root));
                shell.project = Some(0);
                shell.files.plugin_scope = shell.project_lookup_scope();
                shell
                    .desktop_plugins
                    .set_archives(catalog(&[TAKE_UI_ACTION]));
                shell.reveal_inspector(window);
            });
            view
        });
        (view, cx)
    }

    #[gpui::test]
    fn editor_slots_are_path_only_and_preview_survives_an_unsupported_file(
        cx: &mut gpui::TestAppContext,
    ) {
        let root = tempfile::tempdir().unwrap();
        let (view, cx) = fixture(cx, root.path());
        let preview = UiSlot::EditorPreviewProviders;
        cx.update(|_, cx| {
            view.update(cx, |shell, cx| {
                shell.files.tab = Tab::Files;
                shell.files.route = Some(Route::Source("src/main.rs".into()));
                shell.files.result = Some(Ok(Contents::Source(FileContent {
                    path: "src/main.rs".into(),
                    content: "fn main() {}".into(),
                })));
                for slot in EDITOR {
                    assert_eq!(
                        json!(shell.project_slot_target(slot)),
                        json!({"kind":"editor","path":"src/main.rs"})
                    );
                }
                cx.notify();
            })
        });
        cx.run_until_parked();
        for slot in EDITOR {
            assert!(cx.debug_bounds(slot.wire_name()).unwrap().size.height > px(0.));
        }
        cx.update(|_, cx| {
            view.update(cx, |shell, cx| {
                shell.files.sequence += 1;
                shell.files.route = Some(Route::Source("assets/unknown.bin".into()));
                assert!(shell.project_slot_target(preview).is_none()); // stale text result
                shell.files.result = Some(Err("binary".into()));
                assert_eq!(
                    json!(shell.project_slot_target(preview)),
                    json!({"kind":"editor","path":"assets/unknown.bin"})
                );
                assert!(
                    shell
                        .project_slot_target(UiSlot::EditorDiagnostics)
                        .is_none()
                );
                assert!(
                    shell
                        .project_slot_target(UiSlot::EditorCodeActions)
                        .is_none()
                );
                assert!(!shell.plugin_ui.dock_open(UiSlot::BottomPanels));
                cx.notify();
            })
        });
        cx.run_until_parked();
        static PREVIEW_BUTTON: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
            format!(
                "plugin-action/{}/project-kit/preview",
                UiSlot::EditorPreviewProviders.wire_name()
            )
        });
        let button = cx.debug_bounds(&PREVIEW_BUTTON).unwrap();
        cx.simulate_click(button.center(), Default::default());
        cx.run_until_parked();
        cx.update(|_, cx| {
            view.update(cx, |shell, cx| {
                assert!(shell.plugin_ui.dock_open(UiSlot::BottomPanels));
                shell.project = Some(1);
                assert!(shell.project_slot_target(preview).is_none());
                shell.project = Some(0);
                shell.files.route = Some(Route::Source("../outside.bin".into()));
                assert!(shell.project_slot_target(preview).is_none());
                shell.files.route = Some(Route::Source("assets/unknown.bin".into()));
                shell.desktop_plugins.set_archives(catalog(&[]));
                assert!(shell.editor_plugin_actions(cx).is_none());
            })
        });
    }

    #[gpui::test]
    fn editor_outlets_follow_the_cursor_outline_and_removal(cx: &mut gpui::TestAppContext) {
        use gpui_component::input::Position;
        let root = tempfile::tempdir().unwrap();
        let (view, cx) = fixture(cx, root.path());
        let slots = [
            UiSlot::EditorGutter,
            UiSlot::EditorInlineDecorations,
            UiSlot::EditorCodelens,
            UiSlot::EditorHover,
            UiSlot::EditorOutlineProviders,
        ];
        cx.update(|_, cx| {
            view.update(cx, |shell, cx| {
                shell
                    .desktop_plugins
                    .set_archives(catalog_with_outlets(&[TAKE_UI_ACTION], &slots));
                shell.files.tab = Tab::Files;
                shell.files.route = Some(Route::Source("src/main.rs".into()));
                shell.files.result = Some(Ok(Contents::Source(FileContent {
                    path: "src/main.rs".into(),
                    content: "// 🌱\nfn main() {}\n".into(),
                })));
                cx.notify();
            })
        });
        cx.run_until_parked();
        for slot in &slots[..4] {
            assert!(cx.debug_bounds(slot.wire_name()).is_some());
        }
        for (row, selector) in [(0, "editor-line-tools:1"), (1, "editor-line-tools:2")] {
            cx.update(|window, cx| {
                let input = view.read(cx).active_document().unwrap().0.input.clone();
                input.update(cx, |input, cx| {
                    input.set_cursor_position(Position::new(row, 0), window, cx)
                });
            });
            cx.run_until_parked();
            assert!(cx.debug_bounds(selector).is_some());
        }
        let outline = cx.debug_bounds("source-open-outline").unwrap();
        cx.simulate_click(outline.center(), Default::default());
        cx.run_until_parked();
        assert!(
            cx.debug_bounds(UiSlot::EditorOutlineProviders.wire_name())
                .is_some()
        );
        cx.update(|_, cx| {
            view.update(cx, |shell, cx| {
                shell.desktop_plugins.set_archives(Store::default());
                cx.notify();
            })
        });
        cx.run_until_parked();
        cx.update(|_, cx| {
            view.update(cx, |shell, cx| {
                assert!(shell.editor_line_plugins(cx).is_none())
            })
        });
        assert!(cx.debug_bounds("sidebar-code-editor").is_some());
    }

    #[gpui::test]
    fn tool_file_and_snapshot_actions_require_the_displayed_session_project(
        cx: &mut gpui::TestAppContext,
    ) {
        let root = tempfile::tempdir().unwrap();
        let (view, cx) = fixture(cx, root.path());
        let slots = [
            UiSlot::ConversationToolFileActions,
            UiSlot::ConversationToolSnapshotActions,
        ];
        cx.update(|_, cx| {
            view.update(cx, |shell, cx| {
                shell
                    .desktop_plugins
                    .set_archives(catalog_with_outlets(&[TAKE_UI_ACTION], &slots));
                shell.preferences.expand_tool_activity = true;
                shell.preferences.minimal_activity = false;
                shell.transcript.preview(
                    0,
                    "dark",
                    vec![
                        json!({"role":"assistant", "entryId":"start", "content":[{"type":"toolCall",
                        "id":"read-test", "name":"read", "arguments":{"path":"src/a.rs"}}]}),
                        json!({"role":"toolResult", "toolCallId":"read-test", "toolName":"read",
                        "isError":false, "content":"recorded read"}),
                    ],
                );
                shell.repaint_transcript(cx);
                cx.notify();
            });
        });
        cx.run_until_parked();
        let file = "plugin-action/conversation.tool.file.actions/project-kit/tool-0";
        let snapshot = "plugin-action/conversation.tool.snapshot.actions/project-kit/tool-1";
        assert!(cx.debug_bounds(file).is_some());
        assert!(cx.debug_bounds(snapshot).is_some());
        cx.update(|_, cx| {
            view.update(cx, |shell, cx| {
                shell.project = Some(1);
                shell.repaint_transcript(cx);
                cx.notify();
            });
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds(file).is_none());
        assert!(cx.debug_bounds(snapshot).is_none());
    }

    #[gpui::test]
    fn search_result_actions_require_a_current_result(cx: &mut gpui::TestAppContext) {
        use work_core::api::{
            ProjectSearchHit, ProjectSearchMode, ProjectSearchQuery, ProjectSearchResults,
        };
        let root = tempfile::tempdir().unwrap();
        let (view, cx) = fixture(cx, root.path());
        let slots = [
            UiSlot::FileSearchActions,
            UiSlot::FileSearchResultActions,
            UiSlot::FileHistoryActions,
            UiSlot::FileHistoryDecorations,
        ];
        cx.update(|window, cx| {
            view.update(cx, |shell, cx| {
                shell
                    .desktop_plugins
                    .set_archives(catalog_with_outlets(&[TAKE_UI_ACTION], &slots));
                shell.open_project_search(ProjectSearchMode::Text, "src".into(), window, cx);
            })
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("file.search.actions").is_some());
        assert!(cx.debug_bounds("file.search.result.actions").is_none());
        let expected = ProjectSearchQuery {
            mode: ProjectSearchMode::Text,
            directory: "src".into(),
            query: "needle".into(),
        };
        cx.simulate_input("needle");
        cx.run_until_parked();
        // Enter cancels the debounce through the real input handler. Check the
        // route it selected before supplying a controlled search response.
        cx.dispatch_action(gpui_component::input::Enter { secondary: false });
        cx.run_until_parked();
        cx.update(|_, cx| {
            view.update(cx, |shell, cx| {
                shell.files.pending = None;
                shell.files.sequence += 1;
                assert!(
                    matches!(&shell.files.route,Some(Route::Search(current)) if current==&expected)
                );
                shell.files.result = Some(Ok(Contents::Search(ProjectSearchResults {
                    hits: vec![ProjectSearchHit {
                        path: "src/main.rs".into(),
                        line: Some(3),
                        preview: "needle".into(),
                    }],
                    truncated: false,
                })));
                cx.notify();
            });
        });
        cx.run_until_parked();
        let button = cx
            .debug_bounds("plugin-action/file.search.result.actions/project-kit/tool-1")
            .unwrap();
        assert!(cx.debug_bounds("file.search.result.actions").is_some());
        cx.update(|_, cx| {
            view.update(cx, |shell, cx| {
                assert!(shell.search_action_scope(&expected).is_some());
                shell.files.route = None;
                cx.notify();
            });
        });
        cx.run_until_parked();
        // GPUI 0.2 retains debug bounds in both reusable frames. Verify the
        // actual outlet scope and replay the original hit target after removal.
        cx.update(|_,cx|{
            let shell=view.read(cx);
            assert!(shell.files.route.is_none());
            assert!(shell.search_action_scope(&expected).is_none());
            assert!(matches!(&shell.files.result,Some(Ok(Contents::Search(results))) if results.hits.len()==1));
        });
        assert!(cx.debug_bounds("file.search.actions").is_some());
        cx.simulate_click(button.center(), Default::default());
        cx.run_until_parked();
        cx.update(|_, cx| assert!(!view.read(cx).plugin_ui.dock_open(UiSlot::BottomPanels)));
    }

    #[gpui::test]
    fn search_and_history_outlets_follow_the_active_file(cx: &mut gpui::TestAppContext) {
        use work_core::api::{GitCommit, GitFileHistory, GitFileRevision, ProjectSearchMode};
        let root = tempfile::tempdir().unwrap();
        let (view, cx) = fixture(cx, root.path());
        let slots = [
            UiSlot::FileSearchActions,
            UiSlot::FileHistoryActions,
            UiSlot::FileHistoryDecorations,
        ];
        cx.update(|window, cx| {
            view.update(cx, |shell, cx| {
                shell
                    .desktop_plugins
                    .set_archives(catalog_with_outlets(&[TAKE_UI_ACTION], &slots));
                shell.open_project_search(ProjectSearchMode::Text, "src".into(), window, cx);
            })
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("file.search.actions").is_some());
        cx.update(|window, cx| {
            view.update(cx, |shell, cx| {
                shell.open_file_history("src/main.rs".into(), false, window, cx);
                shell.files.pending = None;
                shell.files.sequence += 1;
                shell.files.result = Some(Ok(Contents::FileHistory(GitFileHistory {
                    entries: vec![GitFileRevision {
                        commit: GitCommit {
                            id: "a".repeat(40),
                            subject: "Fix".into(),
                            author: "test".into(),
                            date: String::new(),
                        },
                        path: "src/main.rs".into(),
                        previous_path: None,
                    }],
                    truncated: false,
                })));
                cx.notify();
            })
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("file.search.actions").is_none());
        assert!(cx.debug_bounds("file.history.actions").is_some());
        assert!(cx.debug_bounds("file.history.decorations").is_some());
        cx.update(|_, cx| {
            view.update(cx, |shell, cx| {
                shell.files.route = Some(Route::FileHistory("other.rs".into()));
                cx.notify();
            })
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("file.history.actions").is_none());
        assert!(cx.debug_bounds("file.history.decorations").is_none());
    }

    #[gpui::test]
    fn git_history_requires_the_current_local_project(cx: &mut gpui::TestAppContext) {
        use work_core::api::{GitCommit, ProjectGit};
        let root = tempfile::tempdir().unwrap();
        let (view, cx) = fixture(cx, root.path());
        cx.update(|_, cx| {
            view.update(cx, |shell, cx| {
                shell.desktop_plugins.set_archives(catalog_with_outlets(
                    &[TAKE_UI_ACTION],
                    &[UiSlot::GitHistoryActions],
                ));
                // Bind the local project without requesting a refresh in the Git tab.
                shell.files.tab = Tab::Files;
                shell.update_git_plugin(cx);
                shell.files.tab = Tab::Git;
                shell.observe_git_state(
                    ProjectGit {
                        branch: Some("main".into()),
                        commits: vec![GitCommit {
                            id: "b".repeat(40),
                            subject: "History".into(),
                            author: "test".into(),
                            date: String::new(),
                        }],
                        ..Default::default()
                    },
                    cx,
                );
            })
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("git.history.actions").is_some());
        cx.update(|_, cx| {
            view.update(cx, |shell, cx| {
                shell.files.plugin_scope = None;
                cx.notify();
            })
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("git.history.actions").is_none());
    }

    #[gpui::test]
    fn conflict_and_review_outlets_require_the_current_patch(cx: &mut gpui::TestAppContext) {
        use std::sync::Arc;
        let root = tempfile::tempdir().unwrap();
        let (view, cx) = fixture(cx, root.path());
        let diff = Arc::new(work_client::Diff {
            path: "src/main.rs".into(),
            staged: Some(false),
            patch: "--- a/src/main.rs\n+++ b/src/main.rs\n@@ -1 +1 @@\n-old\n+new\n".into(),
        });
        let slots = [
            UiSlot::GitBranchActions,
            UiSlot::GitConflictActions,
            UiSlot::GitWorktreeActions,
            UiSlot::ReviewSummarySections,
            UiSlot::ReviewCommentProviders,
            UiSlot::ReviewCommentActions,
        ];
        cx.update(|_, cx| {
            view.update(cx, |shell, cx| {
                shell
                    .desktop_plugins
                    .set_archives(catalog_with_outlets(&[TAKE_UI_ACTION], &slots));
                shell.files.tab = Tab::Changes;
                shell.files.changes = Some(GitStatus {
                    is_repository: true,
                    branch: Some("topic/test".into()),
                    repository_root: None,
                    worktree_path: None,
                    files: vec![work_core::api::ChangedFile {
                        path: diff.path.clone(),
                        original_path: None,
                        status: "UU".into(),
                        staged: false,
                        unstaged: true,
                    }],
                });
                shell.files.route = Some(Route::Diff {
                    path: diff.path.clone(),
                    staged: false,
                });
                shell.files.result = Some(Ok(Contents::Diff(diff.clone())));
                cx.notify();
            })
        });
        cx.run_until_parked();
        for slot in &slots[..5] {
            assert!(
                cx.debug_bounds(slot.wire_name()).is_some(),
                "{}",
                slot.wire_name()
            );
        }
        cx.update(|window, cx| {
            view.update(cx, |shell, cx| {
                let patch = shell.files.review_cache.patch.get().unwrap();
                let row = patch.rows.last().unwrap().index;
                assert_eq!(
                    shell.review_comment_key(&diff, false, row).as_deref(),
                    Some("src/main.rs#worktree-new-L1")
                );
                assert!(shell.review_comment_key(&diff, true, row).is_none());
                assert!(shell.review_comment_key(&diff, false, usize::MAX).is_none());
                assert!(
                    shell
                        .review_comment_key(&Arc::new((*diff).clone()), false, row)
                        .is_none()
                );
                let session_id = shell.snapshot.sessions[shell.session.unwrap()].id.clone();
                shell.runtime.frame = Some(crate::data::SessionFrame {
                    projection: work_core::RunProjection::new(&session_id),
                    session_id,
                    history: Default::default(),
                    message_page: Default::default(),
                    settlement: None,
                    access: None,
                    dialogs: vec![],
                    pending_resume: false,
                    event: "ready".into(),
                    tool_call_id: None,
                    thinking_boundary: None,
                    compaction_active: None,
                    output_tokens: None,
                    observed_at: std::time::Instant::now(),
                });
                shell.open_comment(diff.clone(), false, row, "src/main.rs".into(), window, cx);
            })
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("review.comment.actions").is_some());
        cx.update(|_, cx| {
            view.update(cx, |shell, cx| {
                assert!(shell.cancel_comment());
                shell.files.changes.as_mut().unwrap().files[0].status = " M".into();
                cx.notify();
            })
        });
        cx.run_until_parked();
        cx.update(|_, cx| {
            let shell = view.read(cx);
            assert!(!super::super::changes_list::is_conflict(
                &shell.files.changes.as_ref().unwrap().files[0].status
            ));
        });
        cx.update(|_, cx| {
            view.update(cx, |shell, cx| {
                shell.snapshot.node_id = Some("other-node".into());
                assert!(shell.git_outlet_project().is_none());
                assert!(shell.review_comment_key(&diff, false, 4).is_none());
                cx.notify();
            })
        });
        cx.run_until_parked();
        cx.update(|_, cx| {
            view.update(cx, |shell, cx| {
                assert!(
                    shell
                        .git_project_outlet(UiSlot::ReviewSummarySections, cx)
                        .is_none()
                )
            })
        });
    }

    #[gpui::test]
    fn review_and_commit_slots_require_the_current_repository(cx: &mut gpui::TestAppContext) {
        let root = tempfile::tempdir().unwrap();
        let (view, cx) = fixture(cx, root.path());
        cx.update(|_, cx| {
            view.update(cx, |shell, cx| {
                shell.files.tab = Tab::Changes;
                shell.files.route = Some(Route::Changes);
                shell.files.changes = Some(GitStatus {
                    is_repository: true,
                    branch: None,
                    repository_root: None,
                    worktree_path: None,
                    files: vec![],
                });
                for slot in GIT {
                    assert_eq!(
                        json!(shell.project_slot_target(slot)),
                        json!({"kind":"git"})
                    );
                }
                cx.notify();
            })
        });
        cx.run_until_parked();
        for slot in GIT {
            assert!(cx.debug_bounds(slot.wire_name()).unwrap().size.height > px(0.));
        }
        cx.update(|_, cx| {
            view.update(cx, |shell, cx| {
                assert!(!shell.plugin_ui.dock_open(UiSlot::BottomPanels));
                shell.desktop_plugins.set_archives(Store::default());
                for slot in GIT {
                    assert!(shell.project_plugin_slot(slot, cx).is_none());
                }
                shell.files.changes.as_mut().unwrap().is_repository = false;
                assert!(
                    GIT.iter()
                        .all(|&slot| shell.project_slot_target(slot).is_none())
                );
                shell.files.changes.as_mut().unwrap().is_repository = true;
                shell.snapshot.node_id = Some("different-node".into());
                assert!(
                    GIT.iter()
                        .all(|&slot| shell.project_slot_target(slot).is_none())
                );
            })
        });
    }

    #[gpui::test]
    fn native_file_tabs_switch_and_close_without_plugins(cx: &mut gpui::TestAppContext) {
        let root = tempfile::tempdir().unwrap();
        let (view, cx) = fixture(cx, root.path());
        cx.update(|_, cx| {
            view.update(cx, |shell, cx| {
                shell.desktop_plugins.set_archives(Store::default());
                shell.files.tab = Tab::Files;
                shell.layout.inspector_width = Some(850.);
                shell.preferences.follow_source_in_tree = false;
                let project = shell.snapshot.projects[0].id.clone();
                let tabs = shell.files.source_tabs.entry(project).or_default();
                tabs.paths = vec!["one.rs".into(), "two.rs".into()];
                tabs.active = Some("two.rs".into());
                shell.files.route = Some(Route::Source("two.rs".into()));
                shell.files.result = Some(Ok(Contents::Source(FileContent {
                    path: "two.rs".into(),
                    content: "// two".into(),
                })));
                cx.notify();
            });
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("workspace-editor-tabs").is_none());
        for (button, expected) in [("source-tab-0", "one.rs"), ("source-tab-close-0", "two.rs")] {
            let point = cx.debug_bounds(button).unwrap().center();
            cx.simulate_click(point, Default::default());
            cx.run_until_parked();
            cx.update(|_, cx| {
                let shell = view.read(cx);
                let tabs = &shell.files.source_tabs[&shell.snapshot.projects[0].id];
                assert_eq!(tabs.active.as_deref(), Some(expected));
                assert!(
                    matches!(&shell.files.route, Some(Route::Source(path)) if path == expected)
                );
                if expected == "two.rs" {
                    assert_eq!(tabs.paths, ["two.rs"]);
                    assert_eq!(tabs.closed.last().unwrap().0, "one.rs");
                }
            });
        }
    }

    fn review_lab_store(revision: u64) -> Store {
        use crate::shell::desktop_plugins::HOST_VERSION;
        // Exercise the real installer parser, including the permission-free client module.
        let mut tar = Vec::new();
        for path in [
            "plugin.json",
            "panels/component.json",
            "panels/client.json",
            "panels/review.html",
            "panels/client/review.mjs",
            "panels/client/sample.json",
        ] {
            let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../examples/work-plugin-review-lab")
                .join(path);
            let contents = std::fs::read(file).unwrap();
            let mut header = [0u8; 512];
            header[..path.len()].copy_from_slice(path.as_bytes());
            header[124..136].copy_from_slice(format!("{:011o}\0", contents.len()).as_bytes());
            header[148..156].fill(b' ');
            header[156] = b'0';
            header[257..265].copy_from_slice(b"ustar\x0000");
            let sum: u32 = header.iter().map(|n| u32::from(*n)).sum();
            header[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
            tar.extend(header);
            tar.extend(contents);
            tar.resize(tar.len().next_multiple_of(512), 0);
        }
        tar.resize(tar.len() + 1024, 0);
        let archive = work_plugin_api::Archive::parse(&tar, HOST_VERSION).unwrap();
        let bundle = archive.inspector_bundle().unwrap();
        assert!(bundle.is_interactive("lab"));
        assert!(bundle.actions().is_empty());
        Store(
            serde_json::from_value(json!({"revision":revision,"records":[{
                "manifest":archive.manifest(),"enabled":true,"sha256":archive.sha256()
            }]}))
            .unwrap(),
        )
    }

    #[gpui::test]
    fn review_lab_file_and_git_clicks_open_only_the_project_editor(cx: &mut gpui::TestAppContext) {
        use work_core::api::ProjectGit;
        let root = tempfile::tempdir().unwrap();
        let (view, cx) = fixture(cx, root.path());
        let entries = [
            (Tab::Files, "plugin/example.review-lab/lab/"),
            (
                Tab::Files,
                "plugin-action/file.preview.actions/example.review-lab/files",
            ),
            (
                Tab::Git,
                "plugin-action/git.branch.actions/example.review-lab/graph",
            ),
            (
                Tab::Changes,
                "plugin-action/review.summary.sections/example.review-lab/review",
            ),
        ];
        for (revision, (tab, button)) in (2..).zip(entries) {
            cx.update(|_, cx| {
                view.update(cx, |shell, cx| {
                    shell
                        .desktop_plugins
                        .set_archives(review_lab_store(revision));
                    shell.layout.inspector_width = Some(850.);
                    shell.files.pending = None;
                    shell.files.sequence += 1;
                    shell.files.plugin_scope = shell.project_lookup_scope();
                    shell.files.tab = Tab::Files;
                    shell.update_git_plugin(cx);
                    shell.files.tab = tab;
                    match tab {
                        Tab::Files => {
                            shell.files.route = Some(Route::Source("src/main.rs".into()));
                            shell.files.result = Some(Ok(Contents::Source(FileContent {
                                path: "src/main.rs".into(),
                                content: "// local only".into(),
                            })));
                        }
                        Tab::Git => shell.observe_git_state(
                            ProjectGit {
                                branch: Some("topic/limit".into()),
                                ..Default::default()
                            },
                            cx,
                        ),
                        Tab::Changes => {
                            shell.files.route = Some(Route::Changes);
                            shell.files.changes = Some(GitStatus {
                                is_repository: true,
                                branch: Some("main".into()),
                                repository_root: None,
                                worktree_path: None,
                                files: vec![],
                            });
                        }
                        _ => unreachable!(),
                    }
                    cx.notify();
                });
            });
            cx.run_until_parked();
            let point = cx
                .debug_bounds(button)
                .unwrap_or_else(|| panic!("missing {button}"))
                .center();
            cx.simulate_click(point, Default::default());
            cx.run_until_parked();
            cx.update(|_, cx| {
                view.update(cx, |shell, cx| {
                    assert_eq!(shell.files.tab, Tab::Files);
                    assert!(shell.plugin_ui.dock_open(UiSlot::EditorTabs), "{button}");
                    assert!(!shell.plugin_ui.dock_open(UiSlot::BottomPanels));
                    let panels = shell.desktop_plugin_panels();
                    assert!(panels["panels"].as_array().unwrap().iter().any(|item| {
                        item["plugin"] == "example.review-lab"
                            && item["panel"] == "lab"
                            && item["selected"] == true
                    }));
                    shell.desktop_plugins.set_archives(Store::default());
                    shell.reconcile_plugin_surfaces();
                    assert!(!shell.plugin_ui.dock_open(UiSlot::EditorTabs));
                    cx.notify();
                });
            });
            cx.run_until_parked();
            if button.starts_with("plugin-action/file.preview.") {
                // Replay the removed button only within the same file view.
                cx.simulate_click(point, Default::default());
                cx.run_until_parked();
                cx.update(|_, cx| assert!(!view.read(cx).plugin_ui.dock_open(UiSlot::EditorTabs)));
            }
        }
    }
}
