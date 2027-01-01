//! An explicit local diagnostic session. Never retain arguments, message IDs,
//! plugin-provided error strings, wall-clock timestamps or response bodies.
use super::{Arc, Context, Div, LocalScope, Record, SharedString, Shell, VecDeque, div};
use gpui::prelude::*;
use std::time::{Duration, Instant};

const ROW_LIMIT: usize = 32;
const TRACE_LIFETIME: Duration = Duration::from_secs(300);
const SLOW_CALL: Duration = Duration::from_millis(500);

pub(in crate::shell::resource_settings::plugins) struct Trace {
    owner: LocalScope,
    plugin: String,
    identity: Arc<()>,
    started: Instant,
    entries: VecDeque<Entry>,
}

pub(in crate::shell) struct Call {
    identity: Arc<()>,
    capability: String,
    start: Instant,
}
struct Entry {
    capability: String,
    offset: Duration,
    elapsed: Duration,
    ok: bool,
}
impl Trace {
    fn matches(&self, shell: &Shell, plugin: &str) -> bool {
        self.plugin == plugin
            && self.started.elapsed() < TRACE_LIFETIME
            && self.owner.current(shell)
            && !shell.desktop_plugins.preferences.safe_mode()
    }
    fn finish(&mut self, call: Call, ok: bool) -> bool {
        if !Arc::ptr_eq(&self.identity, &call.identity) {
            return false;
        }
        if self.entries.len() == ROW_LIMIT {
            self.entries.pop_front();
        }
        self.entries.push_back(Entry {
            capability: call.capability,
            offset: call.start.saturating_duration_since(self.started),
            elapsed: call.start.elapsed(),
            ok,
        });
        true
    }
}
impl Shell {
    pub(in crate::shell) fn begin_permission_trace(
        &self,
        plugin: &str,
        capability: &str,
    ) -> Option<Call> {
        let trace = self.resource_settings.plugins.permission_trace.as_ref()?;
        if !trace.matches(self, plugin)
            || !capability.starts_with("desktop.")
            || !self.desktop_plugins.archives.records().iter().any(|r| {
                r.enabled && r.manifest.id == plugin && r.inspector_grants.contains(capability)
            })
        {
            return None;
        }
        Some(Call {
            identity: trace.identity.clone(),
            capability: capability.into(),
            start: Instant::now(),
        })
    }
    pub(in crate::shell) fn finish_permission_trace(
        &mut self,
        call: Call,
        ok: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(active) = self.resource_settings.plugins.permission_trace.as_ref() else {
            return;
        };
        if !active.matches(self, &active.plugin) {
            self.resource_settings.plugins.permission_trace = None;
            return;
        }
        if let Some(active) = self.resource_settings.plugins.permission_trace.as_mut()
            && active.finish(call, ok)
            && self.settings.open
        {
            cx.notify();
        }
    }
    pub(super) fn permission_activity(&self, record: &Record, cx: &Context<Self>) -> Div {
        let id = record.manifest.id.clone();
        let current = self
            .resource_settings
            .plugins
            .permission_trace
            .as_ref()
            .filter(|t| t.matches(self, &id));
        let token = current.map(|t| t.identity.clone());
        let revision = self.desktop_plugins.archives.revision;
        let navigation = self.navigation_revision;
        let label = if current.is_some() {
            self.tr("停止并清空调用记录", "Stop and clear activity")
                .to_owned()
        } else {
            format!(
                "{} ({} s)",
                self.tr("记录本机面板权限调用", "Record local panel calls"),
                TRACE_LIFETIME.as_secs()
            )
        };
        let hint=self.tr("仅保留能力名、相对时间、耗时与状态。切换上下文后失效。","Keeps capability, relative time, duration and status only. Switching context ends recording.");
        let control = self
            .catalog_text_action(
                SharedString::from(format!("permission-trace/{id}")),
                &label,
                true,
            )
            .debug_selector(|| "permission-trace".into())
            .on_click(cx.listener(move |shell, _, _, cx| {
                if !shell.settings.open
                    || shell.automation_section() != Some("settings-plugin-management")
                    || shell.navigation_revision != navigation
                    || shell.desktop_plugins.archives.revision != revision
                    || !shell
                        .resource_settings
                        .plugins
                        .debugger
                        .as_ref()
                        .is_some_and(|d| {
                            d.plugin == id
                                && d.revision == revision
                                && d.local.as_ref().is_some_and(|l| l.current(shell))
                        })
                {
                    return;
                }
                if let Some(expected) = token.as_ref() {
                    if shell
                        .resource_settings
                        .plugins
                        .permission_trace
                        .as_ref()
                        .is_some_and(|s| Arc::ptr_eq(&s.identity, expected))
                    {
                        shell.resource_settings.plugins.permission_trace = None;
                    }
                } else if let Some(owner) = LocalScope::capture(shell)
                    && !shell.desktop_plugins.preferences.safe_mode()
                {
                    let identity = Arc::new(());
                    shell.resource_settings.plugins.permission_trace = Some(Trace {
                        owner,
                        plugin: id.clone(),
                        identity: identity.clone(),
                        started: Instant::now(),
                        entries: VecDeque::new(),
                    });
                    let timeout = cx.background_executor().timer(TRACE_LIFETIME);
                    cx.spawn(async move |this, cx| {
                        timeout.await;
                        let _ = this.update(cx, |shell, cx| {
                            if shell
                                .resource_settings
                                .plugins
                                .permission_trace
                                .as_ref()
                                .is_some_and(|s| Arc::ptr_eq(&s.identity, &identity))
                            {
                                shell.resource_settings.plugins.permission_trace = None;
                                cx.notify();
                            }
                        });
                    })
                    .detach();
                }
                cx.notify();
            }));
        let mut body = div()
            .flex()
            .flex_col()
            .gap_1()
            .child(div().flex().child(control))
            .child(self.text(hint, 12., self.palette.muted));
        if let Some(trace) = current {
            for row in trace.entries.iter().rev() {
                let state = if row.ok {
                    self.tr("成功", "OK")
                } else {
                    self.tr("未完成", "Unsuccessful")
                };
                let slow = row.elapsed >= SLOW_CALL;
                let marker = if slow {
                    self.tr(" · 耗时较长", " · Slow")
                } else {
                    ""
                };
                let text = format!(
                    "+{} ms · {} · {} ms · {state}{marker}",
                    row.offset.as_millis(),
                    row.capability,
                    row.elapsed.as_millis()
                );
                body = body.child(self.text(
                    text,
                    12.,
                    if !row.ok || slow {
                        self.palette.danger
                    } else {
                        self.palette.muted
                    },
                ));
            }
        }
        body
    }
}

