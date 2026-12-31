use super::*;
use work_core::components::editor::Span;

fn edit(start: u32, expected: &str, text: &str) -> ServiceEdit {
    ServiceEdit {
        path: None,
        range: Span {
            start,
            end: start + expected.len() as u32,
        },
        expected: expected.to_owned(),
        text: text.to_owned(),
    }
}

#[test]
fn unordered_utf8_edits_preserve_gaps_and_show_each_touched_line() {
    let before = "prefix\n🍎 old old\nuntouched\nlast";
    let first = before.find("old").unwrap() as u32;
    let last = before.find("last").unwrap() as u32;
    let mut preview = String::new();
    let patch = plan::prepare(
        before,
        false,
        &mut [
            &edit(last, "last", "尾"),
            &edit(first + 4, "old", "new"),
            &edit(first, "old", "新\n行"),
        ],
        &mut preview,
    )
    .unwrap();
    assert_eq!(patch.after, "prefix\n🍎 新\n行 new\nuntouched\n尾");
    assert_eq!(patch.bytes, first as usize..before.len());
    let mut spliced = before.to_string();
    spliced.replace_range(patch.bytes, &patch.after[patch.replacement]);
    assert_eq!(spliced, patch.after);
    assert_eq!(
        preview,
        "- 2 \"🍎 old old\\n\"\n+ 2 \"🍎 新\\n\"\n+ 3 \"行 new\\n\"\n- 4 \"last\"\n+ 5 \"尾\"\n"
    );
}

#[test]
fn stale_misaligned_duplicate_and_oversize_edits_fail_closed() {
    let invalid = |edits: &mut [&ServiceEdit]| {
        plan::prepare("🍎abc", false, edits, &mut String::new()).is_none()
    };
    assert!(invalid(&mut []));
    assert!(invalid(&mut [&edit(1, "", "x")]));
    assert!(invalid(&mut [&edit(8, "", "x")]));
    assert!(invalid(&mut [&edit(4, "b", "x")]));
    assert!(invalid(&mut [&edit(4, "a", "a")]));
    assert!(invalid(&mut [&edit(4, "", "x"), &edit(4, "a", "y")]));
    assert!(invalid(&mut [&edit(4, "ab", "x"), &edit(5, "b", "y")]));
    assert!(invalid(&mut [&edit(4, "", "\0")]));
    let max = "\n".repeat(PROJECT_TEXT_MAX_BYTES / 2);
    assert!(plan::prepare(&max, true, &mut [&edit(0, "", "x")], &mut String::new()).is_none());
    assert!(plan::prepare(&max, false, &mut [&edit(0, "", "x")], &mut String::new()).is_some());
}

#[test]
fn preview_quotes_invisible_controls_and_pages_do_not_drop_text() {
    let before = format!("{}\t\u{202e}\n", "🌱".repeat(600));
    let mut preview = String::new();
    plan::prepare(&before, false, &mut [&edit(0, "", "+")], &mut preview).unwrap();
    assert!(!preview.contains(['\t', '\u{202e}']));
    let pages = plan::pages(&preview);
    assert!(pages.len() > 1);
    assert_eq!(pages.concat().replace('\n', ""), preview.replace('\n', ""));
}

#[cfg(feature = "ui-tests")]
mod ui {
    use super::*;
    use crate::shell::project_files::plugin_slots::tests::fixture;
    use work_core::components::editor::Offer;

    const SOURCE: &str = "🍎 old old\r\n";
    const OTHER: &str = "old\n";

    fn open(shell: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) -> Item {
        shell.files.tab = Tab::Files;
        let project = shell.snapshot.projects[0].id.clone();
        for (path, content) in [("b.rs", OTHER), ("a.rs", SOURCE)] {
            let tabs = shell.files.source_tabs.entry(project.clone()).or_default();
            tabs.paths.push(path.into());
            tabs.active = Some(path.into());
            shell.files.sequence += 1;
            shell.files.route = Some(Route::Source(path.into()));
            shell.files.result = Some(Ok(Contents::Source(work_client::FileContent {
                path: path.into(),
                content: content.into(),
            })));
            shell.sync_source_editor(window, cx);
        }
        let mut other = edit(0, "old", "新");
        other.path = Some("b.rs".into());
        Offer::parse(serde_json::json!({"reference":"test", "items":[{
            "kind":"rename", "title":"Rename", "edits":[other,edit(9,"old","新"),edit(5,"old","新")]
        }]}))
        .unwrap()
        .items
        .remove(0)
    }

