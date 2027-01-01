use super::*;
use crate::shell::{desktop_plugins::Store, workbench::Workbench};
use gpui::{TestAppContext, VisualTestContext};
use serde_json::{Value, json};
use work_plugin_api::SET_UI_ITEMS;

fn table(kind: &str, count: usize) -> Value {
    json!({"kind":kind,"columns":["Name","Value"],"rows":(0..count).map(|i|[format!("Row {i}"),i.to_string()]).collect::<Vec<_>>()})
}
fn catalog(component: Value, title: &str, sha: &str, enabled: bool, grants: &[&str]) -> Store {
    let worker = work_plugin_api::host_permission(SET_UI_ITEMS).unwrap();
    let mut registry = json!({"revision":5,"records":[{
        "manifest":{"schemaVersion":2,"id":"local.grid","name":"Grid","version":"1.0.0","engines":{"work":"*"},"contributions":[
            {"type":"ui","id":"publisher","slot":"workspace.bottom.panels","scope":"project","title":"Publisher"},
            {"type":"ui","id":"rows","slot":"workspace.tasks.items","scope":"project","title":title,"component":component}
        ]},"enabled":enabled,"sha256":sha.repeat(64),"inspector_grants":grants
    }]});
    if grants.contains(&worker.as_str()) {
        registry["records"][0]["manifest"]["background"] =
            json!({"activation":"project","permissions":grants});
    }
    let store = Store(serde_json::from_value(registry).unwrap());
    store.records()[0]
        .manifest
        .validate(super::super::super::super::HOST_VERSION)
        .unwrap();
    store
}
fn fixture(cx: &mut TestAppContext, store: Store) -> (&mut VisualTestContext, Entity<Shell>) {
    let cx = super::super::super::plugin_tabs_fixture(cx, false, false);
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    let view = cx.update(|window, cx| {
        let view = Workbench::from_window(window, cx)
            .unwrap()
            .read(cx)
            .active();
        view.update(cx, |shell, cx| {
            shell.desktop_plugins.set_archives(store);
            shell.open_resource_downloads(window, cx);
            shell.show_resource_downloads(window, cx);
        });
        view
    });
    cx.run_until_parked();
    (cx, view)
}
fn install(cx: &mut VisualTestContext, view: &Entity<Shell>, store: Store) {
    cx.update(|_, cx| {
        view.update(cx, |shell, cx| {
            shell.desktop_plugins.set_archives(store);
            cx.notify();
        })
    });
    cx.run_until_parked();
}
fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let bounds = cx.debug_bounds(selector).expect(selector);
    cx.simulate_click(bounds.center(), Default::default());
    cx.run_until_parked();
}

#[gpui::test]
fn tree_preserves_nested_folds_and_keeps_duplicate_roots_independent(cx: &mut TestAppContext) {
    let tree = json!({"kind":"tree","items":[{"depth":0,"label":"A"},{"depth":1,"label":"B"},{"depth":2,"label":"C"},{"depth":0,"label":"A"},{"depth":1,"label":"D"}]});
    let (cx, view) = fixture(cx, Store::default());
    assert!(!crate::frame_probe::painted(cx, "workspace-plugin-tasks"));
    install(cx, &view, catalog(tree.clone(), "Tree", "a", false, &[]));
    assert!(!crate::frame_probe::painted(cx, "plugin-tree-0"));
    install(cx, &view, catalog(tree.clone(), "Tree", "a", true, &[]));
    assert!(crate::frame_probe::painted(cx, "plugin-tree-2"));
    click(cx, "plugin-tree-1");
    assert!(!crate::frame_probe::painted(cx, "plugin-tree-2"));
    click(cx, "plugin-tree-0");
    assert!(!crate::frame_probe::painted(cx, "plugin-tree-1"));
    assert!(crate::frame_probe::painted(cx, "plugin-tree-4"));
    click(cx, "plugin-tree-0");
    assert!(crate::frame_probe::painted(cx, "plugin-tree-1"));
    assert!(!crate::frame_probe::painted(cx, "plugin-tree-2"));
    install(cx, &view, catalog(tree, "Tree", "b", true, &[]));
    assert!(crate::frame_probe::painted(cx, "plugin-tree-2"));
}

