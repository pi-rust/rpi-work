//! Resolve byte coordinates only within the initiating local project.
use super::*;
use work_core::components::editor::{Item, Kind};

#[derive(PartialEq, Eq)]
pub(in crate::shell) struct EditorStamp {
    id: DocumentId,
    input: gpui::EntityId,
    sequence: u64,
    edit: u64,
    cursor: usize,
    selection_revision: u64,
    selection: Option<Range<usize>>,
    preferences: u64,
}

impl Shell {
    pub(in crate::shell) fn editor_stamp(&self, key: &str, cx: &gpui::App) -> Option<EditorStamp> {
        self.node.as_ref().filter(|n| n.is_local())?;
        let (doc, id) = self.plugin_editor()?;
        let (line, lines) = doc.plugin_lines(cx);
        if doc.composing
            || doc.saving.is_some()
            || doc.input.read(cx).value() != doc.value
            || (key != id.path
                && key != format!("{}#L{line}", id.path)
                && key != format!("{}#L{lines}", id.path))
        {
            return None;
        }
        Some(EditorStamp {
            id,
            input: doc.input.entity_id(),
            sequence: doc.sequence,
            edit: doc.edit_revision,
            cursor: doc.input.read(cx).cursor(),
            selection_revision: doc.selection_revision,
            selection: doc.selection.clone(),
            preferences: self.desktop_plugins.preferences.revision(),
        })
    }
    pub(in crate::shell) fn editor_items_valid(&self, items: &[Item]) -> bool {
        let Some((doc, id)) = self.plugin_editor() else {
            return false;
        };
        items.iter().all(|item| {
            let local = item.path.as_ref().is_none_or(|path| path == &id.path);
            item.path
                .as_ref()
                .is_none_or(|path| plugin_relative_path(path))
                && (!local
                    || item
                        .range
                        .is_none_or(|r| doc.value.get(r.start as usize..r.end as usize).is_some()))
                && item.edits.iter().all(|edit| {
                    let path = edit.path.as_ref().unwrap_or(&id.path);
                    if !plugin_relative_path(path)
                        || (path != &id.path && item.kind != Kind::Rename)
                    {
                        return false;
                    }
                    self.files
                        .documents
                        .get(&DocumentId {
                            project: id.project.clone(),
                            path: path.clone(),
                        })
                        .is_some_and(|target| {
                            target.scope == doc.scope
                                && target
                                    .value
                                    .get(edit.range.start as usize..edit.range.end as usize)
                                    == Some(edit.expected.as_str())
                        })
                })
        })
    }
    pub(in crate::shell::project_files) fn service_file_icons(
        &self,
    ) -> HashMap<&str, &'static str> {
        let mut icons = HashMap::new();
        for (id, doc) in &self.files.documents {
            if let Some(icon) = doc.service_icon
                && doc.scope.is_some()
                && self.file_plugin_scope() == doc.scope.as_ref()
            {
                icons.insert(id.path.as_str(), icon);
            }
        }
        icons
    }

    pub(super) fn reset_source_appearance(
        &mut self,
        editor: gpui::EntityId,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self.active_document_id() else {
            return;
        };
        let Some(doc) = self
            .files
            .documents
            .get_mut(&id)
            .filter(|d| d.input.entity_id() == editor)
        else {
            return;
        };
        doc.service_icon = None;
        doc.language = symbols::language(&id.path);
        doc.outline = None;
        doc.input
            .update(cx, |state, cx| state.set_highlighter(doc.language, cx));
        cx.notify();
    }

    // Explicit display choice by the document owner. No plugin callback, file
    // write, shell command or persistent change to the global theme.
    pub(super) fn use_service_appearance(
        &mut self,
        plugin: &str,
        item: &Item,
        cx: &mut Context<Self>,
    ) {
        if !self.editor_item_current(plugin, item, cx) || !self.project_keyboard_enabled() {
            return;
        }
        let Some((_, id)) = self.plugin_editor() else {
            return;
        };
        if item.path.as_ref().is_some_and(|p| p != &id.path) {
            return;
        }
        let Some(doc) = self.files.documents.get_mut(&id) else {
            return;
        };
        match item.kind {
            Kind::FileIcon => {
                doc.service_icon = Some(match item.style.as_deref() {
                    Some("code") => "file-code",
                    Some("file") => "file-text",
                    Some("book") => "icons/book-open.svg",
                    Some("image") => "image",
                    Some("test") => "check",
                    Some("config") => "settings",
                    _ => return,
                })
            }
            Kind::Language => {
                let language = match item.language.as_deref() {
                    Some("rust") => "rust",
                    Some("typescript") => "typescript",
                    Some("javascript") => "javascript",
                    Some("python") => "python",
                    Some("markdown") => "markdown",
                    Some("json") => "json",
                    Some("text") => "text",
                    _ => return,
                };
                doc.language = language;
                doc.outline = None;
                doc.input
                    .update(cx, |state, cx| state.set_highlighter(language, cx));
            }
            _ => return,
        }
        self.clear_editor_offer(cx);
    }

    pub(super) fn navigate_editor_item(
        &mut self,
        plugin: &str,
        item: &Item,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.editor_item_current(plugin, item, cx) || !self.project_keyboard_enabled() {
            return;
        }
        let Some((doc, id)) = self.plugin_editor() else {
            return;
        };
        let Some(span) = item.range else {
            return;
        };
        let path = item.path.as_deref().unwrap_or(&id.path);
        if !plugin_relative_path(path) {
            return;
        }
        let target = DocumentId {
            project: id.project.clone(),
            path: path.into(),
        };
        let Some(dest) = self
            .files
            .documents
            .get(&target)
            .filter(|d| d.scope == doc.scope && !d.composing)
        else {
            // Only the host's existing source route may open a new path.
            self.clear_editor_offer(cx);
            self.open_source(path, window, cx);
            return;
        };
        if dest
            .value
            .get(span.start as usize..span.end as usize)
            .is_none()
        {
            return;
        }
        let before = &dest.value[..span.start as usize];
        let row = before.bytes().filter(|&b| b == b'\n').count() as u32;
        let column = before
            .rsplit('\n')
            .next()
            .unwrap_or_default()
            .encode_utf16()
            .count() as u32;
        let input = dest.input.clone();
        self.clear_editor_offer(cx);
        if id != target {
            self.open_source(path, window, cx);
        }
        if self
            .files
            .documents
            .get(&target)
            .is_some_and(|d| d.input == input)
        {
            input.update(cx, |state, cx| {
                state.set_cursor_position(Position::new(row, column), window, cx)
            });
        }
    }
}

