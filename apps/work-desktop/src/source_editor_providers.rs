//! Project providers share the editor's existing selection projection. No provider
//! receives the buffer, a search query, or a way to replace the selection.
use super::{Search, Shell, UiSlot};
use gpui::{AnyElement, Context, Focusable, div, prelude::*, px};

const PROVIDERS: [UiSlot; 5] = [
    UiSlot::EditorFindActions,
    UiSlot::EditorDefinitionProviders,
    UiSlot::EditorReferencesProviders,
    UiSlot::EditorFormatProviders,
    UiSlot::EditorCompletionProviders,
];

impl Shell {
    pub(super) fn has_source_providers(&self) -> bool {
        self.has_plugin_slot(UiSlot::EditorStatusbar)
            || PROVIDERS.iter().any(|&slot| self.has_plugin_slot(slot))
    }

    pub(super) fn source_statusbar(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let slot = UiSlot::EditorStatusbar;
        if !self.has_plugin_slot(slot) {
            return None;
        }
        let (document, id) = self.plugin_editor()?;
        let (_, lines) = document.plugin_lines(cx);
        let key = format!("{}#L{lines}", id.path);
        let outlet = self.project_outlet(slot, Some(&key), cx)?;
        Some(
            div()
                .id("source-provider-status")
                .max_h(px(super::super::plugin_slots::SECTION_MAX_HEIGHT))
                .overflow_y_scroll()
                .flex()
                .flex_none()
                .flex_wrap()
                .items_center()
                .gap_1()
                .px_2()
                .border_t_1()
                .border_color(self.palette.line)
                .bg(self.palette.subtle)
                .child(self.text(
                    format!("{} {}", self.tr("行", "Line"), lines.replace("-L", "–")),
                    11.,
                    self.palette.muted,
                ))
                .child(outlet)
                .into_any_element(),
        )
    }

    // Keep controls outside the Input hit area. Native find and its shortcuts
    // continue to use InputState, including selection and IME handling.
    pub(super) fn source_providers(&self, cx: &Context<Self>) -> Option<AnyElement> {
        if !PROVIDERS.iter().any(|&slot| self.has_plugin_slot(slot)) {
            return None;
        }
        let (document, id) = self.plugin_editor()?;
        let (line, lines) = document.plugin_lines(cx);
        let cursor = format!("{}#L{line}", id.path);
        let selected = format!("{}#L{lines}", id.path);
        let writable = document.saving.is_none() && self.source_writable(&id, cx);
        let mut tools = Vec::new();
        for slot in PROVIDERS {
            let suggestion = matches!(
                slot,
                UiSlot::EditorFormatProviders | UiSlot::EditorCompletionProviders
            );
            if suggestion && !writable {
                continue;
            }
            let key = match slot {
                UiSlot::EditorCompletionProviders => &cursor,
                UiSlot::EditorFindActions => &id.path,
                _ => &selected,
            };
            let Some(outlet) = self.project_outlet(slot, Some(key), cx) else {
                continue;
            };
            if slot == UiSlot::EditorFindActions {
                let input = document.input.clone();
                tools.push(
                    self.project_toolbar_button(
                        "source-find",
                        "search",
                        self.tr("在文件中查找", "Find in File"),
                        true,
                    )
                    .debug_selector(|| "source-native-find".into())
                    .on_click(cx.listener(move |shell, _, window, cx| {
                        if shell.project_keyboard_enabled()
                            && shell
                                .plugin_editor()
                                .is_some_and(|(doc, _)| doc.input == input)
                        {
                            input.focus_handle(cx).focus(window);
                            window.dispatch_action(Box::new(Search), cx);
                        }
                    }))
                    .into_any_element(),
                );
            }
            tools.push(outlet);
        }
        if tools.is_empty() {
            return None;
        }
        Some(
            div()
                .id("source-provider-actions")
                .debug_selector(move || format!("source-provider-lines:{lines}"))
                .min_w_0()
                .flex()
                .flex_none()
                .flex_wrap()
                .items_center()
                .gap_1()
                .px_2()
                .max_h(px(super::super::plugin_slots::SECTION_MAX_HEIGHT))
                .overflow_y_scroll()
                .children(tools)
                .into_any_element(),
        )
    }
}