#[gpui::test]
fn legacy_table_scrolls_virtual_rows_without_opening_an_editor(cx: &mut TestAppContext) {
    let (cx, _) = fixture(cx, catalog(table("table", 24), "Table", "a", true, &[]));
    click(cx, "plugin-grid-0-0");
    assert!(!crate::frame_probe::painted(cx, "plugin-grid-input"));
    assert!(!crate::frame_probe::painted(cx, "plugin-grid-row-23"));
    let position = cx.debug_bounds("plugin-grid-row-1").unwrap().center();
    cx.simulate_mouse_move(position, None, Default::default());
    cx.simulate_event(gpui::ScrollWheelEvent {
        position,
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(-800.))),
        ..Default::default()
    });
    cx.run_until_parked();
    assert!(crate::frame_probe::painted(cx, "plugin-grid-row-23"));
    assert!(!crate::frame_probe::painted(cx, "plugin-grid-row-1"));
}

#[gpui::test]
fn preview_validates_input_and_can_cancel_or_restore_without_an_invocation(
    cx: &mut TestAppContext,
) {
    let data = table("tablePreview", 3);
    let (cx, view) = fixture(cx, catalog(data.clone(), "Sheet", "a", true, &[]));
    assert!(!crate::frame_probe::painted(cx, "plugin-grid-input"));
    click(cx, "plugin-grid-1-0");
    click(cx, "plugin-grid-input");
    cx.simulate_input(&"界".repeat(55));
    click(cx, "plugin-grid-preview");
    assert!(crate::frame_probe::painted(cx, "plugin-grid-invalid"));
    click(cx, "plugin-grid-cancel");
    assert!(!crate::frame_probe::painted(cx, "plugin-grid-input"));
    assert!(!crate::frame_probe::painted(cx, "plugin-grid-reset"));
    click(cx, "plugin-grid-0-1");
    click(cx, "plugin-grid-input");
    cx.simulate_input("本地");
    click(cx, "plugin-grid-preview");
    assert!(crate::frame_probe::painted(cx, "plugin-grid-edited-0-1"));
    assert!(cx.debug_bounds("plugin-form-submit").is_none());
    cx.update(|_, cx| {
        let shell = view.read(cx);
        assert!(shell.plugin_ui.document(UiSlot::BottomPanels).is_none());
        let Contribution::Ui { component, .. } = &shell.desktop_plugins.archives.records()[0]
            .manifest
            .contributions[1]
        else {
            panic!()
        };
        assert_eq!(serde_json::to_value(component).unwrap(), data);
    });
    click(cx, "plugin-grid-reset");
    assert!(!crate::frame_probe::painted(cx, "plugin-grid-edited-0-1"));
    assert!(crate::frame_probe::painted(cx, "plugin-grid-0-1"));
}

