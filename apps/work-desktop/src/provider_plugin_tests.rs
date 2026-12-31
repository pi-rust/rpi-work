//! Offline coverage of the composer picker and both provider management paths.
use super::*;
use crate::{
    Workbench,
    data::{Node, Snapshot},
    shell::desktop_plugins::Store,
};
use serde_json::json;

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

const EXTENSIONS: [UiSlot; 8] = [
    UiSlot::ModelPickerHeader,
    UiSlot::ModelPickerFooter,
    UiSlot::ModelParametersSections,
    UiSlot::ModelCostItems,
    UiSlot::ProviderRowActions,
    UiSlot::ProviderStatusItems,
    UiSlot::ProviderHealthActions,
    UiSlot::ProviderSetupProviders,
];

fn store(revision: u64, enabled: bool) -> Store {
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
    for slot in EXTENSIONS {
        let mut entry = json!({
            "type":"ui", "id":slot.wire_name().replace('.', "-"), "slot":slot, "scope":"device",
            "title":"Tool", "action":{"type":"openPanel", "target":"panel"}
        });
        if slot == UiSlot::ModelCostItems {
            entry["component"] =
                json!({"kind":"metric", "label":"Estimated cost", "value":"Unknown"});
        }
        contributions.push(entry);
    }
    // The published aliases resolve to the same controls as the original names.
    if revision > 1 {
        for entry in &mut contributions {
            if entry["slot"] == UiSlot::ModelRowDecorations.wire_name() {
                entry["slot"] = json!("model.row.badges");
            } else if entry["slot"] == UiSlot::ProviderDetailSections.wire_name() {
                entry["slot"] = json!("provider.details.sections");
            }
        }
    }
    let store = Store(serde_json::from_value(json!({"revision":revision,"records":[{
        "manifest":{"schemaVersion":2, "id":"model-tools", "name":"Model tools", "version":"1.0.0",
            "engines":{"work":"*"}, "contributions":contributions},
        "enabled":enabled, "sha256":"a".repeat(64)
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
            shell.desktop_plugins.set_archives(store(1, true));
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

fn open_catalog(cx: &mut gpui::VisualTestContext) -> gpui::Entity<Shell> {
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
            shell.provider_settings.catalog_node = Some(shell.navigation_node_key());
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
    view
}

#[gpui::test]
fn provider_card_and_saved_model_outlets_follow_the_open_provider(cx: &mut gpui::TestAppContext) {
    let cx = fixture(cx);
    let view = open_catalog(cx);
    assert_visible(cx, CARD.into_iter().chain(MODEL));
    cx.update(|_, cx| {
        view.update(cx, |shell, cx| {
            shell.desktop_plugins.set_archives(store(2, true));
            cx.notify();
        })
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
        assert_eq!(
            cx.debug_bounds(UiSlot::ProviderHealthActions.wire_name())
                .is_some(),
            writable
        );
    }
}

fn click(cx: &mut gpui::VisualTestContext, selector: &'static str) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("missing {selector}"));
    cx.simulate_click(bounds.center(), Default::default());
    cx.run_until_parked();
}

fn picker_extension(cx: &mut gpui::TestAppContext, target: UiSlot) {
    let cx = fixture(cx);
    let view = cx.update(|window, cx| {
        Workbench::from_window(window, cx)
            .unwrap()
            .read(cx)
            .active()
    });
    click(cx, "composer-picker");
    let header = cx
        .debug_bounds(UiSlot::ModelPickerHeader.wire_name())
        .unwrap();
    let menu = cx.debug_bounds("composer-picker-menu").unwrap();
    let footer = cx
        .debug_bounds(UiSlot::ModelPickerFooter.wire_name())
        .unwrap();
    assert!(header.bottom() <= menu.top() && footer.top() >= menu.bottom());
    let session = cx.update(|_, cx| {
        let shell = view.read(cx);
        assert!(shell.plugin_ui.inspector.is_none());
        assert!(shell.model_outlet_current(target, shell.composer_model_key()));
        assert!(!shell.model_outlet_current(target, Some("private@example.test")));
        shell.session
    });
    click(cx, target.wire_name());
    cx.update(|_, cx| {
        let shell = view.read(cx);
        assert!(shell.plugin_ui.inspector.is_some());
        assert!(!shell.composer.config.menu_open());
        assert!(!shell.model_outlet_current(target, shell.composer_model_key()));
        assert_eq!(shell.session, session);
        assert!(!shell.composer.config.has_pending_choices(session));
    });
}

#[gpui::test]
fn picker_header_opens_without_selecting(cx: &mut gpui::TestAppContext) {
    picker_extension(cx, UiSlot::ModelPickerHeader);
}

#[gpui::test]
fn picker_footer_opens_without_selecting(cx: &mut gpui::TestAppContext) {
    picker_extension(cx, UiSlot::ModelPickerFooter);
}

#[gpui::test]
fn picker_disable_and_reinstall_discard_the_previous_gesture(cx: &mut gpui::TestAppContext) {
    let cx = fixture(cx);
    let view = cx.update(|window, cx| {
        Workbench::from_window(window, cx)
            .unwrap()
            .read(cx)
            .active()
    });
    click(cx, "composer-picker");
    let key = UiSlot::ModelPickerHeader.wire_name();
    let position = cx.debug_bounds(key).unwrap().center();
    cx.simulate_mouse_down(position, gpui::MouseButton::Left, Default::default());
    for (revision, enabled) in [(2, false), (3, true)] {
        cx.update(|_, cx| {
            view.update(cx, |shell, cx| {
                shell.desktop_plugins.set_archives(store(revision, enabled));
                cx.notify();
            })
        });
        cx.run_until_parked();
        cx.update(|_, cx| {
            view.update(cx, |shell, cx| {
                assert_eq!(shell.has_plugin_slot(UiSlot::ModelPickerHeader), enabled);
                assert_eq!(
                    shell
                        .model_outlet(UiSlot::ModelPickerHeader, shell.composer_model_key(), cx)
                        .is_some(),
                    enabled
                );
                assert!(shell.composer.config.menu_open());
            })
        });
        assert!(cx.debug_bounds("composer-picker-menu").is_some());
    }
    cx.simulate_mouse_up(position, gpui::MouseButton::Left, Default::default());
    cx.run_until_parked();
    cx.update(|_, cx| assert!(view.read(cx).plugin_ui.inspector.is_none()));
    click(cx, key);
    cx.update(|_, cx| assert!(view.read(cx).plugin_ui.inspector.is_some()));
}

fn open_provider_tool(cx: &mut gpui::TestAppContext, slot: UiSlot, selector: &'static str) {
    let cx = fixture(cx);
    let view = open_catalog(cx);
    let key = cx.update(|window, cx| {
        view.update(cx, |shell, cx| {
            let key = match slot {
                UiSlot::ProviderRowActions | UiSlot::ProviderStatusItems => Some("openai"),
                UiSlot::ProviderSetupProviders => {
                    shell.open_provider_directory(window, cx);
                    None
                }
                UiSlot::ProviderHealthActions => {
                    shell.open_provider_management("openai", window, cx);
                    Some("openai")
                }
                UiSlot::ModelParametersSections | UiSlot::ModelCostItems => {
                    shell.edit_saved_provider_model("openai", 0, window, cx);
                    Some("gpt-4o")
                }
                _ => unreachable!(),
            };
            assert!(shell.model_outlet_current(slot, key));
            assert!(!shell.model_outlet_current(slot, Some("https://example.test")));
            assert!(shell.plugin_ui.inspector.is_none());
            assert!(!shell.provider_settings.definition_dirty());
            key
        })
    });
    cx.run_until_parked();
    assert_visible(cx, [slot]);
    if slot == UiSlot::ModelCostItems {
        assert!(
            cx.debug_bounds("plugin-component/model-tools/model-cost-items")
                .is_some()
        );
    }
    click(cx, selector);
    cx.update(|_, cx| {
        let shell = view.read(cx);
        assert!(shell.plugin_ui.inspector.is_some());
        assert!(!shell.model_settings_open());
        assert!(!shell.model_outlet_current(slot, key));
        assert!(!shell.provider_settings.writing);
        assert!(!shell.composer.config.has_pending_choices(shell.session));
    });
}

macro_rules! provider_click_test {
    ($test:ident, $slot:ident, $name:literal, $id:literal) => {
        #[gpui::test]
        fn $test(cx: &mut gpui::TestAppContext) {
            open_provider_tool(
                cx,
                UiSlot::$slot,
                concat!("plugin-action/", $name, "/model-tools/", $id),
            );
        }
    };
}
provider_click_test!(
    provider_row_opens,
    ProviderRowActions,
    "provider.row.actions",
    "provider-row-actions"
);
provider_click_test!(
    provider_status_opens,
    ProviderStatusItems,
    "provider.status.items",
    "provider-status-items"
);
provider_click_test!(
    provider_setup_opens,
    ProviderSetupProviders,
    "provider.setup.providers",
    "provider-setup-providers"
);
provider_click_test!(
    provider_health_opens,
    ProviderHealthActions,
    "provider.health.actions",
    "provider-health-actions"
);
provider_click_test!(
    model_parameters_open,
    ModelParametersSections,
    "model.parameters.sections",
    "model-parameters-sections"
);
provider_click_test!(
    model_cost_opens,
    ModelCostItems,
    "model.cost.items",
    "model-cost-items"
);

#[gpui::test]
fn provider_tools_reject_filtered_rows_and_unconfirmed_catalogs(cx: &mut gpui::TestAppContext) {
    let cx = fixture(cx);
    let view = open_catalog(cx);
    let slot = UiSlot::ProviderRowActions;
    cx.update(|_, cx| {
        view.update(cx, |shell, cx| {
            assert!(shell.model_outlet_current(slot, Some("openai")));
            shell
                .provider_settings
                .search_input_mut(ProviderSearch::Models)
                .unwrap()
                .set_value("no-such-model");
            assert!(!shell.model_outlet_current(slot, Some("openai")));
            shell.provider_settings.reveal_provider("openai".into());
            shell.provider_settings.catalog_node = Some("another-node".into());
            assert!(!shell.model_outlet_current(slot, Some("openai")));
            shell.provider_settings.catalog_node = Some(shell.navigation_node_key());
            shell.provider_settings.needs_refresh = true;
            assert!(!shell.model_outlet_current(slot, Some("openai")));
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds(slot.wire_name()).is_none());
    assert_visible(cx, CARD);
}

#[gpui::test]
fn opening_model_tools_respects_unsaved_changes(cx: &mut gpui::TestAppContext) {
    let cx = fixture(cx);
    let view = open_catalog(cx);
    cx.update(|window, cx| {
        view.update(cx, |shell, cx| {
            shell.edit_saved_provider_model("openai", 0, window, cx);
            shell
                .provider_settings
                .definition_input_mut(DefinitionField::ModelName)
                .set_value("Uncommitted");
            assert!(shell.provider_settings.definition_dirty());
            cx.notify();
        })
    });
    cx.run_until_parked();
    click(
        cx,
        "plugin-action/model.parameters.sections/model-tools/model-parameters-sections",
    );
    cx.update(|_, cx| {
        let shell = view.read(cx);
        assert!(shell.plugin_ui.inspector.is_none());
        assert!(shell.provider_settings.discard_confirmation);
        assert!(shell.provider_settings.definition_dirty());
        assert!(!shell.model_outlet_current(UiSlot::ModelParametersSections, Some("gpt-4o")));
    });
}
