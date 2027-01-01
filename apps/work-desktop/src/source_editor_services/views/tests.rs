use super::*;
use work_core::components::editor::{Edit, Span};

fn item(kind: Kind) -> Item {
    Item {
        kind,
        title: "提示".into(),
        detail: None,
        path: None,
        range: Some(Span { start: 0, end: 3 }),
        text: None,
        language: None,
        style: None,
        edits: vec![],
    }
}

#[test]
fn only_explicit_host_actions_review_or_navigate() {
    use Kind::*;
    for kind in [Formatting, Completion, InlineCompletion, QuickFix, Rename] {
        assert_eq!(action(kind), Some(Action::Review));
    }
    for kind in [
        Definition,
        References,
        DocumentSymbol,
        WorkspaceSymbol,
        DocumentLink,
    ] {
        assert_eq!(action(kind), Some(Action::Navigate));
    }
    for kind in [
        Hover,
        Diagnostic,
        SemanticToken,
        InlayHint,
        CodeLens,
        Fold,
        Diff,
        VirtualDocument,
        FileIcon,
        Language,
    ] {
        assert_eq!(action(kind), None);
    }
    let mut warning = item(Diagnostic);
    warning.style = Some("warning".into());
    assert_eq!(label(&warning, Locale::ZhCn), "警告");
    assert_eq!(label(&warning, Locale::EnUs), "Warning");
}

#[test]
fn utf8_marks_are_relative_to_one_line_and_bounded() {
    let source = "x\nlet 果 = 3;\nother";
    let mut token = item(Kind::SemanticToken);
    token.range = Some(Span { start: 6, end: 9 });
    let (text, highlight) = preview::excerpt(&token, source).unwrap();
    assert_eq!(text, "let 果 = 3;");
    assert_eq!(&text[highlight], "果");
    token.kind = Kind::InlayHint;
    assert_eq!(
        preview::excerpt(&token, source).unwrap().0,
        "let 果 提示 = 3;"
    );
    token.kind = Kind::Fold;
    assert_eq!(preview::excerpt(&token, source).unwrap().0, "果");
    for (start, end) in [(7, 9), (9, 6), (6, u32::MAX)] {
        token.range = Some(Span { start, end });
        assert!(preview::excerpt(&token, source).is_none());
    }
    let long = "果".repeat(5000);
    token.range = Some(Span {
        start: 0,
        end: long.len() as u32,
    });
    let truncated = preview::excerpt(&token, &long).unwrap().0;
    assert!(truncated.ends_with('…') && truncated.len() < long.len());
}

#[test]
fn inline_preview_checks_expected_text_and_target_before_using_the_source() {
    let mut completion = item(Kind::InlineCompletion);
    completion.range = None;
    completion.edits.push(Edit {
        path: None,
        range: Span { start: 4, end: 5 },
        expected: "a".into(),
        text: "种子".into(),
    });
    assert_eq!(preview::local_span(&completion, "a.rs"), Some(4..5));
    let (snippet, mark) = preview::excerpt(&completion, "let a;").unwrap();
    assert_eq!(snippet, "let 种子;");
    assert_eq!(&snippet[mark], "种子");
    assert!(preview::excerpt(&completion, "let b;").is_none());
    completion.edits[0].path = Some("b.rs".into());
    assert_eq!(preview::local_span(&completion, "a.rs"), None);
    let mut link = item(Kind::DocumentLink);
    link.path = Some("https://invalid.example".into());
    assert_eq!(preview::local_span(&link, "a.rs"), None);
}

#[test]
fn diff_lines_keep_byte_offsets_and_theme_colors() {
    let text = "--- a\n+++ b\n@@\n-旧\n unchanged\n+新";
    for dark in [false, true] {
        let p = Palette::from_theme(crate::theme::preset("codex").unwrap(), dark, false);
        let marks = preview::diff_highlights(text, p);
        assert_eq!(marks.len(), 5);
        for (index, line, color) in [
            (0, "--- a", p.selected_bg),
            (3, "-旧", p.diff_remove_bg),
            (4, "+新", p.diff_add_bg),
        ] {
            let (range, style) = &marks[index];
            assert_eq!(&text[range.clone()], line);
            assert_eq!(style.background_color, Some(color));
        }
    }
}

