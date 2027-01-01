//! Device-local plugin controls in Settings → Integrations.
use crate::{data::Node, shell::desktop_plugins::Lifecycle};
use gpui::{Context, Div, FontWeight, SharedString, Window, div, prelude::*, px};
use std::{
    collections::{BTreeMap, VecDeque},
    sync::{Arc, LazyLock},
    time::Duration,
};
use work_host::plugins::{Preferences, Record, background::Command};
use work_plugin_api::{Activation, Contribution, UiSlot};

use super::{HOST_VERSION, Shell};
use crate::shell::{desktop_plugins::PLUGIN_UI, resource_settings::ResourceTab};

// Keep only the supervisor's numeric aggregates. Do not retain recent
// operations, errors, worker logs or any panel/session data.
#[derive(Default, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Totals {
    calls: u64,
    errors: u64,
    total_us: u64,
    peak_us: u64,
    resource_usage: Option<BridgeUsage>,
    recovery: Option<Restarts>,
    process_usage: Option<ProcessUsage>,
}

#[derive(serde::Deserialize)]
#[serde(tag = "status", rename_all_fields = "camelCase")]
enum ProcessUsage {
    Ready {
        cpu_time_us: u64,
        resident_bytes: u64,
    },
    NotRunning,
    Unavailable,
    Unsupported,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct BridgeUsage {
    window_seconds: u64,
    bridge_limit: u64,
    bridge_used: u64,
    rejected: u64,
}
#[derive(serde::Deserialize)]
struct Restarts {
    attempts: u64,
    limit: u64,
}
impl Totals {
    fn record(&mut self, elapsed: Duration, failed: bool) {
        let micros = u64::try_from(elapsed.as_micros()).unwrap_or(u64::MAX);
        self.calls = self.calls.saturating_add(1);
        self.errors = self.errors.saturating_add(u64::from(failed));
        self.total_us = self.total_us.saturating_add(micros);
        self.peak_us = self.peak_us.max(micros);
    }
}

// Bind aggregates and opt-in event history to a single local navigation and registration.
struct LocalScope {
    node: Node,
    navigation: u64,
    registration: u64,
    project: Option<usize>,
}

impl LocalScope {
    fn capture(shell: &Shell) -> Option<Self> {
        Some(Self {
            node: shell.node.as_ref().filter(|node| node.is_local())?.clone(),
            navigation: shell.navigation_revision,
            registration: shell.desktop_plugins.archives.revision,
            project: shell.project,
        })
    }

    fn current(&self, shell: &Shell) -> bool {
        self.navigation == shell.navigation_revision
            && self.registration == shell.desktop_plugins.archives.revision
            && self.project == shell.project
            && shell
                .node
                .as_ref()
                .is_some_and(|node| node.is_local() && self.node.same_connection(node))
    }
}

#[derive(Default)]
pub(super) struct ProjectMetrics {
    scope: Option<LocalScope>,
    totals: BTreeMap<String, Totals>,
}

const MAX_DEBUG_EVENTS: usize = 12;

// Derive wire names from the host lifecycle contract. Never retain caller-supplied strings.
static EVENT_TYPES: LazyLock<Vec<String>> = LazyLock::new(|| {
    use Lifecycle::*;
    [
        SessionOpened,
        SessionClosed,
        SessionArchived,
        ModelChanged,
        ProjectOpened,
        TurnStarted,
        TurnCompleted,
        TurnFailed,
        TurnStopped,
        ToolStarted,
        ToolCompleted,
        Compacted,
        FileSaved,
        GitChanged,
        Idle,
    ]
    .into_iter()
    .filter_map(|kind| serde_json::to_value(kind).ok()?.as_str().map(str::to_owned))
    .collect()
});

#[derive(Default)]
struct DebugEvents {
    count: u64,
    recent: VecDeque<&'static str>,
}

impl DebugEvents {
    fn push(&mut self, kind: &str) {
        let Some(allowed) = EVENT_TYPES.iter().find(|allowed| allowed.as_str() == kind) else {
            return;
        };
        self.count = self.count.saturating_add(1);
        if self.recent.len() == MAX_DEBUG_EVENTS {
            self.recent.pop_front();
        }
        self.recent.push_back(allowed.as_str());
    }
}

#[path = "management/cleanup.rs"]
mod cleanup;
#[path = "management/recovery.rs"]
mod recovery;
#[path = "management/trace.rs"]
mod trace;
pub(super) use trace::Trace;

enum Metrics {
    Unavailable,
    Loading,
    Ready(Totals),
}

pub(super) struct Debugger {
    plugin: String,
    revision: u64,
    digest: String,
    request: Arc<()>,
    metrics: Metrics,
    device: Option<recovery::Status>,
    local: Option<LocalScope>,
    events: DebugEvents,
}

impl Debugger {
    fn current(&self, record: &Record, revision: u64) -> bool {
        self.plugin == record.manifest.id
            && self.revision == revision
            && self.digest == record.sha256
    }

