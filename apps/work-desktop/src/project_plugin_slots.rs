//! Project-bound contributions in the file and changes panes.

use gpui::{AnyElement, Context, div, prelude::*, px};

use super::{ActionTarget, Contents, Shell, Tab, UiSlot, plugin_relative_path};

const SECTION_MAX_HEIGHT: f32 = 112.;

impl Shell {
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

#[cfg(all(test, feature = "ui-tests"))]
mod tests {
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
        Store(serde_json::from_value(json!({"revision":1,"records":[{
            "manifest":{"schemaVersion":2, "id":"project-kit", "name":"Tools", "version":"1.0.0",
                "engines":{"work":"*"}, "contributions":contributions},
            "enabled":true, "sha256":"a".repeat(64), "inspector_grants":grants
        }]})).unwrap())
    }

    fn fixture<'a>(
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
}
