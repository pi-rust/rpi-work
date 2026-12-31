//! Exercise the four composer outlets through the real workbench layout.

use super::*;
use crate::shell::{desktop_plugins::Store, workbench::Workbench};

fn composer_plugins() -> Store {
    let store = Store(
        serde_json::from_value(json!({"records":[{
            "manifest":{"schemaVersion":2,"id":"draft-tools","version":"1.0.0","name":"Draft tools",
                "engines":{"work":"*"},"contributions":[
                    {"type":"ui","id":"panel","slot":"inspector.tabs","scope":"session","title":"Tools"},
                    {"type":"ui","id":"context","slot":UiSlot::ComposerContextItems,"scope":"session","title":"Pick",
                        "action":{"type":"openPanel","target":"panel"}},
                    {"type":"ui","id":"stats","slot":UiSlot::ComposerDraftStatus,"scope":"session","title":"Draft"},
                    {"type":"ui","id":"file","slot":UiSlot::ComposerAttachmentActions,"scope":"session","title":"File",
                        "action":{"type":"openPanel","target":"panel"}},
                    {"type":"ui","id":"queue","slot":UiSlot::ComposerQueueActions,"scope":"session","title":"Task",
                        "action":{"type":"openPanel","target":"panel"}}
                ]},
            "enabled":true,"sha256":"b".repeat(64)
        }]}))
        .unwrap(),
    );
    store.records()[0]
        .manifest
        .validate(crate::shell::desktop_plugins::HOST_VERSION)
        .unwrap();
    store
}

#[gpui::test]
fn composer_slots_open_context_only_on_click_and_reject_stale_rows(cx: &mut gpui::TestAppContext) {
    let store = composer_plugins();
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::updates::Updates::initialize(vec![], cx);
    });
    let (_, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| {
            let mut shell = Shell::new(
                crate::data::Snapshot::fixture(),
                None,
                window.appearance(),
                cx,
            );
            shell.desktop_plugins.set_archives(store);
            shell
        });
        crate::prepare_node_view(&view, window, cx, false);
        Workbench::root(view, window, cx)
    });
    let view = cx.update(|window, cx| {
        Workbench::from_window(window, cx)
            .unwrap()
            .read(cx)
            .active()
    });
    let panel_selected = |shell: &Shell| {
        shell.desktop_plugin_panels()["panels"]
            .as_array()
            .unwrap()
            .iter()
            .any(|panel| {
                panel["plugin"] == "draft-tools"
                    && panel["panel"] == "panel"
                    && panel["selected"] == true
            })
    };
    let (attachment, queued, revision) = cx.update(|_, cx| {
        view.update(cx, |shell, cx| {
            let index = shell.session.unwrap();
            let key = shell.draft_key();
            let draft = shell.drafts.edit(key);
            draft.input.replace(None, "草稿🌱");
            draft.add_attachments(vec![Attachment::inline(
                "note.txt".into(),
                PromptBlock::Text {
                    text: "private attachment".into(),
                },
            )]);
            let attachment = draft.attachments[0].plugin_id(key).unwrap();
            let revision = draft.input.revision;
            shell.queue.push_deferred(
                index,
                QueuedMessage {
                    text: "private queue".into(),
                    attachments: vec![],
                },
                "Pending".into(),
                false,
                DeferredStage::Paused,
            );
            let queued = deferred_plugin_id(index, shell.queue.deferred[&index][0].id);
            cx.notify();
            (attachment, queued, revision)
        })
    });
    for width in [700., 1280.] {
        cx.simulate_resize(gpui::size(px(width), px(900.)));
        cx.run_until_parked();
        let composer = cx.debug_bounds("composer-content").unwrap();
        for selector in [
            "plugin-composer-context-items",
            "plugin-draft-status",
            "plugin-action/composer.attachment.actions/draft-tools/file",
            "plugin-action/composer.queue.actions/draft-tools/queue",
        ] {
            let bounds = cx.debug_bounds(selector).expect(selector);
            assert!(
                bounds.size.width > px(0.)
                    && bounds.left() >= composer.left()
                    && bounds.right() <= composer.right(),
                "{selector}"
            );
        }
    }
    cx.update(|_, cx| {
        let shell = view.read(cx);
        assert!(!panel_selected(shell));
        assert!(shell.plugin_queue_item_current(&queued));
        assert!(shell.plugin_draft_attachment_current(&attachment, 0, "note.txt"));
        assert!(!shell.plugin_draft_attachment_current(&attachment, 1, "note.txt"));
        assert!(!shell.plugin_draft_attachment_current(&attachment, 0, "other.txt"));
    });
    let button = cx
        .debug_bounds("plugin-composer-context-items-entries")
        .unwrap();
    cx.simulate_click(button.center(), Default::default());
    cx.run_until_parked();
    cx.update(|_, cx| {
        view.update(cx, |shell, _| {
            assert!(panel_selected(shell));
            let index = shell.session.unwrap();
            let key = shell.draft_key();
            let draft = shell.drafts.edit(key);
            assert_eq!(draft.input.text, "草稿🌱");
            assert_eq!(draft.input.revision, revision);
            assert!(!draft.pending().submitting);
            assert_eq!(draft.attachments.len(), 1);
            assert!(draft.references.is_empty());
            assert_eq!(shell.queue.local_count(index), 1);
            shell.session = None;
            assert!(!shell.plugin_queue_item_current(&queued));
            assert!(!shell.plugin_draft_attachment_current(&attachment, 0, "note.txt"));
            shell.session = Some(index);
            shell.queue.take_deferred(index, 0).unwrap();
            shell.drafts.edit(key).attachments.clear();
            assert!(!shell.plugin_queue_item_current(&queued));
            assert!(!shell.plugin_draft_attachment_current(&attachment, 0, "note.txt"));
        })
    });
}