#[gpui::test]
fn preview_does_not_follow_a_title_binding_reinstall_or_revoked_grant(cx: &mut TestAppContext) {
    let data = table("tablePreview", 1);
    let (cx, view) = fixture(
        cx,
        catalog(data.clone(), "Title", "a", true, &[SET_UI_ITEMS]),
    );
    let mut renamed = data.clone();
    renamed["columns"][0] = json!("Task");
    for store in [
        catalog(data.clone(), "Renamed", "a", true, &[SET_UI_ITEMS]),
        catalog(renamed, "Renamed", "a", true, &[SET_UI_ITEMS]),
        catalog(data.clone(), "Renamed", "a", true, &[SET_UI_ITEMS]),
        catalog(data.clone(), "Renamed", "b", true, &[SET_UI_ITEMS]),
        catalog(data.clone(), "Renamed", "b", true, &[]),
    ] {
        click(cx, "plugin-grid-0-0");
        assert!(crate::frame_probe::painted(cx, "plugin-grid-input"));
        install(cx, &view, store);
        assert!(!crate::frame_probe::painted(cx, "plugin-grid-input"));
    }
    click(cx, "plugin-grid-0-0");
    cx.update(|_, cx| {
        view.update(cx, |shell, cx| {
            shell.navigation_revision += 1;
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert!(!crate::frame_probe::painted(cx, "plugin-grid-input"));
    click(cx, "plugin-grid-0-0");
    install(cx, &view, catalog(data.clone(), "Renamed", "b", false, &[]));
    assert!(!crate::frame_probe::painted(cx, "workspace-plugin-tasks"));
    install(cx, &view, catalog(data, "Renamed", "b", true, &[]));
    assert!(!crate::frame_probe::painted(cx, "plugin-grid-input"));
}

#[test]
fn preview_enforces_existing_cell_and_row_limits_and_rejects_actions() {
    let valid = |value| {
        serde_json::from_value::<UiComponent>(value)
            .is_ok_and(|v| v.valid_for(UiSlot::WorkspaceTasksItems))
    };
    let mut data = table("tablePreview", 24);
    let view: UiComponent = serde_json::from_value(data.clone()).unwrap();
    assert!(view.valid_for(UiSlot::PluginDetailSections));
    assert!(!view.valid_for(UiSlot::ModelPickerHeader));
    assert!(view.allows_live() && !view.requires_submit());
    assert_eq!(serde_json::to_value(view).unwrap(), data);
    assert!(valid(data.clone()));
    assert!(!valid(table("tablePreview", 25)));
    assert!(!valid(table("tablePreview", 0)));
    for field in ["target", "autoSubmit", "onChange"] {
        let mut malicious = data.clone();
        malicious[field] = json!("send");
        assert!(!valid(malicious));
    }
    for (width, accepted) in [(0, false), (5, true), (6, false)] {
        assert_eq!(
            valid(
                json!({"kind":"tablePreview","columns":vec!["A";width],"rows":[vec!["x";width]]})
            ),
            accepted
        );
    }
    data["columns"][0] = json!("密钥");
    assert!(!valid(data));
    assert!(!valid(
        json!({"kind":"tablePreview","columns":["A"],"rows":[["a","b"]]})
    ));
    assert!(!valid(
        json!({"kind":"tree","items":[{"depth":0,"label":"A"},{"depth":2,"label":"B"}]})
    ));
    assert!(UiComponent::valid_preview_cell(&"é".repeat(80)));
    for value in ["é".repeat(81), "a\nb".into(), " ".into()] {
        assert!(!UiComponent::valid_preview_cell(&value));
    }
}

#[gpui::test]
fn live_preview_expires_on_republication_and_recovers_from_reported_errors(
    cx: &mut TestAppContext,
) {
    let root = tempfile::tempdir().unwrap();
    let empty = json!({"kind":"empty","message":"No rows"});
    let worker = work_plugin_api::host_permission(SET_UI_ITEMS).unwrap();
    let (cx, view) = fixture(
        cx,
        catalog(
            empty.clone(),
            "Table",
            "a",
            true,
            &["background.run", &worker],
        ),
    );
    assert!(crate::frame_probe::painted(cx, "plugin-empty"));
    // Settings suspend panel publishers. Use a project worker whose lifetime
    // extends across the downloads view and retain its event channel.
    let mut events = cx.update(|_, cx| {
        view.update(cx, |shell, _| {
            shell.node = Some(Node::share_test_node(root.path()));
            shell.test_publication_worker("local.grid")
        })
    });
    let publish = |cx: &mut VisualTestContext, component: Value| {
        cx.update(|_, cx| {
            view.update(cx, |shell, cx| {
                assert_eq!(
                    shell
                        .publish_worker_items(
                            "local.grid",
                            json!({"items":[{"id":"rows","component":component}]})
                        )
                        .unwrap(),
                    1
                );
                cx.notify();
            })
        });
        cx.run_until_parked();
    };
    publish(
        cx,
        json!({"kind":"alert","level":"info","message":"Reading rows"}),
    );
    assert!(crate::frame_probe::painted(cx, "plugin-alert-info"));
    publish(
        cx,
        json!({"kind":"alert","level":"error","message":"Read failed"}),
    );
    assert!(crate::frame_probe::painted(cx, "plugin-alert-error"));
    assert!(!crate::frame_probe::painted(cx, "plugin-grid-input"));
    let data = table("tablePreview", 2);
    publish(cx, data.clone());
    click(cx, "plugin-grid-0-0");
    assert!(crate::frame_probe::painted(cx, "plugin-grid-input"));
    publish(cx, data.clone());
    assert!(!crate::frame_probe::painted(cx, "plugin-grid-input"));
    click(cx, "plugin-grid-1-1");
    click(cx, "plugin-grid-input");
    cx.simulate_input("9");
    click(cx, "plugin-grid-preview");
    assert!(crate::frame_probe::painted(cx, "plugin-grid-edited-1-1"));
    cx.update(|_, cx| {
        view.update(cx, |shell, _| {
            assert!(
                shell
                    .publish_worker_items(
                        "local.grid",
                        json!({"items":[{"id":"rows","component":table("tablePreview",25)}]})
                    )
                    .is_err()
            );
            assert!(matches!(
                events.try_recv(),
                Err(tokio::sync::mpsc::error::TryRecvError::Empty)
            ));
        })
    });
    publish(cx, data);
    assert!(!crate::frame_probe::painted(cx, "plugin-grid-edited-1-1"));
    click(cx, "plugin-grid-0-0");
    install(cx, &view, catalog(empty, "Table", "a", true, &[]));
    assert!(!crate::frame_probe::painted(cx, "plugin-grid-input"));
    assert!(crate::frame_probe::painted(cx, "plugin-empty"));
    cx.update(|_, cx| {
        view.update(cx, |shell, _| {
            assert!(
                shell
                    .publish_worker_items("local.grid", json!({"items":[]}))
                    .is_err()
            )
        })
    });
}

#[gpui::test]
fn marked_text_and_stale_callbacks_never_change_another_editor(cx: &mut TestAppContext) {
    use crate::shell::settings::Locale;
    use work_plugin_api::UiScope;
    let data = table("tablePreview", 2);
    let (cx, view) = fixture(cx, catalog(data.clone(), "Sheet", "a", true, &[]));
    cx.update(|window, cx| {
        let preview = view.update(cx, |shell, cx| {
            let source = Surface {
                key: super::super::Key {
                    plugin: "local.grid".into(),
                    contribution: "rows".into(),
                },
                binding: shell.plugin_binding(UiScope::Project).unwrap(),
            };
            let component = serde_json::from_value(data).unwrap();
            let mount = |shell: &Shell| {
                Mount::new(
                    shell,
                    source.clone(),
                    UiSlot::WorkspaceTasksItems,
                    None,
                    "Sheet",
                    None,
                    &component,
                )
                .unwrap()
            };
            shell.preferences.locale = Locale::ZhCn;
            let grid = Grid::new(shell, mount(shell), cx);
            assert_eq!(grid.preview, "预览");
            shell.preferences.locale = Locale::EnUs;
            assert_eq!(Grid::new(shell, mount(shell), cx).preview, "Preview");
            let mount = grid.mount;
            let state = cx.new(|_| State::new(mount.clone()));
            Preview {
                mount,
                state,
                shell: cx.weak_entity(),
            }
        });
        preview.start((2, 0), window, cx);
        assert!(preview.state.read(cx).editor.is_none());
        preview.start((1, 0), window, cx);
        let input = preview
            .state
            .read(cx)
            .editor
            .as_ref()
            .unwrap()
            .input
            .clone();
        input.update(cx, |input, cx| {
            input.replace_and_mark_text_in_range(None, "zhong", None, window, cx)
        });
        preview.finish(&input, true, window, cx);
        assert!(preview.state.read(cx).editor.as_ref().unwrap().invalid);
        assert!(preview.state.read(cx).edits.is_empty());
        preview.finish(&input, false, window, cx);
        preview.start((0, 1), window, cx);
        preview.finish(&input, true, window, cx);
        let current = preview
            .state
            .read(cx)
            .editor
            .as_ref()
            .unwrap()
            .input
            .clone();
        assert_ne!(current.entity_id(), input.entity_id());
        current.update(cx, |input, cx| input.set_value("local", window, cx));
        view.update(cx, |shell, cx| {
            let project = shell.project.take();
            assert!(!preview.mount.current_preview(shell));
            shell.project = project;
            assert!(preview.mount.current_preview(shell));
            shell.node = Some(Node::column_test_node());
            cx.notify();
        });
        assert!(!preview.current(cx));
        preview.finish(&current, true, window, cx);
        assert!(preview.state.read(cx).edits.is_empty());
    });
}

#[gpui::test]
fn pivot_groups_filter_page_and_expire_on_replacement(cx: &mut TestAppContext) {
    use crate::frame_probe::{bounds, painted};
    let mut data = table("pivotTable", 9);
    for i in 0..5 {
        data["rows"][i][0] = json!("A");
    }
    let (cx, view) = fixture(cx, catalog(data.clone(), "Pivot", "a", true, &[]));
    let press = |cx: &mut VisualTestContext, id: &'static str| {
        let at = bounds(cx, id).expect(id).center();
        cx.simulate_click(at, Default::default());
        cx.run_until_parked();
    };
    assert!(painted(cx, "pivot-count-0-5"));
    press(cx, "pivot-group-0");
    assert!(painted(cx, "pivot-row-3"));
    assert!(!painted(cx, "pivot-row-4"));
    press(cx, "pivot-next");
    assert!(painted(cx, "pivot-row-4"));
    assert!(!painted(cx, "pivot-row-5"));
    press(cx, "pivot-prev");
    press(cx, "pivot-back");
    press(cx, "pivot-next");
    press(cx, "pivot-group-4");
    assert!(painted(cx, "pivot-row-8"));
    press(cx, "pivot-back");
    assert!(painted(cx, "pivot-group-4"));
    press(cx, "pivot-axis");
    assert!(painted(cx, "pivot-count-0-1"));
    press(cx, "pivot-group-0");
    install(cx, &view, catalog(data, "Pivot", "b", true, &[]));
    assert!(!painted(cx, "pivot-row-0"));
    assert!(painted(cx, "pivot-count-0-5"));
    assert!(!painted(cx, "plugin-form-submit"));
    install(cx, &view, Store::default());
    assert!(!painted(cx, "pivot-axis"));
}