#[cfg(all(test, feature = "ui-tests"))]
#[gpui::test]
fn providers_follow_selection_without_taking_focus_or_editing(cx: &mut gpui::TestAppContext) {
    use super::{Contents, Route, Tab};
    use crate::shell::project_files::plugin_slots::tests::{catalog_with_outlets, fixture};
    let root = tempfile::tempdir().unwrap();
    let (view, cx) = fixture(cx, root.path());
    let slots = [
        UiSlot::EditorCompletionProviders,
        UiSlot::EditorFormatProviders,
        UiSlot::EditorDefinitionProviders,
        UiSlot::EditorReferencesProviders,
        UiSlot::EditorStatusbar,
        UiSlot::EditorFindActions,
        UiSlot::EditorBreadcrumbActions,
        UiSlot::FilePreviewActions,
    ];
    let source = "fn main() {\n    // 🌱\n}\n";
    let path = "src/main.rs";
    cx.update(|window, cx| {
        view.update(cx, |shell, cx| {
            shell
                .desktop_plugins
                .set_archives(catalog_with_outlets(&[], &slots));
            shell.files.tab = Tab::Files;
            shell.layout.inspector_width = Some(850.);
            shell.files.route = Some(Route::Source(path.into()));
            shell.files.result = Some(Ok(Contents::Source(work_client::FileContent {
                path: path.into(),
                content: source.into(),
            })));
            shell.request_source_focus(window);
            cx.notify();
        })
    });
    cx.run_until_parked();
    for slot in slots {
        assert!(cx.debug_bounds(slot.wire_name()).is_some(), "{slot:?}");
    }
    let find = cx.debug_bounds("source-native-find").unwrap();
    cx.simulate_click(find.center(), Default::default());
    cx.run_until_parked();
    cx.simulate_input("main");
    cx.update(|window, cx| {
        view.update(cx, |shell, cx| {
            let doc = shell.active_document().unwrap().0;
            assert!(shell.source_find_focused(window, cx));
            assert!(!doc.input.focus_handle(cx).is_focused(window));
            assert_eq!(doc.content(), source);
        })
    });
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.simulate_keystrokes("secondary-a");
    cx.run_until_parked();
    assert!(cx.debug_bounds("source-provider-lines:1-L3").is_some());
    cx.update(|window, cx| {
        let doc = view.read(cx).active_document().unwrap().0;
        assert!(doc.input.focus_handle(cx).is_focused(window));
        assert_eq!(doc.plugin_lines(cx).1, "1-L3");
    });
    static BUTTON: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
        format!(
            "plugin-action/{}/project-kit/tool-0",
            UiSlot::EditorCompletionProviders.wire_name()
        )
    });
    let button = cx.debug_bounds(&BUTTON).unwrap();
    cx.simulate_click(button.center(), Default::default());
    cx.run_until_parked();
    cx.update(|_, cx| {
        view.update(cx, |shell, cx| {
            assert!(shell.plugin_ui.dock_open(UiSlot::BottomPanels));
            let (doc, _) = shell.active_document().unwrap();
            assert_eq!(doc.content(), source);
            assert!(!doc.dirty() && doc.saving.is_none());
            shell
                .desktop_plugins
                .set_archives(catalog_with_outlets(&[], &slots[..2]));
            assert!(shell.source_providers(cx).is_some());
            cx.global_mut::<crate::updates::Updates>().status = crate::updates::Status::Installing;
            assert!(shell.source_providers(cx).is_none());
            shell
                .desktop_plugins
                .set_archives(catalog_with_outlets(&[], &slots));
            assert!(shell.source_providers(cx).is_some());
            cx.global_mut::<crate::updates::Updates>().status = crate::updates::Status::Idle;
            shell.files.route = Some(Route::Source("other.rs".into()));
            assert!(shell.file_path_actions(path, cx).is_none());
            assert!(shell.file_path_actions("other.rs", cx).is_none());
            assert!(shell.source_providers(cx).is_none());
            shell.files.route = Some(Route::Source(path.into()));
            shell.files.result = Some(Err("binary".into()));
            assert!(shell.file_path_actions(path, cx).is_none());
            assert!(shell.source_statusbar(cx).is_none());
            assert!(shell.source_providers(cx).is_none());
        })
    });
}