#[cfg(feature = "ui-tests")]
#[gpui::test]
fn narrow_suggestions_have_independent_disclosures_and_no_initial_focus(
    cx: &mut gpui::TestAppContext,
) {
    struct View;
    impl gpui::Render for View {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let palette = Palette::from_theme(crate::theme::preset("codex").unwrap(), false, false);
            div().size_full().flex().flex_col().children(
                [Kind::Fold, Kind::VirtualDocument]
                    .into_iter()
                    .enumerate()
                    .map(|(index, kind)| {
                        let mut entry = item(kind);
                        if kind == Kind::VirtualDocument {
                            entry.range = None;
                            entry.text = Some("[plain](https://invalid.example)\n".repeat(100));
                        }
                        div()
                            .id(("editor-service-entry", index))
                            .min_w_0()
                            .child(Suggestion {
                                index,
                                item: entry,
                                line: (index == 0).then_some(1),
                                source: "果".into(),
                                locale: Locale::EnUs,
                                palette,
                                keyboard: true,
                                button: None,
                            })
                    }),
            )
        }
    }
    cx.update(gpui_component::init);
    let (_, cx) = cx.add_window_view(|_, _| View);
    cx.simulate_resize(gpui::size(px(240.), px(400.)));
    cx.run_until_parked();
    assert!(cx.update(|window, cx| window.focused(cx).is_none()));
    assert!(cx.debug_bounds("editor-service-code-0").is_none());
    for selector in ["editor-service-toggle-0", "editor-service-toggle-1"] {
        let bounds = cx.debug_bounds(selector).unwrap();
        cx.simulate_click(bounds.center(), Default::default());
        cx.run_until_parked();
    }
    assert!(cx.debug_bounds("editor-service-code-0").is_some());
    let pane = cx.debug_bounds("editor-service-code-1").unwrap();
    assert!(pane.size.width <= px(240.) && pane.size.height < px(400.));
    let close = cx.debug_bounds("editor-service-toggle-0").unwrap();
    cx.simulate_click(close.center(), Default::default());
    cx.run_until_parked();
    // The second row must move back up by the height of the folded code.
    let visible = cx.debug_bounds("editor-service-code-1").unwrap();
    assert!(visible.origin.y < pane.origin.y);
    cx.simulate_click(close.center(), Default::default());
    cx.run_until_parked();
    assert_eq!(
        cx.debug_bounds("editor-service-code-1").unwrap().origin.y,
        pane.origin.y
    );
}

