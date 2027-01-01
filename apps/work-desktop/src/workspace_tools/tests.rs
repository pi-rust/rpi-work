//! Real workbench gestures with an isolated local node and in-memory archives.
use super::super::{
    Workbench,
    system_tests::{click, expect_navigation},
};
use super::{Calls, Panel, Shell};
use crate::{
    data::{Node, SessionFrame, Snapshot},
    shell::desktop_plugins::{HOST_VERSION, Store},
};
use gpui::{AppContext as _, Entity, VisualTestContext, px, size};
use serde_json::json;
use std::{sync::Arc, time::Instant};
use work_core::{MessageBlock, RunPhase, RunProjection, ToolStatus};
use work_plugin_api::UiSlot::{self, *};

const LAUNCH: &str = "workspace-developer-tools";
const ITEMS: &[(&str, UiSlot)] = &[
    ("toolbar", TerminalToolbarActions),
    ("tab", TerminalTabActions),
    ("selection", TerminalSelectionActions),
    ("output", TerminalOutputActions),
    ("status", TerminalStatusItems),
    ("profile", TerminalProfileProviders),
    ("debug", DebugToolbarActions),
    ("variable", DebugVariableActions),
    ("explore", TestExplorerProviders),
    ("result", TestResultActions),
    ("coverage", TestCoverageItems),
];

fn archive(revision: u64, enabled: bool) -> Store {
    let mut contributions =
        vec![json!({"type":"ui","id":"panel","scope":"project","title":"View","slot":CenterTabs})];
    contributions.extend(ITEMS.iter().map(|(id,slot)| {
        let mut entry = json!({"type":"ui","id":id,"title":id,"scope":"project","slot":slot,"action":{"type":"openPanel","target":"panel"}});
        if slot.supports_component() {
            entry["component"] = json!({"kind":"badge", "label":id});
        }
        entry
    }));
    let store = Store(serde_json::from_value(json!({"revision":revision,"records":[{
        "manifest":{"schemaVersion":2,"id":"devtools","name":"Dev","version":"1.0.0","engines":{"work":HOST_VERSION},"contributions":contributions},
        "enabled":enabled,"sha256":"b".repeat(64)
    }]})).unwrap());
    store.records()[0].manifest.validate(HOST_VERSION).unwrap();
    store
}

fn frame() -> SessionFrame {
    let mut projection = RunProjection::new("dark");
    projection.phase = RunPhase::Tool;
    projection.blocks = vec![MessageBlock::ToolCall {
        id: "live-call".into(),
        name: "functions.bash".into(),
        arguments: json!({"command":"echo private"}).to_string(),
        output: "partial".into(),
        status: ToolStatus::Running,
    }];
    SessionFrame {
        session_id: "dark".into(),
        projection,
        history: Arc::new(vec![
            json!({"role":"user","entryId":"prompt","content":"Go"}),
            json!({"role":"assistant","entryId":"before","content":[{"type":"toolCall","name":"bash","id":"private-id","arguments":{"command":"cargo test --locked", "../bad":"secret"}}]}),
            json!({"role":"toolResult","entryId":"after","toolName":"bash","toolCallId":"private-id","isError":true,"content":"first line\nsecond line"}),
        ]),
        event: "tool_execution_start".into(),
        message_page: Default::default(),
        settlement: None,
        access: None,
        dialogs: vec![],
        pending_resume: false,
        tool_call_id: None,
        thinking_boundary: None,
        compaction_active: None,
        output_tokens: None,
        observed_at: Instant::now(),
    }
}

fn fixture<'a>(
    cx: &'a mut gpui::TestAppContext,
    root: &std::path::Path,
) -> (&'a mut VisualTestContext, Entity<Shell>) {
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::updates::Updates::initialize(vec![], cx);
    });
    let (_, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| Shell::new(Snapshot::fixture(), None, window.appearance(), cx));
        crate::prepare_node_view(&view, window, cx, false);
        Workbench::root(view, window, cx)
    });
    cx.simulate_resize(size(px(1440.), px(1000.)));
    cx.run_until_parked();
    assert!(cx.debug_bounds(LAUNCH).is_none());
    let view = cx.update(|window, cx| {
        let view = Workbench::from_window(window, cx)
            .unwrap()
            .read(cx)
            .active();
        view.update(cx, |shell, cx| {
            shell.node = Some(Node::share_test_node(root));
            assert!(!Panel::available(shell, cx));
            shell.desktop_plugins.set_archives(archive(1, true));
            shell.apply_frame(shell.session.unwrap(), frame(), cx);
            cx.notify();
        });
        view
    });
    cx.run_until_parked();
    (cx, view)
}

fn instance(shell: &Shell) -> String {
    let key = shell.active_developer_panel().unwrap().instance.clone();
    assert_eq!(key.len(), 32);
    assert!(key.bytes().all(|b| b.is_ascii_hexdigit()));
    key
}