#[path = "report.rs"]
mod report;

#[cfg(all(test, feature = "ui-tests"))]
#[gpui::test]
fn local_activity_is_opt_in_bounded_and_rejects_late_results(cx: &mut gpui::TestAppContext) {
    use crate::shell::{desktop_plugins::Store, workbench::Workbench};
    use serde_json::json;
    let root = tempfile::tempdir().unwrap();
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
        Workbench::root(view, window, cx)
    });
    cx.simulate_resize(gpui::size(gpui::px(1400.), gpui::px(1100.)));
    cx.run_until_parked();
    let view = cx.update(|window, cx| {
        Workbench::from_window(window, cx)
            .unwrap()
            .read(cx)
            .active()
    });
    let plugin = "example.vault-notes";
    let cap = "desktop.vault.get";
    let manifest: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../../../../examples/work-plugin-vault-notes/plugin.json"
    ))
    .unwrap();
    let mut record = json!({"manifest":manifest,"enabled":true,"sha256":"a".repeat(64),"inspector_grants":[cap]});
    record["manifest"]["engines"]["work"] = json!("*");
    let store = Store(serde_json::from_value(json!({"revision":1,"records":[record]})).unwrap());
    cx.update(|window, cx| {
        view.update(cx, |shell, cx| {
            shell.node = Some(crate::data::Node::share_test_node(root.path()));
            shell.desktop_plugins.set_archives(store);
            shell
                .desktop_settings_section("settings-plugin-management", window, cx)
                .unwrap();
            assert!(shell.begin_permission_trace(plugin, cap).is_none());
        })
    });
    cx.run_until_parked();
    let click = |cx: &mut gpui::VisualTestContext, selector: &'static str| {
        let bounds = cx.debug_bounds(selector).expect(selector);
        cx.simulate_click(bounds.center(), Default::default());
        cx.run_until_parked();
    };
    click(cx, "plugin-permissions/example.vault-notes");
    assert!(cx.has_pending_prompt());
    let cancel = cx.update(|_, cx| view.read(cx).tr("关闭", "Close"));
    cx.simulate_prompt_answer(cancel);
    cx.run_until_parked();
    cx.update(|_, cx| assert!(view.read(cx).resource_settings.plugins.pending.is_none()));
    click(cx, "manage-debug/example.vault-notes");
    click(cx, "permission-trace");
    let stale = cx.update(|_, cx| {
        view.update(cx, |shell, cx| {
            shell.record_plugin_event(crate::shell::desktop_plugins::Lifecycle::FileSaved);
            shell.record_plugin_debug_event("unregistered payload");
            let recent = &shell
                .resource_settings
                .plugins
                .debugger
                .as_ref()
                .unwrap()
                .events;
            assert_eq!(recent.count, 1);
            assert_eq!(recent.recent.len(), 1);
            assert!(shell.begin_permission_trace("other", cap).is_none());
            assert!(
                shell
                    .begin_permission_trace(plugin, "desktop.vault.set")
                    .is_none()
            );
            for n in 0..=ROW_LIMIT {
                let mut call = shell.begin_permission_trace(plugin, cap).unwrap();
                if n == ROW_LIMIT {
                    call.start -= SLOW_CALL;
                }
                shell.finish_permission_trace(call, n != ROW_LIMIT, cx);
            }
            let entries = &shell
                .resource_settings
                .plugins
                .permission_trace
                .as_ref()
                .unwrap()
                .entries;
            assert_eq!(entries.len(), ROW_LIMIT);
            let last = entries.back().unwrap();
            assert!(!last.ok && last.elapsed >= SLOW_CALL);
            shell.begin_permission_trace(plugin, cap).unwrap()
        })
    });
    cx.run_until_parked();
    let report = root.path().join("report.json");
    let save = |cx: &mut gpui::VisualTestContext| {
        click(cx, "export-debug-counts");
        assert!(cx.did_prompt_for_new_path());
        cx.simulate_new_path_selection(|_| Some(report.clone()));
        cx.run_until_parked();
    };
    save(cx);
    let bytes = std::fs::read_to_string(&report).unwrap();
    let data: serde_json::Value = serde_json::from_str(&bytes).unwrap();
    assert_eq!(data["panel"]["calls"], ROW_LIMIT);
    assert_eq!(data["panel"]["errors"], 1);
    assert_eq!(data["eventCount"], 1);
    assert!(
        !bytes.contains(cap)
            && !bytes.contains(plugin)
            && !bytes.contains("unregistered")
            && !bytes.contains("file.saved")
    );
    std::fs::write(&report, b"existing").unwrap();
    save(cx);
    assert_eq!(std::fs::read(&report).unwrap(), b"existing");
    click(cx, "permission-trace");
    cx.update(|_, cx| {
        assert!(
            view.read(cx)
                .resource_settings
                .plugins
                .permission_trace
                .is_none()
        )
    });
    click(cx, "permission-trace");
    click(cx, "export-debug-counts");
    cx.update(|_, cx| {
        view.update(cx, |shell, cx| {
            shell.finish_permission_trace(stale, true, cx);
            assert!(
                shell
                    .resource_settings
                    .plugins
                    .permission_trace
                    .as_ref()
                    .unwrap()
                    .entries
                    .is_empty()
            );
            let pending = shell.begin_permission_trace(plugin, cap).unwrap();
            shell.navigation_revision += 1;
            shell.finish_permission_trace(pending, true, cx);
            assert!(shell.resource_settings.plugins.permission_trace.is_none());
            assert!(shell.begin_permission_trace(plugin, cap).is_none());
        })
    });
    let late = root.path().join("late.json");
    cx.simulate_new_path_selection(|_| Some(late.clone()));
    cx.run_until_parked();
    assert!(!late.exists());
}