    fn supports_project(record: &Record) -> bool {
        record.enabled
            && !record.development
            && record.manifest.background.is_some()
            && record.inspector_grants.contains("background.run")
            && record
                .inspector_grants
                .iter()
                .any(|grant| grant.starts_with("background.host."))
    }

    fn supports_metrics(record: &Record) -> bool {
        record.enabled
            && !record.development
            && record.inspector_grants.contains("background.run")
            && record
                .manifest
                .background
                .as_ref()
                .is_some_and(|bg| bg.activation != Activation::Project)
            && record.manifest.validate(HOST_VERSION).is_ok()
    }
}

impl Shell {
    /// Record a settled, still-authorized project worker call. The caller checks its worker token.
    pub(in crate::shell) fn record_plugin_metric(
        &mut self,
        plugin: &str,
        elapsed: Duration,
        failed: bool,
    ) {
        if !self.project_worker_active(plugin)
            || self
                .project
                .and_then(|index| self.snapshot.projects.get(index))
                .is_none_or(|p| p.removed)
            || !self
                .desktop_plugins
                .archives
                .records()
                .iter()
                .any(|r| r.manifest.id == plugin && Debugger::supports_project(r))
        {
            return;
        }
        if !self
            .resource_settings
            .plugins
            .project_metrics
            .scope
            .as_ref()
            .is_some_and(|scope| scope.current(self))
        {
            let Some(scope) = LocalScope::capture(self) else {
                return;
            };
            self.resource_settings.plugins.project_metrics = ProjectMetrics {
                scope: Some(scope),
                ..Default::default()
            };
        }
        self.resource_settings
            .plugins
            .project_metrics
            .totals
            .entry(plugin.to_owned())
            .or_default()
            .record(elapsed, failed);
    }

    /// Observe only host event types while the local user has this debugger open.
    pub(in crate::shell) fn record_plugin_debug_event(&mut self, kind: &str) {
        if !self.settings.open || self.automation_section() != Some("settings-plugin-management") {
            return;
        }
        let Some(debugger) = self.resource_settings.plugins.debugger.as_ref() else {
            return;
        };
        let registry = &self.desktop_plugins.archives;
        if !debugger
            .local
            .as_ref()
            .is_some_and(|scope| scope.current(self))
            || !registry
                .records()
                .iter()
                .any(|r| r.enabled && debugger.current(r, registry.revision))
        {
            return;
        }
        if let Some(debugger) = &mut self.resource_settings.plugins.debugger {
            debugger.events.push(kind);
        }
    }

    pub(in crate::shell) fn plugin_management(&self, cx: &Context<Self>) -> Div {
        let catalog = &self.desktop_plugins;
        let records = catalog.archives.records();
        let palette = self.palette;
        let page = &self.resource_settings.plugins;
        let ready = page.pending.is_none();
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(self.text(
                self.tr(
                    "隐藏只影响本机界面，保留插件设置、各入口的显示偏好和提示词模板。",
                    "Hiding a plugin on this device preserves its settings, individual visibility choices and prompt templates.",
                ),
                13.,
                palette.muted,
            ))
            .children(catalog.problems().map(|error| self.text(error.clone(), 13., palette.danger)))
            .children(self.plugin_preference_error().map(|error| self.text(error.to_owned(), 13., palette.danger)))
            .when_some(page.notice.as_ref().and_then(|notice| notice.as_ref().err()), |body, error| {
                body.child(self.text(error.clone(), 13., palette.danger))
            })
            .when(records.is_empty() && catalog.legacy().is_empty(), |body| {
                body.child(self.text(self.tr("尚未安装插件。", "No plugins installed."), 13., palette.muted))
            })
            .when(!records.is_empty(), |body| {
                let label = if page.layout_open {self.tr("返回插件列表", "Back to plugins")} else {self.tr("按槽位排列入口", "Arrange entries by slot")};
                body.child(div().flex().child(self.catalog_text_action("manage-layout",label,true)
                    .debug_selector(|| "manage-layout".into())
                    .on_click(cx.listener(|shell,_,window,cx| shell.toggle_layouts(window, cx)))))
            })
            .when(page.layout_open && !records.is_empty(), |body| body.child(self.plugin_layout(cx)))
            .when(!page.layout_open && !records.is_empty(), |body| {
                self.plugin_access_groups(body, records, page.group_by_grant, cx)
            })
            .children(catalog.legacy().iter().map(|plugin| {
                self.text(format!("{} · {}", plugin.name, self.tr("本机旧版清单", "Local legacy manifest")), 13., palette.muted)
            }))
            .child(div().flex().child(
                self.catalog_text_action("manage-installed-plugins", self.tr("查看已安装插件", "View installed plugins"), ready)
                    .when(ready, |button| button.on_click(cx.listener(|shell, _, window, cx| {
                        shell.show_installed_plugins("", window, cx);
                    }))),
            ))
    }