#[gpui::test]
fn developer_slots_follow_real_calls_and_expire_on_switch(cx: &mut gpui::TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let (cx, view) = fixture(cx, root.path());
    click(cx, LAUNCH);
    assert!(
        cx.debug_bounds("plugin-component/devtools/profile")
            .is_some()
    );
    assert!(
        cx.debug_bounds("plugin-component/devtools/status")
            .is_some()
    );
    assert!(
        cx.debug_bounds("plugin-action/terminal.selection.actions/devtools/selection")
            .is_none()
    );
    let live = cx.update(|_, cx| {
        let shell = view.read(cx);
        let calls = Calls::new(shell, shell.active_developer_panel().unwrap());
        assert_eq!(calls.tabs.len(), 2);
        assert_eq!(calls.active().unwrap().status, "running");
        let key = instance(shell);
        for slot in [
            TerminalToolbarActions,
            TerminalTabActions,
            TerminalOutputActions,
            TerminalProfileProviders,
            TerminalStatusItems,
        ] {
            assert!(shell.developer_outlet_current(slot, Some(&key)));
        }
        assert!(!shell.developer_outlet_current(TerminalSelectionActions, Some(&key)));
        key
    });
    click(cx, "developer-call-1");
    click(cx, "developer-line-0");
    let line = cx.debug_bounds("developer-line-1").unwrap();
    cx.simulate_click(
        line.center(),
        gpui::Modifiers {
            shift: true,
            ..Default::default()
        },
    );
    cx.run_until_parked();
    cx.update(|_, cx| {
        let shell = view.read(cx);
        let panel = shell.active_developer_panel().unwrap();
        assert_eq!(panel.selection, Some((0, 1)));
        assert_eq!(Calls::new(shell, panel).active().unwrap().id, "private-id");
        assert!(!shell.developer_outlet_current(TerminalTabActions, Some(&live)));
        assert!(shell.developer_outlet_current(TerminalSelectionActions, Some(&instance(shell))));
    });
    click(
        cx,
        "plugin-action/terminal.selection.actions/devtools/selection",
    );
    expect_navigation(cx, &view);
    click(cx, LAUNCH);
    click(cx, "developer-debug");
    click(cx, "developer-call-1");
    click(cx, "developer-variable-0");
    cx.update(|_, cx| {
        let shell = view.read(cx);
        let panel = shell.active_developer_panel().unwrap();
        assert_eq!(Calls::new(shell, panel).parameters, ["command"]);
        assert!(shell.developer_outlet_current(DebugToolbarActions, Some(&instance(shell))));
        assert!(!shell.developer_outlet_current(TerminalTabActions, Some(&instance(shell))));
    });
    click(cx, "plugin-action/debug.variable.actions/devtools/variable");
    expect_navigation(cx, &view);
    click(cx, LAUNCH);
    click(cx, "developer-tests");
    cx.update(|_, cx| {
        let shell = view.read(cx);
        let calls = Calls::new(shell, shell.active_developer_panel().unwrap());
        assert_eq!(calls.tabs.len(), 1);
        assert_eq!(calls.active().unwrap().status, "failed");
        assert!(shell.developer_outlet_current(TestCoverageItems, Some(&instance(shell))));
    });
    assert!(
        cx.debug_bounds("plugin-component/devtools/explore")
            .is_some()
    );
    assert!(
        cx.debug_bounds("plugin-component/devtools/coverage")
            .is_some()
    );
    click(cx, "plugin-action/test.result.actions/devtools/result");
    expect_navigation(cx, &view);
}

#[gpui::test]
fn developer_panel_expires_on_removal_reinstall_and_project_change(cx: &mut gpui::TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let (cx, view) = fixture(cx, root.path());
    click(cx, LAUNCH);
    click(cx, "developer-line-0");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.update(|_, cx| assert!(view.read(cx).workbench_search.native.is_none()));
    click(cx, LAUNCH);
    click(cx, "developer-line-0");
    let stale = cx.update(|_, cx| {
        view.update(cx, |shell, cx| {
            let key = instance(shell);
            shell.transcript.clear_rows();
            assert!(!shell.developer_outlet_current(TerminalSelectionActions, Some(&key)));
            cx.notify();
            key
        })
    });
    cx.run_until_parked();
    click(cx, "developer-tests");
    cx.update(|_, cx| {
        view.update(cx, |shell, cx| {
            let key = instance(shell);
            assert!(!shell.developer_outlet_current(TestResultActions, Some(&key)));
            assert!(shell.developer_outlet_current(TestExplorerProviders, Some(&key)));
            shell.desktop_plugins.set_archives(archive(2, false));
            assert!(!Panel::available(shell, cx));
            assert!(!shell.developer_outlet_current(TestExplorerProviders, Some(&key)));
            cx.notify();
        })
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        view.update(cx, |shell, cx| {
            assert!(shell.workbench_search.native.is_none());
            shell.desktop_plugins.set_archives(archive(3, true));
            cx.notify();
        })
    });
    cx.run_until_parked();
    click(cx, LAUNCH);
    cx.update(|_, cx| {
        view.update(cx, |shell, cx| {
            let key = instance(shell);
            assert!(!shell.developer_outlet_current(TerminalToolbarActions, Some(&stale)));
            assert!(!shell.developer_outlet_current(TerminalToolbarActions, None));
            assert!(shell.developer_outlet_current(TerminalProfileProviders, Some(&key)));
            shell.project = None;
            assert!(!shell.developer_outlet_current(TerminalToolbarActions, Some(&key)));
            assert!(!Panel::available(shell, cx));
            cx.notify();
        })
    });
    cx.run_until_parked();
    cx.update(|_, cx| assert!(view.read(cx).workbench_search.native.is_none()));
}