#[cfg(all(test, feature = "ui-tests"))]
#[gpui::test]
#[ignore = "run via tests/e2e/editor-services.py in an isolated local registry"]
fn live_editor_service_review(cx: &mut gpui::TestAppContext) {
    use crate::shell::{desktop_plugins::Store, project_files::plugin_slots::tests::fixture};
    use serde_json::json;
    let root = std::path::PathBuf::from(std::env::var_os("WORK_EDITOR_FIXTURE").unwrap());
    assert_eq!(
        std::env::var_os("RPI_WORK_CONFIG_DIR").unwrap(),
        root.join("config")
    );
    let (view, cx) = fixture(cx, &root);
    cx.simulate_resize(gpui::size(px(1850.), px(1250.)));
    let source = "old\n".repeat(120) + "old";
    let content = source.as_str();
    let store = work_host::plugins::Store::load().unwrap();
    assert_eq!(store.records().len(), 1);
    let installed = store.records()[0].clone();
    assert_eq!(installed.manifest.id, "example.editor-services");
    cx.update(|window, cx| {
        view.update(cx, |shell, cx| {
            window.activate_window();
            shell.plugin_ui.headless_panel_port = true;
            shell.desktop_plugins.set_archives(Store(store));
            shell.files.tab = Tab::Files;
            let project = shell.snapshot.projects[0].id.clone();
            shell.open_tool_source(&project, "fixture.rs", None, window, cx);
            shell.files.pending = None;
            shell.files.result = Some(Ok(Contents::Source(work_client::FileContent {
                path: "fixture.rs".into(),
                content: content.into(),
            })));
            shell.sync_source_editor(window, cx);
            cx.notify();
        })
    });
    cx.run_until_parked();
    let click = |cx: &mut gpui::VisualTestContext, id: &'static str| {
        let bounds = cx.debug_bounds(id).expect(id);
        cx.simulate_click(bounds.center(), Default::default());
        cx.run_until_parked();
    };
    for outcome in [
        "dismiss",
        "cancel",
        "apply",
        "late",
        "ghost-cancel",
        "ghost-apply",
        "reinstall",
        "revoke",
    ] {
        if outcome == "ghost-apply" {
            // gpui-component 0.5.1 uses real Instant and retains undone changes
            // in the same one-second group. Exercise a separate review gesture.
            std::thread::sleep(std::time::Duration::from_millis(1010));
        }
        let inline = !matches!(outcome, "dismiss" | "cancel" | "apply");
        cx.update(|window, cx| {
            view.update(cx, |shell, cx| {
                let (doc, _) = shell.plugin_editor().unwrap();
                doc.input.focus_handle(cx).focus(window);
            })
        });
        cx.simulate_keystrokes("secondary-a");
        cx.run_until_parked();
        click(
            cx,
            "plugin-action/editor.selection.actions/example.editor-services/suggest",
        );
        let (token, invocation) = cx.update(|_, cx| {
            view.update(cx, |shell, cx| {
                shell
                    .editor_test_take(cx)
                    .unwrap_or_else(|| panic!("missing {outcome} gesture"))
            })
        });
        assert_eq!(invocation["context"]["text"], content);
        let reference = invocation["editorReference"].as_str().unwrap();
        let end = content.len();
        let first = if inline {
            json!({"kind":"inlineCompletion","title":"Complete","edits":[{"range":{"start":end,"end":end},"expected":"","text":"er"}]})
        } else {
            json!({"kind":"quickFix","title":"Edit","edits":[{"range":{"start":0,"end":3},"expected":"old","text":"new"}]})
        };
        let request = json!({"reference":reference,"items":[first,
            {"kind":"diagnostic","title":"Spelling","style":"warning","range":{"start":0,"end":3}},
            {"kind":"diagnostic","title":"Overlap","range":{"start":1,"end":2}},
            {"kind":"diagnostic","title":"Across lines","range":{"start":0,"end":4}}]});
        if outcome == "late" {
            cx.update(|window, cx| {
                view.read(cx)
                    .plugin_editor()
                    .unwrap()
                    .0
                    .input
                    .focus_handle(cx)
                    .focus(window)
            });
            cx.simulate_keystrokes("left");
            cx.run_until_parked();
            cx.simulate_keystrokes("secondary-a");
            cx.run_until_parked();
            cx.update(|_, cx| {
                view.update(cx, |shell, cx| {
                    assert_eq!(shell.plugin_editor().unwrap().0.selection, Some(0..end));
                    assert!(shell.editor_test_offer(&token, request, cx).is_err());
                    assert!(shell.current_editor_offer(cx).is_none());
                })
            });
            assert!(!crate::frame_probe::painted(cx, "editor-ghost-open-0"));
            continue;
        }
        let answer = cx.update(|_, cx| {
            view.update(cx, |shell, cx| {
                assert!(shell.editor_test_take(cx).is_none());
                assert!(
                    shell
                        .editor_test_offer(&std::sync::Arc::new(()), request.clone(), cx)
                        .is_err()
                );
                assert_eq!(
                    shell
                        .editor_test_offer(&token, request.clone(), cx)
                        .unwrap(),
                    json!({"offered":4})
                );
                assert!(shell.editor_test_offer(&token, request, cx).is_err());
                assert!(shell.current_editor_offer(cx).is_some());
                if outcome.ends_with("cancel") {
                    shell.tr("取消", "Cancel")
                } else {
                    shell.tr("应用到缓冲区", "Apply to Buffers")
                }
            })
        });
        cx.run_until_parked();
        let count = |cx: &mut gpui::VisualTestContext| {
            cx.update(|_, cx| {
                let (doc, _) = view.read(cx).plugin_editor().unwrap();
                assert_eq!(doc.value.as_ref(), content);
                doc.input.read(cx).diagnostics().unwrap().len()
            })
        };
        assert_eq!(count(cx), 0);
        click(cx, "editor-service-mark");
        assert_eq!(count(cx), 1);
        click(cx, "editor-service-mark");
        assert_eq!(count(cx), 0);
        click(cx, "editor-service-mark");
        assert_eq!(count(cx), 1);
        if outcome == "dismiss" {
            click(cx, "editor-service-close");
            assert_eq!(count(cx), 0);
            continue;
        }
        assert!(!crate::frame_probe::painted(cx, "editor-ghost-source"));
        if inline {
            let editor = cx.update(|_, cx| view.read(cx).plugin_editor().unwrap().0.input.clone());
            click(cx, "editor-ghost-open-0");
            let area = cx.debug_bounds("editor-ghost-source").unwrap();
            let suffix = cx.debug_bounds("editor-ghost-text").unwrap();
            let line = cx.debug_bounds("editor-ghost-line-120").unwrap();
            assert!(suffix.size.width > px(0.) && area.contains(&suffix.center()));
            assert!(line.contains(&suffix.center()));
            assert!(!crate::frame_probe::painted(cx, "editor-ghost-line-0"));
            assert!(!cx.has_pending_prompt());
            cx.simulate_keystrokes("secondary-x");
            cx.run_until_parked();
            assert_eq!(count(cx), 1);
            if outcome == "ghost-cancel" {
                let position = area.center();
                cx.simulate_mouse_move(position, None, Default::default());
                cx.simulate_event(gpui::ScrollWheelEvent {
                    position,
                    delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(5000.))),
                    ..Default::default()
                });
                cx.run_until_parked();
                assert!(cx.debug_bounds("editor-ghost-line-0").is_some());
                assert!(!crate::frame_probe::painted(cx, "editor-ghost-text"));
                click(cx, "editor-ghost-back");
                assert!(!crate::frame_probe::painted(cx, "editor-ghost-source"));
                cx.update(|window, cx| {
                    let (doc, _) = view.read(cx).plugin_editor().unwrap();
                    assert_eq!(doc.input, editor);
                    assert!(doc.input.focus_handle(cx).is_focused(window));
                    assert_eq!(doc.selection, Some(0..end));
                });
                click(cx, "editor-ghost-open-0");
            }
            click(cx, "editor-ghost-review");
            let detail = cx.pending_prompt().unwrap().1;
            assert!(detail.contains("- 121 \"old\"") && detail.contains("+ 121 \"older\""));
            assert_eq!(count(cx), 1);
        } else {
            assert!(!crate::frame_probe::painted(cx, "editor-ghost-open-0"));
            click(cx, "editor-service-action-0");
        }
        assert!(cx.has_pending_prompt());
        if outcome == "reinstall" {
            cx.update(|_, cx| {
                view.update(cx, |shell, cx| {
                    shell.desktop_plugins.archives.0.revision += 1;
                    cx.notify();
                })
            });
        }
        if outcome == "revoke" {
            work_host::plugins::Store::revoke_inspector_grants(&installed).unwrap();
        }
        cx.simulate_prompt_answer(answer);
        cx.run_until_parked();
        if outcome == "reinstall" {
            assert_eq!(count(cx), 0);
            cx.update(|_, cx| {
                view.update(cx, |shell, cx| {
                    assert!(shell.current_editor_offer(cx).is_none());
                    shell.clear_editor_offer(cx);
                    shell
                        .desktop_plugins
                        .set_archives(Store(work_host::plugins::Store::load().unwrap()));
                    cx.notify();
                })
            });
            cx.run_until_parked();
        }
        if outcome == "revoke" {
            let removed = Store(work_host::plugins::Store::load().unwrap());
            cx.update(|_, cx| {
                view.update(cx, |shell, cx| {
                    shell.desktop_plugins.set_archives(removed);
                    cx.notify();
                })
            });
            cx.run_until_parked();
            assert_eq!(count(cx), 0);
        }
        let expected = match outcome {
            "apply" => content.replacen("old", "new", 1),
            "ghost-apply" => format!("{content}er"),
            _ => content.to_owned(),
        };
        cx.update(|window, cx| {
            view.update(cx, |shell, cx| {
                let (doc, _) = shell.plugin_editor().unwrap();
                assert_eq!(doc.value.as_ref(), expected.as_str(), "{outcome}");
                assert_eq!(doc.saved.as_ref(), content);
                if outcome != "cancel" {
                    assert!(shell.current_editor_offer(cx).is_none());
                    assert!(doc.input.read(cx).diagnostics().unwrap().is_empty());
                }
                assert!(doc.saving.is_none());
                doc.input.focus_handle(cx).focus(window);
            })
        });
        if outcome.ends_with("apply") {
            cx.simulate_keystrokes("secondary-z");
            cx.run_until_parked();
            assert_eq!(count(cx), 0);
            {
                cx.simulate_keystrokes(if cfg!(target_os = "macos") {
                    "cmd-shift-z"
                } else {
                    "ctrl-y"
                });
                cx.run_until_parked();
                cx.update(|_, cx| {
                    assert_eq!(
                        view.read(cx).plugin_editor().unwrap().0.value.as_ref(),
                        expected.as_str()
                    )
                });
                cx.simulate_keystrokes("secondary-z");
                cx.run_until_parked();
                assert_eq!(count(cx), 0);
            }
        }
    }
}