    fn plugin_access_groups(
        &self,
        body: Div,
        records: &[Record],
        grouped: bool,
        cx: &Context<Self>,
    ) -> Div {
        let label = if grouped {
            self.tr("返回原顺序", "Restore list order")
        } else {
            self.tr("按授权状态分组", "Group by access")
        };
        let mut body = body.child(
            div().flex().child(
                self.catalog_text_action("manage-group", label, true)
                    .debug_selector(|| "manage-group".into())
                    .on_click(cx.listener(move |shell, _, _, cx| {
                        shell.resource_settings.plugins.group_by_grant = !grouped;
                        cx.notify();
                    })),
            ),
        );
        if !grouped {
            return body.children(records.iter().map(|r| self.plugin_management_card(r, cx)));
        }
        for (group, label, enabled, granted) in [
            (
                "granted",
                self.tr("已启用 · 已登记授权", "Enabled · grants recorded"),
                true,
                true,
            ),
            (
                "ungranted",
                self.tr("已启用 · 无登记授权", "Enabled · no grants recorded"),
                true,
                false,
            ),
            ("disabled", self.tr("已停用", "Disabled"), false, false),
        ] {
            let mut members = records
                .iter()
                .filter(|r| {
                    r.enabled == enabled && (!enabled || r.inspector_grants.is_empty() != granted)
                })
                .peekable();
            if members.peek().is_some() {
                body = body
                    .child(
                        self.text(label, 13., self.palette.muted)
                            .debug_selector(|| {
                                crate::frame_probe::selector(format!("manage-group-{group}"))
                            }),
                    )
                    .children(members.map(|r| self.plugin_management_card(r, cx)));
            }
        }
        body
    }