#[gpui::test]
fn debug_lab_from_toolbar_and_variable_never_receives_the_observed_call(
    cx: &mut gpui::TestAppContext,
) {
    let root = tempfile::tempdir().unwrap();
    let (cx, view) = fixture(cx, root.path());
    let mut manifest: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../examples/work-plugin-debug-lab/plugin.json"
    ))
    .unwrap();
    manifest["engines"]["work"] = json!(HOST_VERSION);
    let store=Store(serde_json::from_value(json!({"revision":2,"records":[{"manifest":manifest,"enabled":true,"sha256":"d".repeat(64)}]})).unwrap());
    store.records()[0].manifest.validate(HOST_VERSION).unwrap();
    cx.update(|_, cx| {
        view.update(cx, |shell, cx| {
            shell.desktop_plugins.set_archives(store);
            cx.notify();
        })
    });
    cx.run_until_parked();
    for (selector, variable) in [
        (
            "plugin-action/debug.toolbar.actions/example.debug-lab/launch",
            false,
        ),
        (
            "plugin-action/debug.variable.actions/example.debug-lab/inspect",
            true,
        ),
    ] {
        click(cx, LAUNCH);
        if variable {
            click(cx, "developer-call-1");
            click(cx, "developer-variable-0");
        }
        let bounds = cx.debug_bounds(selector).expect(selector);
        click(cx, selector);
        cx.update(|_, cx| {
            view.update(cx, |shell, cx| {
                let panels = shell.desktop_plugin_panels();
                let [panel] = panels["panels"].as_array().unwrap().as_slice() else {
                    panic!("expected a single panel")
                };
                assert_eq!(panel["plugin"], "example.debug-lab");
                assert_eq!(panel["panel"], "debug");
                assert_eq!(panel["selected"], true);
                assert!(
                    shell.desktop_plugins.archives.records()[0]
                        .inspector_grants
                        .is_empty()
                );
                assert!(!panels.to_string().contains("private"));
                shell.plugin_ui.close_inspector();
                if variable {
                    shell.desktop_plugins.set_archives(Store::default());
                }
                cx.notify();
            })
        });
        cx.run_until_parked();
        if variable {
            cx.simulate_click(bounds.center(), Default::default());
            cx.run_until_parked();
            cx.update(|_, cx| {
                assert!(
                    view.read(cx).desktop_plugin_panels()["panels"]
                        .as_array()
                        .unwrap()
                        .is_empty()
                )
            });
        }
    }
}

