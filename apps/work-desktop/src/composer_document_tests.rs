//! Session actions in the composer, message toolbar and document preview.
use super::{Shell, mermaid::DIAGRAM_FIXTURE};
use crate::{
    Workbench,
    data::{Node, Snapshot},
    shell::{desktop_plugins::Store, document_preview::Format},
};
use gpui::{Context, Entity, Window, div, prelude::*, px};
use serde_json::json;
use std::sync::Arc;
use work_plugin_api::UiSlot;

fn tools() -> Store {
    let mut entries = vec![
        json!({"type":"ui", "slot":"inspector.tabs", "scope":"session", "id":"panel", "title":"Inspect"}),
    ];
    for (id, slot) in [
        ("diagram", UiSlot::MarkdownDiagramActions),
        ("table", UiSlot::DocumentTableActions),
        ("agent", UiSlot::ComposerAgentActions),
        ("feedback", UiSlot::ComposerFeedbackActions),
    ] {
        entries.push(
            json!({"type":"ui", "slot":slot, "scope":"session", "id":id, "title":id,
            "action":{"type":"openPanel", "target":"panel"}}),
        );
    }
    let store = Store(
        serde_json::from_value(json!({"records":[{
            "manifest":{"schemaVersion":2, "id":"test.tools", "name":"Tools", "version":"1.0.0",
                        "engines":{"work":"*"}, "contributions":entries},
            "enabled":true, "sha256":"a".repeat(64)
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
fn diagram_toolbar_opens_the_panel_and_preserves_feedback(cx: &mut gpui::TestAppContext) {
    let _fixture = DIAGRAM_FIXTURE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let root = tempfile::tempdir().unwrap();
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::updates::Updates::initialize(vec![], cx);
    });
    let (_, cx) = cx.add_window_view(|window, cx| {
        let mut snapshot = Snapshot::fixture();
        snapshot.history = Arc::new(Vec::new());
        snapshot.blocks = vec![work_core::MessageBlock::Text {
            id: "reply".into(),
            text: "```Mermaid\ngraph TD\nA-->B\n```".into(),
        }];
        let view = cx.new(|cx| Shell::new(snapshot, None, window.appearance(), cx));
        crate::prepare_node_view(&view, window, cx, false);
        view.update(cx, |shell, _| {
            shell.desktop_plugins.set_archives(tools());
            let key = shell.draft_key();
            assert!(
                shell
                    .drafts
                    .edit(key)
                    .add_page_feedback("private location".into(), "draft")
            );
        });
        Workbench::root(view, window, cx)
    });
    cx.simulate_resize(gpui::size(px(1280.), px(900.)));
    cx.run_until_parked();
    let view = cx.update(|window, cx| {
        Workbench::from_window(window, cx)
            .unwrap()
            .read(cx)
            .active()
    });
    let feedback = cx
        .debug_bounds("plugin-action/composer.feedback.actions/test.tools/feedback")
        .unwrap();
    assert!(feedback.size.width > px(0.));
    let picker = cx.debug_bounds("composer-picker").unwrap();
    cx.simulate_click(picker.center(), Default::default());
    cx.run_until_parked();
    let action = cx
        .debug_bounds("plugin-action/composer.agent.actions/test.tools/agent")
        .unwrap();
    let menu = cx.debug_bounds("composer-picker-menu").unwrap();
    assert!(action.size.width > px(0.) && menu.contains(&action.center()));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.update(|_, cx| {
        view.update(cx, |shell, cx| {
            assert!(shell.plugin_ui.inspector.is_none());
            shell.node = Some(Node::share_test_node(root.path()));
            shell.repaint_transcript(cx);
            cx.notify();
        })
    });
    cx.run_until_parked();
    let action = cx
        .debug_bounds("plugin-action/markdown.diagram.actions/test.tools/diagram")
        .unwrap();
    let copy = cx.debug_bounds("copy-code").unwrap();
    assert!(action.size.width > px(0.) && action.right() <= copy.left());
    cx.simulate_click(action.center(), Default::default());
    cx.run_until_parked();
    cx.update(|_, cx| {
        let shell = view.read(cx);
        assert!(shell.plugin_ui.inspector.is_some());
        let feedback = &shell.drafts.get(&shell.draft_key()).unwrap().feedback;
        assert_eq!(feedback.len(), 1);
        assert_eq!(feedback[0].comment, "draft");
    });
}

#[gpui::test]
fn table_outlet_resolves_the_owning_shell_without_an_active_workbench(
    cx: &mut gpui::TestAppContext,
) {
    struct Preview(Entity<Shell>);
    impl gpui::Render for Preview {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let doc = Format::Table(b'\t').present("a\tb\n1\t2", |_| None);
            div().size_full().flex().flex_col().child(
                self.0
                    .read(cx)
                    .document_preview("readonly-file-preview", &doc),
            )
        }
    }
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::updates::Updates::initialize(vec![], cx);
    });
    let (_, cx) = cx.add_window_view(|window, cx| {
        let shell = cx.new(|cx| {
            let mut shell = Shell::new(Snapshot::fixture(), None, window.appearance(), cx);
            shell.desktop_plugins.set_archives(tools());
            shell
        });
        gpui_component::Root::new(cx.new(|_| Preview(shell)), window, cx)
    });
    cx.simulate_resize(gpui::size(px(480.), px(320.)));
    cx.run_until_parked();
    let action = cx
        .debug_bounds("plugin-action/document.table.actions/test.tools/table")
        .unwrap();
    assert!(action.size.width > px(0.) && action.size.height > px(0.));
}