    fn plugin_management_card(&self, record: &Record, cx: &Context<Self>) -> Div {
        let manifest = &record.manifest;
        let id = &manifest.id;
        let palette = self.palette;
        let compatible = manifest.validate(HOST_VERSION).is_ok();
        let active = compatible && record.enabled;
        let ready = self.resource_settings.plugins.pending.is_none();
        let has_ui = manifest.navigation_icons.is_some()
            || manifest
                .contributions
                .iter()
                .any(|item| matches!(item, Contribution::Ui { .. }));
        let expanded = self.resource_settings.plugins.expanded_plugin.as_ref() == Some(id);
        let has_entries = active
            && manifest
                .contributions
                .iter()
                .any(|item| !matches!(item, Contribution::PromptTemplate { .. }));
        let mut actions = div().flex().flex_wrap().items_center().gap_2();
        if has_entries {
            let plugin = id.clone();
            let label = if expanded {
                self.tr("收起入口设置", "Collapse entry settings")
            } else {
                self.tr("入口设置", "Entry settings")
            };
            actions = actions.child(
                self.catalog_text_action(
                    SharedString::from(format!("manage-entries/{id}")),
                    label,
                    true,
                )
                .debug_selector(|| format!("manage-entries/{id}"))
                .on_click(cx.listener(move |shell, _, _, cx| {
                    shell.resource_settings.plugins.expanded_plugin =
                        (!expanded).then(|| plugin.clone());
                    cx.notify();
                })),
            );
        }
        let debugger = self
            .resource_settings
            .plugins
            .debugger
            .as_ref()
            .filter(|debugger| {
                debugger.current(record, self.desktop_plugins.archives.revision)
                    && debugger
                        .local
                        .as_ref()
                        .is_none_or(|scope| scope.current(self))
            });
        if !record.inspector_grants.is_empty() {
            actions = actions.child(self.plugin_permissions_button(record, ready, cx));
        }
        let inspecting = debugger.is_some();
        let inspectable = self.node.as_ref().is_none_or(Node::is_local);
        let plugin = id.clone();
        actions = actions.child(
            self.catalog_text_action(
                SharedString::from(format!("manage-debug/{id}")),
                if inspecting {
                    self.tr("收起调试器", "Close debugger")
                } else {
                    self.tr("插件调试", "Debug plugin")
                },
                inspectable,
            )
            .debug_selector(|| format!("manage-debug/{id}"))
            .when(inspectable, |button| {
                button.on_click(cx.listener(move |shell, _, _, cx| {
                    if inspecting {
                        shell.resource_settings.plugins.debugger = None;
                        shell.resource_settings.plugins.permission_trace = None;
                        cx.notify();
                    } else {
                        shell.inspect_plugin(&plugin, cx);
                    }
                }))
            }),
        );
        if active {
            actions =
                actions.children(self.plugin_detail_items(UiSlot::PluginDetailActions, id, cx));
            for item in &manifest.contributions {
                let Contribution::Ui {
                    id: section,
                    slot: UiSlot::SettingsSections,
                    title,
                    ..
                } = item
                else {
                    continue;
                };
                let target = self.resolve_plugin_target(
                    id.clone(),
                    section.clone(),
                    UiSlot::SettingsSections,
                );
                let button = self
                    .catalog_text_action(
                        SharedString::from(format!("manage-settings/{id}/{section}")),
                        &format!("{} · {title}", self.tr("设置", "Settings")),
                        target.is_some(),
                    )
                    .debug_selector(|| format!("manage-settings/{id}/{section}"));
                actions = actions.child(button.when_some(target, |button, surface| {
                    button.on_click(cx.listener(move |shell, _, window, cx| {
                        shell.open_plugin_settings(surface.clone(), window, cx);
                    }))
                }));
            }
        } else if compatible {
            let plugin = id.clone();
            actions = actions.child(
                self.catalog_text_action(
                    SharedString::from(format!("manage-enable/{id}")),
                    self.tr("启用", "Enable"),
                    ready,
                )
                .when(ready, |button| {
                    button.on_click(cx.listener(move |shell, _, _, cx| {
                        shell.set_plugin_enabled(plugin.clone(), true, cx);
                    }))
                }),
            );
        }
        let plugin = id.clone();
        actions = actions.child(
            self.catalog_text_action(
                SharedString::from(format!("manage-uninstall/{id}")),
                self.tr("前往卸载", "Go to uninstall"),
                ready,
            )
            .debug_selector(|| format!("manage-uninstall/{id}"))
            .when(ready, |button| {
                button.on_click(cx.listener(move |shell, _, window, cx| {
                    shell.show_installed_plugins(&plugin, window, cx);
                }))
            }),
        );
        div()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded(px(8.))
            .border_1()
            .border_color(palette.line)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .min_w_0()
                            .child(
                                self.text(manifest.name.clone(), 15., palette.text)
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .child(self.text(
                                format!("{id} · {}", manifest.version),
                                12.,
                                palette.muted,
                            )),
                    )
                    .when(active && has_ui, |row| {
                        row.child(self.plugin_visibility_switch(id, cx))
                    }),
            )
            .when(!active, |card| {
                let status = if compatible {
                    self.tr("已停用", "Disabled")
                } else {
                    self.tr(
                        "与此工作台版本不兼容",
                        "Incompatible with this Work version",
                    )
                };
                card.child(self.text(status, 13., palette.muted))
            })
            .child(actions)
            .when(active, |card| {
                card.children(self.plugin_cleanup_controls(record, cx))
            })
            .when(active, |card| {
                card.children(self.plugin_detail_items(UiSlot::PluginDetailSections, id, cx))
            })
            .when_some(debugger, |card, debugger| {
                card.child(self.plugin_debugger(record, debugger, cx))
            })
            .when(has_entries && expanded, |card| {
                card.children(self.plugin_entry_settings(manifest, cx))
            })
    }