#[gpui::test]
fn authoring_clicks_filter_preview_revalidate_and_copy_only_the_manifest(
    cx: &mut gpui::TestAppContext,
) {
    use crate::frame_probe::painted;
    use work_plugin_api::{Contribution, Manifest};
    let root = tempfile::tempdir().unwrap();
    let (cx, view) = fixture(cx, root.path());
    let clipboard = |cx: &mut gpui::App| cx.read_from_clipboard().and_then(|item| item.text());
    cx.update(|_, cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string("unchanged".into())));
    click(cx, LAUNCH);
    assert!(!painted(cx, "author-query"));
    let (old, panels_before) = cx.update(|_, cx| {
        let shell = view.read(cx);
        (instance(shell), shell.desktop_plugin_panels())
    });
    click(cx, "developer-authoring");
    cx.update(|_, cx| {
        let shell = view.read(cx);
        assert!(!shell.developer_outlet_current(TerminalToolbarActions, Some(&old)));
        assert!(!shell.developer_outlet_current(TerminalToolbarActions, Some(&instance(shell))));
    });
    click(cx, "author-area-browser");
    assert!(painted(cx, "author-slot-browser.tab.menu"));
    click(cx, "author-next");
    click(cx, "author-query");
    cx.simulate_input("TOOLBAR");
    cx.run_until_parked();
    assert!(!painted(cx, "author-next"));
    assert!(!painted(cx, "author-slot-browser.tab.menu"));
    assert!(!painted(cx, "author-slot-editor.toolbar"));
    click(cx, "author-slot-browser.toolbar");
    assert!(!painted(cx, "author-response"));
    click(cx, "author-probe");
    assert!(painted(cx, "author-response"));
    click(cx, "author-probe");
    assert!(!painted(cx, "author-response"));
    click(cx, "author-name");
    cx.simulate_keystrokes("secondary-a backspace");
    cx.run_until_parked();
    assert!(!painted(cx, "author-copy"));
    assert!(painted(cx, "author-name"));
    cx.simulate_input("离线示例");
    assert!(painted(cx, "author-name"));
    cx.run_until_parked();
    cx.update(|_, cx| assert_eq!(clipboard(cx).as_deref(), Some("unchanged")));
    let copy = crate::frame_probe::bounds(cx, "author-copy").expect("valid draft must expose copy");
    cx.simulate_click(copy.center(), Default::default());
    cx.run_until_parked();
    cx.update(|_, cx| {
        let text = clipboard(cx).unwrap();
        let manifest: Manifest = serde_json::from_str(&text).unwrap();
        manifest.validate(HOST_VERSION).unwrap();
        assert_eq!(manifest.name, "离线示例");
        assert!(matches!(
            manifest.contributions[0],
            Contribution::Ui {
                slot: BrowserToolbar,
                ..
            }
        ));
        assert!(manifest.background.is_none());
        for private in [
            "private",
            "devtools",
            "TOOLBAR",
            root.path().to_str().unwrap(),
        ] {
            assert!(!text.contains(private));
        }
        let shell = view.read(cx);
        assert_eq!(shell.desktop_plugins.archives.revision, 1);
        assert!(
            shell.desktop_plugins.archives.records()[0]
                .inspector_grants
                .is_empty()
        );
        assert_eq!(shell.desktop_plugin_panels(), panels_before);
    });
    click(cx, "author-back");
    assert!(painted(cx, "author-slot-browser.toolbar"));
    click(cx, "author-exit");
    assert!(!painted(cx, "author-query"));
    cx.update(|_, cx| {
        let shell = view.read(cx);
        assert!(shell.active_developer_panel().unwrap().authoring.is_none());
        assert!(shell.developer_outlet_current(TerminalToolbarActions, Some(&instance(shell))));
        assert!(!shell.developer_outlet_current(TerminalToolbarActions, Some(&old)));
    });
}

#[gpui::test]
fn authoring_expires_on_escape_disable_and_empty_registry(cx: &mut gpui::TestAppContext) {
    use crate::frame_probe::painted;
    let root = tempfile::tempdir().unwrap();
    let (cx, view) = fixture(cx, root.path());
    click(cx, LAUNCH);
    click(cx, "developer-authoring");
    click(cx, "author-slot-model.picker.header");
    click(cx, "author-name");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.update(|_, cx| assert!(view.read(cx).workbench_search.native.is_none()));
    cx.update(|_, cx| {
        view.update(cx, |shell, cx| {
            shell.preferences.locale = crate::shell::settings::Locale::EnUs;
            cx.notify();
        })
    });
    cx.run_until_parked();
    click(cx, LAUNCH);
    assert!(!painted(cx, "author-copy"));
    click(cx, "developer-authoring");
    click(cx, "author-slot-model.picker.header");
    click(cx, "author-copy");
    cx.update(|_, cx| {
        let text = cx.read_from_clipboard().unwrap().text().unwrap();
        let manifest: work_plugin_api::Manifest = serde_json::from_str(&text).unwrap();
        assert_eq!(manifest.name, "My plugin");
        manifest.validate(HOST_VERSION).unwrap();
    });
    let stale = cx.debug_bounds("author-copy").unwrap().center();
    cx.update(|_, cx| {
        view.update(cx, |shell, cx| {
            shell.desktop_plugins.set_archives(archive(2, false));
            assert!(shell.active_developer_panel().is_none());
            assert!(Panel::open(shell, cx).is_none());
            cx.write_to_clipboard(gpui::ClipboardItem::new_string("unchanged".into()));
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert!(!painted(cx, "author-copy"));
    cx.simulate_click(stale, Default::default());
    cx.run_until_parked();
    cx.update(|_, cx| {
        view.update(cx, |shell, cx| {
            assert!(shell.workbench_search.native.is_none());
            assert_eq!(
                cx.read_from_clipboard().unwrap().text().as_deref(),
                Some("unchanged")
            );
            shell.desktop_plugins.set_archives(Store::default());
            assert!(!Panel::available(shell, cx));
            assert!(Panel::open(shell, cx).is_none());
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert!(!painted(cx, "developer-authoring"));
}
