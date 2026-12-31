//! Offline coverage of the composer picker and both provider management paths.
use super::*;
use crate::{
    Workbench,
    data::{Node, Snapshot},
    shell::desktop_plugins::Store,
};
use serde_json::json;
use work_plugin_api::UiSlot;

const CARD: [UiSlot; 2] = [UiSlot::ProviderCardActions, UiSlot::ProviderCardDecorations];
const DETAIL: [UiSlot; 2] = [
    UiSlot::ProviderDetailSections,
    UiSlot::ProviderUsageProviders,
];
const MODEL: [UiSlot; 3] = [
    UiSlot::ModelRowActions,
    UiSlot::ModelRowDecorations,
    UiSlot::ModelBenchmarkActions,
];
const PICKER: [UiSlot; 2] = [UiSlot::ModelPickerSections, UiSlot::ModelRoutingProviders];

fn store() -> Store {
    let mut contributions = vec![json!({
        "type":"ui", "id":"panel", "slot":"inspector.tabs", "scope":"device", "title":"Model tools"
    })];
    for (i, slot) in CARD
        .into_iter()
        .chain(DETAIL)
        .chain(MODEL)
        .chain(PICKER)
        .chain([UiSlot::ComposerModelActions])
        .enumerate()
    {
        contributions.push(json!({
            "type":"ui", "id":format!("tool-{i}"), "slot":slot, "scope":"device",
            "title":format!("M{i}"), "action":{"type":"openPanel", "target":"panel"}
        }));
    }
    let store = Store(serde_json::from_value(json!({"records":[{
        "manifest":{"schemaVersion":2, "id":"model-tools", "name":"Model tools", "version":"1.0.0",
            "engines":{"work":"*"}, "contributions":contributions},
        "enabled":true, "sha256":"a".repeat(64)
    }]})).unwrap());
    store.records()[0]
        .manifest
        .validate(crate::shell::desktop_plugins::HOST_VERSION)
        .unwrap();
    store
}

fn fixture(cx: &mut gpui::TestAppContext) -> &mut gpui::VisualTestContext {
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::updates::Updates::initialize(vec![], cx);
    });
    let (_, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| {
            let mut shell = Shell::new(Snapshot::fixture(), None, window.appearance(), cx);
            shell.desktop_plugins.set_archives(store());
            shell
        });
        crate::prepare_node_view(&view, window, cx, false);
        Workbench::root(view, window, cx)
    });
    cx.simulate_resize(gpui::size(px(1280.), px(900.)));
    cx.run_until_parked();
    cx
}

fn assert_visible(cx: &mut gpui::VisualTestContext, slots: impl IntoIterator<Item = UiSlot>) {
    for slot in slots {
        let bounds = cx
            .debug_bounds(slot.wire_name())
            .unwrap_or_else(|| panic!("missing {slot:?}"));
        assert!(
            bounds.size.width > px(0.) && bounds.size.height > px(0.),
            "{slot:?}"
        );
    }
}

#[gpui::test]
fn routing_suggestion_opens_panel_only_on_click_and_never_queues_a_model(
    cx: &mut gpui::TestAppContext,
) {
    let cx = fixture(cx);
    let view = cx.update(|window, cx| {
        Workbench::from_window(window, cx)
            .unwrap()
            .read(cx)
            .active()
    });
    assert_visible(cx, [UiSlot::ComposerModelActions]);
    assert!(
        cx.debug_bounds(UiSlot::ModelRoutingProviders.wire_name())
            .is_none()
    );
    let picker = cx.debug_bounds("composer-picker").unwrap();
    cx.simulate_click(picker.center(), Default::default());
    cx.run_until_parked();
    assert_visible(cx, PICKER);
    let session = cx.update(|_, cx| {
        let shell = view.read(cx);
        assert!(shell.plugin_ui.inspector.is_none());
        assert!(!shell.composer.config.has_pending_choices(shell.session));
        shell.session
    });
    let route = cx
        .debug_bounds(UiSlot::ModelRoutingProviders.wire_name())
        .unwrap();
    cx.simulate_click(route.center(), Default::default());
    cx.run_until_parked();
    cx.update(|_, cx| {
        let shell = view.read(cx);
        assert!(shell.plugin_ui.inspector.is_some());
        assert_eq!(shell.session, session);
        assert!(!shell.composer.config.has_pending_choices(session));
    });
}

#[gpui::test]
fn provider_card_and_saved_model_outlets_follow_the_open_provider(cx: &mut gpui::TestAppContext) {
    let cx = fixture(cx);
    let view = cx.update(|window, cx| {
        Workbench::from_window(window, cx)
            .unwrap()
            .read(cx)
            .active()
    });
    cx.update(|window, cx| {
        view.update(cx, |shell, cx| {
            shell.open_provider_settings(window, cx);
            shell.node = Some(Node::column_test_node());
            shell.observe_remote_health(true, shell.remote_health_revision(), cx);
            // The offline catalog bypasses read_provider_catalog, which creates both inputs.
            for field in [ProviderSearch::Models,ProviderSearch::Directory]{shell.provider_settings.init_search(field,cx);}
            shell.provider_settings.catalog = Some(Ok(serde_json::from_value(json!({
                "revision":"saved", "providers":[{
                    "id":"openai", "configured":true, "configKeyPresent":false,"storedCredential":"none",
                    "definition":{"id":"openai", "api":"openai-responses", "baseUrl":"https://example.test",
                                  "models":[{"id":"gpt-4o"}]}
                }]
            })).unwrap()));
            shell.provider_settings.reveal_provider("openai".into());
            cx.notify();
        });
    });
    cx.run_until_parked();
    assert_visible(cx, CARD.into_iter().chain(MODEL));
    for writable in [true, false] {
        cx.update(|window, cx| {
            view.update(cx, |shell, cx| {
                shell.provider_settings.leave();
                shell.provider_settings.needs_refresh = !writable;
                shell.open_provider_management("openai", window, cx);
                assert_eq!(
                    matches!(
                        shell.provider_settings.definition,
                        Some(definition::Editor::Definition(_))
                    ),
                    writable
                );
            });
        });
        cx.run_until_parked();
        assert_visible(cx, DETAIL.into_iter().chain(MODEL));
    }
}