    fn inspect_plugin(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.node.as_ref().is_some_and(|node| !node.is_local())
            || !self.settings.open
            || self.automation_section() != Some("settings-plugin-management")
            || self.resource_settings.plugins.layout_open
        {
            return;
        }
        let registry = &self.desktop_plugins.archives;
        let Some(record) = registry.records().iter().find(|r| r.manifest.id == id) else {
            return;
        };
        let revision = registry.revision;
        let digest = record.sha256.clone();
        let plugin = id.to_owned();
        if self
            .resource_settings
            .plugins
            .debugger
            .as_ref()
            .is_none_or(|debugger| !debugger.current(record, revision))
        {
            self.resource_settings.plugins.permission_trace = None;
        }
        let request = Arc::new(());
        let mut debugger = Debugger {
            plugin: plugin.clone(),
            digest: digest.clone(),
            revision,
            request: request.clone(),
            metrics: Metrics::Unavailable,
            device: None,
            local: LocalScope::capture(self),
            events: DebugEvents::default(),
        };
        if Debugger::supports_metrics(record)
            && let Some(workers) = cx.try_global::<crate::PluginWorkers>()
            && let Some(node) = self.node.as_ref().filter(|node| node.is_local())
        {
            let client = workers.0.client.clone();
            debugger.metrics = Metrics::Loading;
            let job = node.provider_request_runtime().spawn(async move {
                let result = client
                    .invoke(&plugin, revision, &digest, Command::Metrics)
                    .await
                    .ok()?;
                let totals = serde_json::from_value::<Totals>(result).ok()?;
                let state = client
                    .invoke(&plugin, revision, &digest, Command::Status)
                    .await
                    .ok()?;
                Some((
                    totals,
                    serde_json::from_value::<recovery::Status>(state).ok()?,
                ))
            });
            cx.spawn(async move |shell, cx| {
                let totals = job.await.ok().flatten();
                let _ = shell.update(cx, |shell, cx| {
                    if !shell
                        .resource_settings
                        .plugins
                        .debugger
                        .as_ref()
                        .and_then(|d| d.local.as_ref())
                        .is_some_and(|scope| scope.current(shell))
                    {
                        return;
                    }
                    let registry = &shell.desktop_plugins.archives;
                    if let Some(current) = &mut shell.resource_settings.plugins.debugger
                        && Arc::ptr_eq(&current.request, &request)
                        && registry.records().iter().any(|r| {
                            current.current(r, registry.revision) && Debugger::supports_metrics(r)
                        })
                    {
                        if let Some((totals, state)) = totals {
                            current.metrics = Metrics::Ready(totals);
                            current.device = Some(state);
                        } else {
                            current.metrics = Metrics::Unavailable;
                        }
                        cx.notify();
                    }
                });
            })
            .detach();
        }
        self.resource_settings.plugins.debugger = Some(debugger);
        cx.notify();
    }