#[cfg(feature = "ui-tests")]
#[gpui::test]
fn legacy_grants_and_uninstall_never_mount_a_suggestion(cx: &mut gpui::TestAppContext) {
    use crate::shell::{
        desktop_plugins::Store,
        project_files::{
            Contents, Route, Tab,
            plugin_slots::tests::{catalog_with_outlets, fixture},
        },
    };
    let root = tempfile::tempdir().unwrap();
    let (view, cx) = fixture(cx, root.path());
    cx.update(|_, cx| {
        view.update(cx, |shell, cx| {
            shell.files.tab = Tab::Files;
            shell.files.route = Some(Route::Source("main.rs".into()));
            shell.files.result = Some(Ok(Contents::Source(work_client::FileContent {
                path: "main.rs".into(),
                content: "fn main() {}".into(),
            })));
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("sidebar-code-editor").is_some());
    assert!(cx.debug_bounds("editor-services").is_none());
    for store in [
        catalog_with_outlets(&[], &[]),
        Store::default(),
        catalog_with_outlets(&[work_plugin_api::TAKE_UI_ACTION], &[]),
    ] {
        cx.update(|_, cx| {
            view.update(cx, |shell, cx| {
                shell.desktop_plugins.set_archives(store);
                assert!(shell.editor_service_view(cx).is_none());
                cx.notify();
            })
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("editor-services").is_none());
    }
}

#[test]
fn ghost_suffix_is_one_exact_extension_of_the_current_utf8_line() {
    let source = "fn\n果\nnext";
    let mut proposal = item(Kind::InlineCompletion);
    proposal.range = None;
    proposal.edits.push(Edit {
        path: None,
        range: Span { start: 6, end: 6 },
        expected: String::new(),
        text: "树".into(),
    });
    assert_eq!(ghost::suffix(&proposal, "a.rs", source, 6), Some("树"));
    assert_eq!(ghost::suffix(&proposal, "a.rs", "fn\n果", 6), Some("树"));
    assert!(ghost::suffix(&proposal, "a.rs", "fn\n果;", 6).is_none());
    assert!(ghost::suffix(&proposal, "a.rs", source, 3).is_none());
    proposal.kind = Kind::Completion;
    proposal.edits[0].range.start = 3;
    proposal.edits[0].expected = "果".into();
    proposal.edits[0].text = "果树".into();
    assert_eq!(ghost::suffix(&proposal, "a.rs", source, 6), Some("树"));
    assert!(ghost::suffix(&proposal, "a.rs", "fn\n花", 6).is_none());
    proposal.edits[0].range.start = 4;
    assert!(ghost::suffix(&proposal, "a.rs", source, 6).is_none());
    proposal.edits[0].range.start = 3;
    for changed in [
        "新树",
        "果",
        "果 ",
        "果\n命令",
        "果\r树",
        "果\t树",
        "果\u{2028}树",
    ] {
        proposal.edits[0].text = changed.into();
        assert!(ghost::suffix(&proposal, "a.rs", source, 6).is_none());
    }
    proposal.edits[0].text = "果树".into();
    proposal.edits[0].path = Some("b.rs".into());
    assert!(ghost::suffix(&proposal, "a.rs", source, 6).is_none());
    proposal.edits[0].path = Some("a.rs".into());
    proposal.kind = Kind::QuickFix;
    assert!(ghost::suffix(&proposal, "a.rs", source, 6).is_none());
    proposal.kind = Kind::InlineCompletion;
    proposal.edits.push(proposal.edits[0].clone());
    assert!(ghost::suffix(&proposal, "a.rs", source, 6).is_none());
}

#[cfg(feature = "ui-tests")]
#[gpui::test]
fn restoring_selection_cannot_revive_a_pending_editor_reference(cx: &mut gpui::TestAppContext) {
    use crate::shell::project_files::{Contents, Tab, plugin_slots::tests::fixture};
    use gpui::Focusable;
    let project = tempfile::tempdir().unwrap();
    let (view, cx) = fixture(cx, project.path());
    let source = "let 果 = 3;";
    cx.update(|window, cx| {
        view.update(cx, |shell, cx| {
            window.activate_window();
            shell.files.tab = Tab::Files;
            let project = shell.snapshot.projects[0].id.clone();
            shell.open_tool_source(&project, "main.rs", None, window, cx);
            shell.files.pending = None;
            shell.files.result = Some(Ok(Contents::Source(work_client::FileContent {
                path: "main.rs".into(),
                content: source.into(),
            })));
            shell.sync_source_editor(window, cx);
            shell
                .plugin_editor()
                .unwrap()
                .0
                .input
                .focus_handle(cx)
                .focus(window);
            cx.notify();
        });
    });
    cx.run_until_parked();
    let stamp = |cx: &mut gpui::VisualTestContext| {
        cx.update(|_, cx| {
            let shell = view.read(cx);
            let (doc, _) = shell.plugin_editor().unwrap();
            assert_eq!(doc.selection, Some(0..source.len()));
            assert_eq!(doc.value.as_ref(), source);
            shell.editor_stamp("main.rs", cx).unwrap()
        })
    };
    cx.simulate_keystrokes("secondary-a");
    let original = stamp(cx);
    assert!(original == stamp(cx));
    cx.simulate_keystrokes("left");
    cx.simulate_keystrokes("secondary-a");
    assert!(original != stamp(cx));
    assert!(cx.debug_bounds("editor-ghost-source").is_none());
}
