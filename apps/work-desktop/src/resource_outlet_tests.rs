//! Resource settings with an in-memory device plugin and synthetic node data.
use super::*;
use crate::shell::desktop_plugins::Store;
use gpui::{Entity, TestAppContext, VisualTestContext};
use serde_json::json;

pub(in crate::shell) fn fixture(
    cx: &mut TestAppContext,
) -> (Entity<Shell>, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::updates::Updates::initialize(vec![], cx);
    });
    let (_, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| {
            Shell::new(
                crate::data::Snapshot::fixture(),
                None,
                window.appearance(),
                cx,
            )
        });
        crate::prepare_node_view(&view, window, cx, false);
        crate::Workbench::root(view, window, cx)
    });
    cx.simulate_resize(gpui::size(px(1200.), px(1024.)));
    cx.run_until_parked();
    let view = cx.update(|window, cx| {
        crate::Workbench::from_window(window, cx)
            .unwrap()
            .read(cx)
            .active()
    });
    (view, cx)
}

pub(in crate::shell) fn plugin(slots: &[UiSlot]) -> Store {
    let mut contributions = vec![json!({"type":"ui", "slot":UiSlot::FloatingPanel,
        "scope":"device", "id":"panel", "title":"Inspector"})];
    for (index, slot) in slots.iter().enumerate() {
        contributions.push(json!({"type":"ui", "slot":slot, "scope":"device",
            "id":format!("entry-{index}"), "title":"Inspect", "action":{"type":"openPanel", "target":"panel"}}));
    }
    Store(
        serde_json::from_value(json!({"revision":1, "records":[{
            "enabled":true, "sha256":"b".repeat(64), "manifest":{
                "schemaVersion":2, "id":"test.resources", "name":"Resources", "version":"1.0.0",
                "engines":{"work":"*"}, "contributions":contributions
            }
        }]}))
        .unwrap(),
    )
}

#[gpui::test]
fn expanding_skill_bundle_mounts_skill_and_available_update_actions(cx: &mut gpui::TestAppContext) {
    check_installed_actions(cx, true);
}

#[gpui::test]
fn expanding_extension_omits_skill_and_unavailable_update_actions(cx: &mut gpui::TestAppContext) {
    check_installed_actions(cx, false);
}

fn check_installed_actions(cx: &mut TestAppContext, skill: bool) {
    const SLOTS: &[UiSlot] = &[
        UiSlot::ResourceCardActions,
        UiSlot::ResourceCardDecorations,
        UiSlot::ResourceUpdateActions,
        UiSlot::ResourceDetailSections,
        UiSlot::SkillPreviewActions,
        UiSlot::SkillTestActions,
        UiSlot::ExtensionDetailSections,
    ];
    let (view, cx) = fixture(cx);
    cx.update(|window, cx| {
        view.update(cx, |shell, cx| {
            shell.open_resource_catalog_settings(window, cx);
            shell.change_catalog_view(
                if skill {
                    ResourceTab::Skills
                } else {
                    ResourceTab::Extensions
                },
                false,
                false,
                cx,
            );
            shell.node = Some(crate::data::Node::column_test_node());
            let entry: PortalPackage = serde_json::from_value(json!({
                "name":"sample", "version":"2.0.0", "type":"skill",
                "repository":"https://github.com/example/skills", "buildMode":"prebuilt"
            }))
            .unwrap();
            shell.resource_settings.catalog = Some(Ok(NativeCatalog {
                protects_saved_references: true,
                manages_global_resources: true,
                profile: json!({}),
                diagnostics: vec![],
                resources: vec![NativeResource {
                    reference: "installed".into(),
                    scope: NativeScope::Global,
                    kind: if skill {
                        NativeKind::Package
                    } else {
                        NativeKind::Extension
                    },
                    name: entry.name.clone(),
                    facts: json!({"version":"1.0.0", "installed":true,
                        "portal":{"kind":"skill", "repository":entry.repository}}),
                }],
            }));
            shell.resource_settings.resource_offers = Some(Ok(vec![entry]));
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("select-installed-resource").is_some());
    assert!(
        SLOTS
            .iter()
            .all(|slot| cx.debug_bounds(slot.wire_name()).is_none())
    );
    cx.update(|_, cx| {
        view.update(cx, |shell, cx| {
            shell.desktop_plugins.set_archives(plugin(SLOTS));
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("resource.detail.sections").is_none());
    let button = cx.debug_bounds("select-installed-resource").unwrap();
    cx.simulate_click(button.center(), Default::default());
    cx.run_until_parked();
    for &slot in SLOTS {
        let expected = match slot {
            UiSlot::SkillPreviewActions
            | UiSlot::SkillTestActions
            | UiSlot::ResourceUpdateActions => skill,
            UiSlot::ExtensionDetailSections => !skill,
            _ => true,
        };
        assert_eq!(
            cx.debug_bounds(slot.wire_name()).is_some(),
            expected,
            "{slot:?}"
        );
    }
}

#[gpui::test]
fn install_review_leaves_host_confirmation_and_cancel_available(cx: &mut gpui::TestAppContext) {
    let (view, cx) = fixture(cx);
    cx.update(|window, cx| {
        view.update(cx, |shell, cx| {
            shell.open_resource_catalog_settings(window, cx);
            shell.change_catalog_view(ResourceTab::Skills, false, false, cx);
            shell.node = Some(crate::data::Node::column_test_node());
            shell
                .desktop_plugins
                .set_archives(plugin(&[UiSlot::ResourceInstallReview]));
            shell.begin_resource_install(NativeKind::Skill, window, cx);
        })
    });
    cx.run_until_parked();
    let review = cx.debug_bounds("resource.install.review").unwrap();
    let confirm = cx.debug_bounds("confirm-resource-install").unwrap();
    assert!(review.size.height > px(0.) && review.bottom() <= confirm.top());
    let cancel = cx.debug_bounds("cancel-resource-install").unwrap();
    cx.simulate_click(cancel.center(), Default::default());
    cx.run_until_parked();
    cx.update(|_, cx| {
        let shell = view.read(cx);
        assert!(shell.resource_settings.install_form.is_none());
        assert!(!shell.resource_install_in_progress());
    });
}

#[gpui::test]
fn project_editor_mounts_configuration_actions_before_any_changes(cx: &mut gpui::TestAppContext) {
    let (view, cx) = fixture(cx);
    cx.update(|window, cx| {
        view.update(cx, |shell, cx| {
            shell.node = Some(crate::data::Node::column_test_node());
            shell
                .desktop_plugins
                .set_archives(plugin(&[UiSlot::ResourceConfigurationActions]));
            shell.open_project_resource_configuration(0, window, cx);
        })
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("resource.configuration.actions").is_some());
}