    fn plugin_debugger(&self, record: &Record, debugger: &Debugger, cx: &Context<Self>) -> Div {
        let plugin = record.manifest.id.clone();
        let palette = self.palette;
        let rows = self.plugin_debug_rows(record);
        let totals_summary = |label: &str, totals: &Totals| {
            format!(
                "{label} {} · {} {} · {} {} µs · {} {} µs",
                totals.calls,
                self.tr("失败", "Failures"),
                totals.errors,
                self.tr("总耗时", "Total"),
                totals.total_us,
                self.tr("最长耗时", "Peak"),
                totals.peak_us
            )
        };
        let local = debugger
            .local
            .as_ref()
            .is_some_and(|scope| scope.current(self))
            && record.enabled;
        let project = local
            && Debugger::supports_project(record)
            && self
                .project
                .and_then(|index| self.snapshot.projects.get(index))
                .is_some_and(|p| !p.removed);
        let summary = match &debugger.metrics {
            Metrics::Unavailable => self
                .tr(
                    "设备后台调用统计不可用",
                    "Device worker metrics unavailable",
                )
                .to_owned(),
            Metrics::Loading => self
                .tr(
                    "正在读取设备后台调用统计…",
                    "Reading device worker metrics…",
                )
                .to_owned(),
            Metrics::Ready(totals) => {
                let mut summary =
                    totals_summary(self.tr("设备后台调用", "Device worker calls"), totals);
                if let Some(u) = &totals.resource_usage {
                    summary.push_str(&format!(
                        " · {} {}/{} ({} s) · {} {}",
                        self.tr("桥接", "Bridge"),
                        u.bridge_used,
                        u.bridge_limit,
                        u.window_seconds,
                        self.tr("已拒绝", "Rejected"),
                        u.rejected
                    ));
                }
                if let Some(r) = &totals.recovery {
                    summary.push_str(&format!(
                        " · {} {}/{}",
                        self.tr("自动重启", "Restarts"),
                        r.attempts,
                        r.limit
                    ));
                }
                summary
            }
        };
        let process = match &debugger.metrics {
            Metrics::Ready(totals)
                if local
                    && !self.desktop_plugins.preferences.safe_mode()
                    && Debugger::supports_metrics(record) =>
            {
                totals.process_usage.as_ref()
            }
            _ => None,
        };
        let refresh = !matches!(debugger.metrics, Metrics::Loading);
        div()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .bg(palette.subtle)
            .rounded(px(6.))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .when(!project || Debugger::supports_metrics(record), |row| {
                        row.child(self.text(summary, 13., palette.text))
                    })
                    .when(project, |row| {
                        let metrics = &self.resource_settings.plugins.project_metrics;
                        let empty = Totals::default();
                        let totals = metrics
                            .scope
                            .as_ref()
                            .filter(|scope| scope.current(self))
                            .and_then(|_| metrics.totals.get(&record.manifest.id))
                            .unwrap_or(&empty);
                        row.child(self.text(
                            totals_summary(self.tr("项目后台调用", "Project worker calls"), totals),
                            13.,
                            palette.text,
                        ))
                    })
                    .child(
                        self.catalog_text_action(
                            SharedString::from(format!("debug-refresh/{plugin}")),
                            self.tr("刷新", "Refresh"),
                            refresh,
                        )
                        .debug_selector(|| format!("debug-refresh/{plugin}"))
                        .when(refresh, |button| {
                            button.on_click(
                                cx.listener(move |shell, _, _, cx| {
                                    shell.inspect_plugin(&plugin, cx)
                                }),
                            )
                        }),
                    ),
            )
            .children(process.map(|usage| {
                let label = match usage {
                    ProcessUsage::Ready {
                        cpu_time_us,
                        resident_bytes,
                    } => format!(
                        "{} {cpu_time_us} µs · {} {resident_bytes} B",
                        self.tr("进程累计 CPU 时间", "Process CPU time"),
                        self.tr("驻留内存", "Resident memory")
                    ),
                    ProcessUsage::NotRunning => self
                        .tr("采样时进程未运行", "Process stopped at sampling time")
                        .to_owned(),
                    ProcessUsage::Unavailable => self
                        .tr("进程统计不可用", "Process metrics unavailable")
                        .to_owned(),
                    ProcessUsage::Unsupported => self
                        .tr(
                            "当前平台不支持进程统计",
                            "Process metrics unsupported on this platform",
                        )
                        .to_owned(),
                };
                self.text(label, 13., palette.text)
                    .debug_selector(|| crate::frame_probe::selector("worker-process-usage".into()))
            }))
            .when(local, |body| {
                body.children(self.worker_controls(debugger, cx))
                    .child(self.diagnostic_export_button(debugger, cx))
                    .child(self.permission_activity(record, cx))
            })
            .when(project, |body| {
                body.children(self.project_action_controls(&record.manifest.id, cx))
            })
            .when(local, |body| {
                let events = &debugger.events;
                body.child(self.text(
                    format!(
                        "{} ({})",
                        self.tr(
                            "本机实时事件 · 最新在前",
                            "Local live events · newest first"
                        ),
                        events.count
                    ),
                    13.,
                    palette.text,
                ))
                .children(
                    events
                        .recent
                        .iter()
                        .rev()
                        .map(|kind| self.text(*kind, 12., palette.muted)),
                )
            })
            .child(self.text(
                format!(
                    "{} ({})",
                    self.tr("已批准权限", "Approved capabilities"),
                    record.inspector_grants.len()
                ),
                13.,
                palette.text,
            ))
            .children(
                record
                    .inspector_grants
                    .iter()
                    .map(|grant| self.text(grant.clone(), 12., palette.muted)),
            )
            .child(self.text(
                format!(
                    "{} ({})",
                    self.tr("槽位与挂载状态", "Slots and mounts"),
                    rows.len()
                ),
                13.,
                palette.text,
            ))
            .children(
                rows.into_iter()
                    .map(|row| self.text(row, 12., palette.muted)),
            )
    }

    fn plugin_visibility_switch(&self, id: &str, cx: &Context<Self>) -> Div {
        let hidden = self.desktop_plugins.ui_hidden(id);
        let toggle = self
            .setting_switch(SharedString::from(format!("manage-visible/{id}")), !hidden)
            .debug_selector(|| format!("manage-visible/{id}"));
        let toggle = if self.plugin_ui.saving {
            toggle.opacity(0.5).cursor_default().tab_stop(false)
        } else {
            let plugin = id.to_owned();
            toggle.on_click(cx.listener(move |shell, _, _, cx| {
                let plugin = plugin.clone();
                shell.save_plugin_preference(
                    move || Preferences::set_hidden(&plugin, PLUGIN_UI, !hidden),
                    cx,
                );
            }))
        };
        div()
            .flex()
            .items_center()
            .child(self.text(self.tr("显示插件", "Show plugin"), 13., self.palette.text))
            .child(toggle)
    }

    fn show_installed_plugins(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.resource_settings.plugins.preview = None;
        self.resource_search.clear();
        self.resource_search.buffer.replace(None, id);
        self.change_catalog_view(ResourceTab::Plugins, false, false, cx);
        self.open_discovery_settings(window, cx);
    }
}