    #[gpui::test]
    fn real_buffers_undo_without_saving_and_stale_secondary_blocks_batch(
        cx: &mut gpui::TestAppContext,
    ) {
        let root = tempfile::tempdir().unwrap();
        let (view, cx) = fixture(cx, root.path());
        let (a, b) = cx.update(|window, cx| {
            view.update(cx, |shell, cx| {
                let mut item = open(shell, window, cx);
                let a = shell.active_document_id().unwrap();
                let b = DocumentId {
                    path: "b.rs".into(),
                    project: a.project.clone(),
                };
                let review = Review::prepare(shell, &item, window, cx).unwrap();
                assert!(review.current(shell, window, cx));
                let detail = review.pages.join("\n");
                assert!(detail.contains("a.rs") && detail.contains("b.rs"));
                assert!(detail.contains("- 1 \"🍎 old old") && detail.contains("+ 1 \"🍎 新 新"));
                item.range = Some(Span { start: 1, end: 2 });
                assert!(Review::prepare(shell, &item, window, cx).is_none());
                item.range = None;
                let mut alias = edit(5, "old", "conflict");
                alias.path = Some("a.rs".into());
                item.edits.push(alias);
                assert!(Review::prepare(shell, &item, window, cx).is_none());
                item.edits.pop();
                item.kind = Kind::QuickFix;
                assert!(Review::prepare(shell, &item, window, cx).is_none());
                item.kind = Kind::Rename;
                item.edits[0].path = Some("closed.rs".into());
                assert!(Review::prepare(shell, &item, window, cx).is_none());
                item.edits[0].path = Some("b.rs".into());
                // The same plugin id, item and editor cannot inherit the old approval.
                shell.desktop_plugins.archives.0.revision += 1;
                assert!(!review.apply(shell, window, cx));
                let review = Review::prepare(shell, &item, window, cx).unwrap();
                shell.files.documents.get_mut(&b).unwrap().edit_revision += 1;
                assert!(!review.apply(shell, window, cx));
                let review = Review::prepare(shell, &item, window, cx).unwrap();
                shell.files.documents.get_mut(&b).unwrap().sha256.clear();
                assert!(!review.apply(shell, window, cx));
                assert!(Review::prepare(shell, &item, window, cx).is_none());
                shell.files.documents.get_mut(&b).unwrap().sha256 = digest(OTHER);
                assert_eq!(shell.files.documents[&a].content(), SOURCE);
                assert_eq!(
                    shell.files.documents[&a].input.read(cx).value().as_ref(),
                    "🍎 old old\n"
                );
                let review = Review::prepare(shell, &item, window, cx).unwrap();
                let local = shell.node.replace(Node::column_test_node());
                assert!(!review.apply(shell, window, cx));
                assert!(Review::prepare(shell, &item, window, cx).is_none());
                shell.node = local;
                // Reopening the same path with identical bytes changes the entity.
                shell.files.documents.remove(&a);
                shell.sync_source_editor(window, cx);
                assert!(!review.apply(shell, window, cx));
                let review = Review::prepare(shell, &item, window, cx).unwrap();
                assert!(review.current(shell, window, cx));
                assert!(review.apply(shell, window, cx));
                shell.files.documents[&a]
                    .input
                    .focus_handle(cx)
                    .focus(window);
                cx.notify();
                (a, b)
            })
        });
        cx.run_until_parked();
        cx.update(|_, cx| {
            let docs = &view.read(cx).files.documents;
            assert_eq!(docs[&a].content(), "🍎 新 新\r\n");
            assert_eq!(docs[&b].content(), "新\n");
            assert_eq!(docs[&a].sha256, digest(SOURCE));
            assert!(docs[&a].dirty() && docs[&b].dirty());
            assert!(docs[&a].saving.is_none() && docs[&b].saving.is_none());
        });
        cx.simulate_keystrokes("secondary-z");
        cx.update(|_, cx| {
            let docs = &view.read(cx).files.documents;
            assert_eq!(docs[&a].content(), SOURCE);
            assert!(!docs[&a].dirty() && docs[&b].dirty());
        });
    }

    #[gpui::test]
    fn no_grant_or_ime_cannot_apply_even_with_a_late_prompt_answer(cx: &mut gpui::TestAppContext) {
        let root = tempfile::tempdir().unwrap();
        let (view, cx) = fixture(cx, root.path());
        let (action, b) = cx.update(|window, cx| {
            view.update(cx, |shell, cx| {
                let item = open(shell, window, cx);
                let b = DocumentId {
                    path: "b.rs".into(),
                    project: shell.snapshot.projects[0].id.clone(),
                };
                let review = Review::prepare(shell, &item, window, cx).unwrap();
                assert!(!shell.editor_item_current("project-kit", &item, cx));
                shell.review_service_edits("project-kit", &item, window, cx);
                // Simulate an already displayed review outliving its permission.
                review.prompt(shell, "project-kit".into(), item, 0, window, cx);
                (shell.tr("应用到缓冲区", "Apply to Buffers"), b)
            })
        });
        assert!(cx.pending_prompt().unwrap().1.contains("b.rs"));
        cx.simulate_prompt_answer(action);
        cx.run_until_parked();
        cx.update(|window, cx| {
            view.update(cx, |shell, cx| {
                assert_eq!(shell.active_document().unwrap().0.content(), SOURCE);
                assert_eq!(shell.files.documents[&b].content(), OTHER);
                let scope = shell.file_plugin_scope().unwrap().clone();
                shell.files.documents[&b].input.update(cx, |input, cx| {
                    input.replace_and_mark_text_in_range(Some(0..3), "old", Some(0..3), window, cx);
                    assert!(input.marked_text_range(window, cx).is_some());
                });
                assert!(shell.service_revision(&b, &scope, window, cx).is_none());
            })
        });
    }
}