#[cfg(all(test, feature = "ui-tests"))]
#[gpui::test]
fn hidden_plugin_settings_and_uninstall_destination(cx: &mut gpui::TestAppContext) {
    use crate::shell::{desktop_plugins::Store, workbench::Workbench};
    use serde_json::json;
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::updates::Updates::initialize(vec![], cx);
    });
    let manifest: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../../../examples/work-plugin-ui/plugin.json"
    ))
    .unwrap();
    let store = Store(
        serde_json::from_value(json!({
            "records": [{"manifest": manifest, "enabled": true, "sha256": "a".repeat(64)}]
        }))
        .unwrap(),
    );
    let layout: serde_json::Value = serde_json::from_slice(
        &Preferences::default()
            .export_layout(&store, HOST_VERSION)
            .unwrap(),
    )
    .unwrap();
    let preferences = serde_json::from_value(json!({
        "plugins": {"review-workbench-ui": {"@ui": {"hidden": true}}},
        "layout_presets": {"Visible": layout}
    }))
    .unwrap();
    let (_, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| {
            let mut shell = Shell::new(
                crate::data::Snapshot::fixture(),
                None,
                window.appearance(),
                cx,
            );
            shell.desktop_plugins.set_archives(store);
            shell.desktop_plugins.set_preferences(preferences);
            // Keep the fixture offline when switching to the installed catalog.
            shell.resource_settings.plugins.index = Some(Err(String::new()));
            shell
        });
        crate::prepare_node_view(&view, window, cx, false);
        Workbench::root(view, window, cx)
    });
    cx.simulate_resize(gpui::size(px(1200.), px(800.)));
    cx.run_until_parked();
    let view = cx.update(|window, cx| {
        Workbench::from_window(window, cx)
            .unwrap()
            .read(cx)
            .active()
    });
    cx.update(|window, cx| {
        view.update(cx, |shell, cx| {
            shell
                .desktop_settings_section("settings-plugin-management", window, cx)
                .unwrap();
        })
    });
    cx.run_until_parked();
    for (selector, visible) in [
        ("manage-debug/review-workbench-ui", true),
        ("manage-debug/review-workbench-ui", false),
    ] {
        let button = cx.debug_bounds(selector).unwrap();
        cx.simulate_click(button.center(), Default::default());
        cx.run_until_parked();
        // With no local node even a genuine type must not enter the event viewer.
        cx.update(|_, cx| {
            view.update(cx, |shell, _| {
                shell.record_plugin_debug_event("tool.started");
                shell.record_plugin_metric("review-workbench-ui", Duration::from_secs(1), true);
                assert!(
                    shell
                        .resource_settings
                        .plugins
                        .project_metrics
                        .totals
                        .is_empty()
                );
            })
        });
        // GPUI retains old selector bounds. Verify the live state after closing.
        if visible {
            assert!(
                cx.debug_bounds("debug-refresh/review-workbench-ui")
                    .is_some()
            );
        }
        cx.update(|_, cx| {
            let shell = view.read(cx);
            let registry = &shell.desktop_plugins.archives;
            if visible {
                let debug = shell.resource_settings.plugins.debugger.as_ref().unwrap();
                assert!(debug.current(&registry.records()[0], registry.revision));
                assert!(!debug.current(&registry.records()[0], registry.revision + 1));
                assert!(matches!(debug.metrics, Metrics::Unavailable));
                assert_eq!(debug.events.count, 0);
            } else {
                assert!(shell.resource_settings.plugins.debugger.is_none());
            }
        });
    }
    for grouped in [true, false] {
        let button = cx.debug_bounds("manage-group").unwrap();
        cx.simulate_click(button.center(), Default::default());
        cx.run_until_parked();
        assert_eq!(
            crate::frame_probe::painted(cx, "manage-group-ungranted"),
            grouped
        );
        assert!(!crate::frame_probe::painted(cx, "manage-group-granted"));
        cx.update(|_, cx| assert_eq!(view.read(cx).desktop_plugins.archives.records().len(), 1));
    }
    for visible in [true, false] {
        let button = cx.debug_bounds("manage-layout").unwrap();
        cx.simulate_click(button.center(), Default::default());
        cx.run_until_parked();
        cx.update(|_, cx| assert_eq!(view.read(cx).resource_settings.plugins.layout_open, visible));
        let active_control = if visible {
            "plugin-drag/review-workbench-ui/home"
        } else {
            "manage-visible/review-workbench-ui"
        };
        assert!(cx.debug_bounds(active_control).is_some());
        if visible {
            for id in ["layout-import", "layout-export", "layout-save"] {
                assert!(cx.debug_bounds(id).is_some());
            }
            for id in ["layout-apply/0", "layout-delete/0"] {
                let button = cx.debug_bounds(id).unwrap();
                cx.simulate_click(button.center(), Default::default());
                cx.run_until_parked();
                assert!(cx.debug_bounds("layout-confirm").is_some());
                cx.update(|_, cx| {
                    assert!(
                        view.read(cx)
                            .resource_settings
                            .plugins
                            .layouts
                            .review_pending()
                    )
                });
                let button = cx.debug_bounds("layout-cancel").unwrap();
                cx.simulate_click(button.center(), Default::default());
                cx.run_until_parked();
                cx.update(|_, cx| {
                    let shell = view.read(cx);
                    assert!(!shell.plugin_ui.saving);
                    assert!(!shell.resource_settings.plugins.layouts.review_pending());
                    assert!(shell.desktop_plugins.ui_hidden("review-workbench-ui"));
                    assert_eq!(
                        shell.desktop_plugins.preferences.layout_presets().count(),
                        1
                    );
                });
            }
        }
    }
    for selector in [
        "manage-entries/review-workbench-ui",
        "manage-settings/review-workbench-ui/review-settings",
        "manage-uninstall/review-workbench-ui",
    ] {
        cx.update(|window, cx| {
            view.update(cx, |shell, cx| {
                assert_eq!(shell.plugin_settings_matches("").count(), 0);
                shell
                    .desktop_settings_section("settings-plugin-management", window, cx)
                    .unwrap();
            })
        });
        cx.run_until_parked();
        assert!(
            cx.debug_bounds("manage-visible/review-workbench-ui")
                .is_some()
        );
        let button = cx.debug_bounds(selector).unwrap();
        cx.simulate_click(button.center(), Default::default());
        cx.run_until_parked();
        cx.update(|_, cx| {
            let shell = view.read(cx);
            if selector.starts_with("manage-entries/") {
                assert_eq!(
                    shell.resource_settings.plugins.expanded_plugin.as_deref(),
                    Some("review-workbench-ui")
                );
            } else if selector.starts_with("manage-settings/") {
                assert_eq!(
                    shell.plugin_settings_title().as_deref(),
                    Some("Review workbench preferences")
                );
            } else {
                assert!(shell.resource_tab == Some(ResourceTab::Plugins));
                assert!(shell.resource_settings.plugins.installed);
                assert_eq!(shell.resource_search.buffer.text, "review-workbench-ui");
                assert_eq!(shell.desktop_plugins.archives.records().len(), 1);
            }
        });
    }
}

#[cfg(test)]
#[test]
fn device_metrics_require_numeric_aggregates() {
    let totals: Totals = serde_json::from_value(
        serde_json::json!({"calls":4,"errors":1,"totalUs":9,"peakUs":5,"recent":[]}),
    )
    .unwrap();
    assert_eq!(
        (totals.calls, totals.errors, totals.total_us, totals.peak_us),
        (4, 1, 9, 5)
    );
    assert!(totals.process_usage.is_none());
    let mut sample = serde_json::json!({"calls":4,"errors":1,"totalUs":9,"peakUs":5,"processUsage":{"status":"Ready","cpuTimeUs":2300,"residentBytes":65536}});
    assert!(matches!(
        serde_json::from_value::<Totals>(sample.clone())
            .unwrap()
            .process_usage,
        Some(ProcessUsage::Ready {
            cpu_time_us: 2300,
            resident_bytes: 65536
        })
    ));
    sample["processUsage"]["cpuTimeUs"] = serde_json::json!(-1);
    assert!(serde_json::from_value::<Totals>(sample).is_err());
    assert!(serde_json::from_value::<Totals>(serde_json::json!({"calls":"4","errors":0})).is_err());
}

#[cfg(test)]
#[test]
fn project_totals_saturate_and_events_keep_only_known_types() {
    let mut totals = Totals::default();
    totals.record(Duration::from_micros(7), false);
    totals.record(Duration::from_micros(3), true);
    assert_eq!(
        (totals.calls, totals.errors, totals.total_us, totals.peak_us),
        (2, 1, 10, 7)
    );
    totals.record(Duration::MAX, true);
    assert_eq!((totals.total_us, totals.peak_us), (u64::MAX, u64::MAX));
    let mut events = DebugEvents::default();
    for kind in [
        "",
        "tool",
        "tool.started extra",
        "turn.failed\nbody",
        "session.opened/1",
    ] {
        events.push(kind);
    }
    assert_eq!(events.count, 0);
    events.push("session.opened");
    for _ in 0..MAX_DEBUG_EVENTS {
        events.push("tool.completed");
    }
    assert_eq!(events.count, MAX_DEBUG_EVENTS as u64 + 1);
    assert_eq!(events.recent.len(), MAX_DEBUG_EVENTS);
    assert!(events.recent.iter().all(|kind| *kind == "tool.completed"));
}
