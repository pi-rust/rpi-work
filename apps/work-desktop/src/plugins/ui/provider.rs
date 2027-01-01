//! Workspace providers use the inspector's identity and grant, but never its
//! JavaScript bridge. Native UI alone initiates a launch or changes routing.
use super::*;
use gpui::{PromptButton, PromptLevel, canvas};
use std::{
    path::Path,
    time::{Duration, Instant},
};
use work_host::plugins::Store;
use work_plugin_api::{LAUNCH_WORKSPACE, WORKSPACE_TERMINAL};
mod bridge;
mod checkout;
mod context;
mod follow;
mod recovery;
mod review;
mod runtime;
pub(in crate::shell) use runtime::{WorkspaceZip, cleanup_runtime};
mod usage;
mod view;

// Values returned by the AppKit workspace readiness probe.
const READY: i32 = 2;
const WATCH: Duration = Duration::from_secs(1);
const PAGE_TIMEOUT: Duration = Duration::from_secs(45);
const PREF_OWNER: &str = "workrpi.host";
const PREF_ITEM: &str = "workspace";

#[derive(Default)]
pub(super) struct Provider {
    running: Option<Instance>,
    capture_epoch: Arc<()>,
    pub(super) pending: Option<Arc<()>>,
    failed: bool,
    visited: Option<Binding>,
}
struct Instance {
    surface: Surface,
    root: String,
    digest: String,
    view: view::View,
    service: runtime::Service,
    _watch: Task<()>,
    _layout: Option<Task<()>>,
    resume: Option<bridge::Resume>,
    drafts: bool,
    draft_navigation: Option<u64>,
    draft_epoch: Arc<()>,
    can_follow: bool,
    can_review: bool,
    recovery: Option<recovery::Recovery>,
    context_epoch: Option<Arc<()>>,
    review: Option<review::Review>,
    captures: Vec<review::snapshot::Capture>,
    conflict: Option<review::peers::Notice>,
    active_file: Option<String>,
    follow: Option<follow::Follow>,
    appearance: Option<(&'static str, bool)>,
    stalled_since: Option<Instant>,
    started: Instant,
    preferred: bool,
    monitor: Option<usage::Monitor>,
    last_state: i32,
    idle_suspend: Option<bool>,
    separate_window: bool,
    detached: bool,
    terminal: bool,
}

impl Provider {
    pub(super) fn detached(&self) -> bool {
        self.running.as_ref().is_some_and(|a| a.view.detached())
    }
    pub(super) fn hide(&mut self) {
        Arc::make_mut(&mut self.capture_epoch);
        if let Some(app) = &mut self.running {
            app.follow = None;
            app.stop_recovery();
            app.monitor = None;
            app.captures.clear();
            app.conflict = None;
            if let Some(epoch) = app.context_epoch.as_mut() {
                Arc::make_mut(epoch);
            }
            app.active_file = None;
            if app.draft_navigation.take().is_some() {
                Arc::make_mut(&mut app.draft_epoch);
                app.view.context(&serde_json::json!({"resetDraft":true}));
            }
            app.close_review();
            app.view.hide()
        }
    }
    pub(super) fn reset(&mut self) {
        *self = Self::default()
    }
}

impl Shell {
    fn provider_root(&self, target: &Surface) -> Option<&str> {
        let project = self.snapshot.projects.get(self.project?)?;
        (self.node.as_ref()?.is_local()
            && !project.removed
            && target.binding.scope == UiScope::Project
            && target.binding.project.as_deref() == Some(project.id.as_str())
            && self.plugin_surface(target, UiSlot::InspectorTabs).is_some())
        .then_some(project.path.as_str())
    }
    fn provider_granted(&self, target: &Surface, digest: &str) -> bool {
        self.desktop_plugins.archives.records().iter().any(|r| {
            r.enabled
                && r.manifest.id == target.key.plugin
                && r.sha256 == digest
                && r.inspector_grants.contains(LAUNCH_WORKSPACE)
        })
    }
    fn provider_selected(&self) -> bool {
        self.plugin_ui
            .provider
            .running
            .as_ref()
            .is_some_and(|app| self.plugin_ui.inspector.as_ref() == Some(&app.surface))
    }
    pub(in crate::shell) fn hide_native_project_tabs(&self) -> bool {
        self.provider_selected()
            && self
                .plugin_ui
                .provider
                .running
                .as_ref()
                .is_some_and(|app| app.preferred && app.view.state() >= READY)
    }
    pub(in crate::shell) fn workspace_running(&self) -> bool {
        self.plugin_ui.provider.running.is_some()
    }
    pub(in crate::shell) fn protect_workspace(
        &mut self,
        plugin: Option<&str>,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.plugin_ui.provider.running.as_ref().is_some_and(|app| {
            plugin.is_none_or(|id| id == app.surface.key.plugin) && app.view.state() != READY
        }) {
            if self
                .plugin_ui
                .provider
                .running
                .as_ref()
                .is_some_and(|a| a.view.sleeping())
            {
                self.show_workbench_notice(
                    self.tr(
                        "请先打开休眠中的工作区，核对保存状态后再试。",
                        "Open the sleeping workspace and check its save status before retrying.",
                    ),
                    Duration::from_secs(5),
                    cx,
                );
                return true;
            }
            self.show_workbench_notice(
                self.tr(
                    "工作区尚未确认保存状态。请先保存、稍后重试或手动结束工作区。",
                    "Save your workspace edits and retry, or explicitly stop the workspace first.",
                ),
                Duration::from_secs(5),
                cx,
            );
            return true;
        }
        false
    }
    fn remember_provider(&mut self, preferred: bool, cx: &mut Context<Self>) {
        let Some(app) = self.plugin_ui.provider.running.as_mut() else {
            return;
        };
        app.preferred = preferred;
        let Some(key) = app.surface.binding.project.clone() else {
            return;
        };
        let value = if preferred {
            serde_json::json!([
                app.surface.key.plugin,
                app.surface.key.contribution,
                app.digest
            ])
        } else {
            Value::Null
        };
        self.save_plugin_preference(
            move || Preferences::set_value(PREF_OWNER, PREF_ITEM, &key, value),
            cx,
        );
        cx.notify();
    }
    pub(super) fn sync_workspace(&mut self, visible: bool) {
        self.invalidate_review();
        self.invalidate_recovery();
        if visible
            && self.provider_selected()
            && let Some(app) = self.plugin_ui.provider.running.as_mut()
            && app.drafts
            && app.draft_navigation != Some(self.navigation_revision)
        {
            app.view.context(&serde_json::json!({"resetDraft":true}));
            Arc::make_mut(&mut app.draft_epoch);
            app.draft_navigation = Some(self.navigation_revision);
        }
        let state = &self.plugin_ui.provider;
        if let Some(app) = &state.running {
            if self.provider_root(&app.surface) != Some(&app.root)
                || !self.provider_granted(&app.surface, &app.digest)
            {
                self.plugin_ui.provider.reset();
                return;
            }
            if !visible || !self.provider_selected() {
                self.plugin_ui.provider.hide();
            } else if app
                .follow
                .as_ref()
                .is_some_and(|follow| !follow.current(self))
                && let Some(app) = self.plugin_ui.provider.running.as_mut()
            {
                app.follow = None;
            }
            return;
        }
        let Some(binding) = self.plugin_binding(UiScope::Project) else {
            return;
        };
        if !visible || state.visited.as_ref() == Some(&binding) {
            return;
        }
        self.plugin_ui.provider.visited = Some(binding.clone());
        if self.plugin_ui.inspector.is_some()
            || !matches!(
                self.files.tab,
                crate::shell::project_files::Tab::Files | crate::shell::project_files::Tab::Changes
            )
        {
            return;
        }
        let Some(Value::Array(pref)) = binding.project.as_ref().and_then(|id| {
            self.desktop_plugins
                .preferences
                .value(PREF_OWNER, PREF_ITEM, id)
        }) else {
            return;
        };
        let [
            Value::String(plugin),
            Value::String(contribution),
            Value::String(digest),
        ] = pref.as_slice()
        else {
            return;
        };
        let target = Surface {
            binding,
            key: Key {
                plugin: plugin.clone(),
                contribution: contribution.clone(),
            },
        };
        if self.provider_root(&target).is_some()
            && self.provider_granted(&target, digest)
            && !self.plugin_ui.closed_tabs.contains(&target.key)
        {
            // Preferences select the launch page only; they never authorize execution.
            self.plugin_ui.inspector = Some(target);
        }
    }
    pub(in crate::shell) fn route_workspace(
        &mut self,
        path: &str,
        line: Option<u32>,
        diff: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(app) = &self.plugin_ui.provider.running else {
            return false;
        };
        if !app.preferred
            || app.view.state() < READY
            || !crate::data::plugin_project::visible(path)
            || self.provider_root(&app.surface) != Some(&app.root)
            || !self.provider_granted(&app.surface, &app.digest)
            || self.retained_edits().any(|(edit, _)| {
                edit.id.path == path
                    && Some(&edit.id.project) == app.surface.binding.project.as_ref()
            })
        {
            return false;
        }
        let target = app.surface.clone();
        app.view
            .event(serde_json::json!({"kind":if diff{"diff"}else{"file"},"path":path,"line":line}));
        if !self.provider_selected() {
            self.set_plugin_panel(target, window)
        } else {
            self.reveal_inspector(window)
        }
        cx.notify();
        true
    }
    pub(super) fn stop_provider_tab(
        &mut self,
        key: &Key,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(app) = &self.plugin_ui.provider.running else {
            return false;
        };
        if app.surface.key != *key {
            return false;
        }
        let identity = app.started;
        let target = key.clone();
        let answer = window.prompt(
            PromptLevel::Warning,
            self.tr("结束工作区？", "Stop workspace?"),
            Some(self.tr(
                "请先在工作区保存修改。结束将关闭编辑器和正在运行的任务。",
                "Save your edits first. Stopping closes editors and running tasks.",
            )),
            &[
                PromptButton::cancel(self.tr("返回", "Go back")),
                PromptButton::ok(self.tr("结束", "Stop")),
            ],
            cx,
        );
        cx.spawn_in(window, async move |shell, cx| {
            if answer.await != Ok(1) {
                return;
            }
            let _ = cx.update(|window, cx| {
                shell.update(cx, |shell, cx| {
                    if shell
                        .plugin_ui
                        .provider
                        .running
                        .as_ref()
                        .is_some_and(|a| a.started == identity)
                    {
                        shell.plugin_ui.provider.running = None;
                        shell.close_plugin_tab(&target, window, cx);
                    }
                })
            });
        })
        .detach();
        true
    }
    fn toggle_provider_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(a) = self.plugin_ui.provider.running.as_ref() else {
            return;
        };
        let (started, revision, nav, detached) = (
            a.started,
            self.desktop_plugins.archives.revision,
            self.navigation_revision,
            a.view.detached(),
        );
        let (plugin, digest, project) = (
            a.surface.key.plugin.clone(),
            a.digest.clone(),
            a.service.project.clone(),
        );
        let pool = cx.background_executor().clone();
        cx.spawn_in(window, async move |shell, cx| {
            let lease = pool.spawn(async move {
                let grant = Store::admit_inspector_call(
                    revision, &plugin, &digest, LAUNCH_WORKSPACE,
                ).ok()?;
                project.current().then_some(grant)
            }).await;
            let Some(_lease) = lease else {return};
            let _ = shell.update_in(cx, |s, w, cx| {
                let Some(app) = s.plugin_ui.provider.running.as_ref() else {return};
                if !app.separate_window
                    || app.started != started
                    || app.view.detached() != detached
                    || app.view.state() < READY
                    || s.navigation_revision != nav
                    || s.desktop_plugins.archives.revision != revision
                    || !s.provider_selected()
                    || !s.plugin_panel_visible(UiSlot::InspectorTabs,w)
                    || s.provider_root(&app.surface) != Some(&app.root)
                    || !s.provider_granted(&app.surface,&app.digest)
                {
                    return;
                }
                if !app.view.toggle_window(w, s.tr("项目工作区", "Project workspace")) {
                    let message = s.tr(
                        "请结束输入法组字或等待工作区就绪后重试。",
                        "Finish composing text or wait for the workspace to be ready before retrying.",
                    );
                    s.show_workbench_notice(message, Duration::from_secs(4), cx);
                }
                cx.notify();
            });
        }).detach();
    }
    pub(super) fn provider_panel(
        &self,
        doc: &InspectorDocument,
        html: &str,
        cx: &Context<Self>,
    ) -> AnyElement {
        let content = div().flex().flex_col().flex_1().min_h_0().gap_2().p_2();
        let state = &self.plugin_ui.provider;
        if self.provider_selected() {
            let shell = cx.weak_entity();
            let selected = state.running.as_ref().is_some_and(|v| v.preferred);
            let excerpts = state
                .running
                .as_ref()
                .is_some_and(|a| a.drafts && a.last_state >= READY);
            return content
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_1()
                        .child(
                            self.button(
                                "workspace-default",
                                if selected {
                                    self.tr("恢复原生入口", "Restore native tabs")
                                } else {
                                    self.tr(
                                        "设为项目默认并隐藏原生入口",
                                        "Use as project default and hide native tabs",
                                    )
                                },
                            )
                            .on_click(
                                cx.listener(move |s, _, _, cx| s.remember_provider(!selected, cx)),
                            ),
                        )
                        .when(
                            state
                                .running
                                .as_ref()
                                .is_some_and(|a| a.separate_window && a.last_state >= READY),
                            |row| {
                                let label = if state.detached() {
                                    self.tr("移回侧栏", "Dock in sidebar")
                                } else {
                                    self.tr("独立窗口", "Separate window")
                                };
                                row.child(self.button("workspace-window", label).on_click(
                                    cx.listener(|s, _, w, cx| s.toggle_provider_window(w, cx)),
                                ))
                            },
                        )
                        .when(
                            state.running.as_ref().is_some_and(|a| {
                                a.can_follow && a.review.is_none() && a.last_state >= READY
                            }),
                            |row| {
                                let label = match state
                                    .running
                                    .as_ref()
                                    .and_then(|app| app.follow.as_ref())
                                {
                                    Some(follow) if follow.running() > 0 => format!(
                                        "{} {} · {}",
                                        self.tr("写入中", "Writing"),
                                        follow.running(),
                                        self.tr("停止跟随", "Stop following")
                                    ),
                                    Some(_) => self.tr("停止跟随", "Stop following").to_owned(),
                                    None => {
                                        self.tr("跟随本会话写入", "Follow session edits").to_owned()
                                    }
                                };
                                row.child(self.button("workspace-follow", &label).on_click(
                                    cx.listener(|s, _, w, cx| s.toggle_workspace_follow(w, cx)),
                                ))
                            },
                        )
                        .when(excerpts, |row| {
                            row.child(
                                self.button(
                                    "workspace-selection",
                                    self.tr("引用选区", "Quote selection"),
                                )
                                .on_click(cx.listener(
                                    |s, _, w, cx| {
                                        s.workspace_excerpt(view::Request::Selection, w, cx)
                                    },
                                )),
                            )
                            .child(
                                self.button(
                                    "workspace-diagnostics",
                                    self.tr("引用诊断", "Quote diagnostics"),
                                )
                                .on_click(cx.listener(
                                    |s, _, w, cx| {
                                        s.workspace_excerpt(view::Request::Diagnostics, w, cx)
                                    },
                                )),
                            )
                        })
                        .child(
                            self.button(
                                "workspace-usage",
                                if state.running.as_ref().is_some_and(|a| a.monitor.is_some()) {
                                    self.tr("隐藏资源用量", "Hide usage")
                                } else {
                                    self.tr("资源用量", "Resource usage")
                                },
                            )
                            .on_click(cx.listener(|s, _, _, cx| {
                                if s.provider_selected()
                                    && let Some(a) = s.plugin_ui.provider.running.as_mut()
                                {
                                    a.monitor = if a.monitor.is_some() {
                                        None
                                    } else {
                                        Some(usage::Monitor::default())
                                    };
                                    cx.notify();
                                }
                            })),
                        )
                        .when_some(
                            state.running.as_ref().and_then(|a| a.idle_suspend),
                            |row, enabled| {
                                let label = if enabled {
                                    self.tr("关闭隐藏休眠", "Disable idle sleep")
                                } else {
                                    self.tr("隐藏后休眠", "Sleep when hidden")
                                };
                                row.child(self.button("workspace-idle", label).on_click(
                                    cx.listener(move |s, _, _, cx| {
                                        if s.provider_selected()
                                            && let Some(app) = s.plugin_ui.provider.running.as_mut()
                                            && app.idle_suspend == Some(enabled)
                                        {
                                            app.idle_suspend = Some(!enabled);
                                            cx.notify();
                                        }
                                    }),
                                ))
                            },
                        )
                        .child(
                            self.button("workspace-stop", self.tr("结束", "Stop"))
                                .on_click(cx.listener(|s, _, window, cx| {
                                    if let Some(key) =
                                        s.plugin_ui.inspector.as_ref().map(|t| t.key.clone())
                                    {
                                        s.stop_provider_tab(&key, window, cx);
                                    }
                                })),
                        ),
                )
                .when(state.detached(), |panel| {
                    panel.child(self.text(
                        self.tr(
                            "关闭独立窗口可移回侧栏，工作区会继续运行。",
                            "Close the separate window to dock it here and keep editing.",
                        ),
                        12.,
                        self.palette.muted,
                    ))
                })
                .children(self.workspace_usage(cx))
                .children(self.peer_notice(cx))
                .children(self.recovery_controls(cx))
                .children(self.capture_controls(cx))
                .children(self.review_controls(cx))
                .child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, (), window, cx| {
                            window.defer(cx, move |window, cx| {
                                let _ = shell.update(cx, |s, _| {
                                    if s.provider_selected()
                                        && s.plugin_panel_visible(UiSlot::InspectorTabs, window)
                                        && let Some(app) = &s.plugin_ui.provider.running
                                    {
                                        app.view.mount(window, bounds);
                                    }
                                });
                            });
                        },
                    )
                    .flex_1()
                    .min_h_0()
                    .w_full(),
                )
                .into_any_element();
        }
        let spec = runtime::Spec::parse(html);
        let unavailable = spec.is_none() || self.provider_root(&doc.surface).is_none();
        let note = if unavailable {
            self.tr(
                "此工作区需要匹配平台的本机项目。",
                "A local project and matching platform are required.",
            )
        } else if state.running.is_some() {
            self.tr(
                "请先保存并结束正在运行的工作区。",
                "Save and stop the running workspace first.",
            )
        } else if state.pending.is_some() {
            self.tr("正在处理工作区请求…", "Processing workspace request…")
        } else if state.failed {
            self.tr(
                "启动失败或工作区已断开。请核对配套运行包、权限和平台。",
                "Launch failed or disconnected. Check runtime, permissions and platform.",
            )
        } else {
            self.tr("独立工作区可以读写本机项目、运行程序。切换项目前请保存修改。","This workspace can edit the local project and execute programs. Save edits before switching projects.")
        };
        let mut content = content.child(self.text(note, 13., self.palette.muted));
        if !unavailable
            && state.running.is_none()
            && state.pending.is_none()
            && let Some(spec) = spec
        {
            let token = doc.request.clone();
            let import = spec.clone();
            content = content.child(
                self.button(
                    "workspace-import",
                    self.tr("导入运行包目录…", "Import runtime folder…"),
                )
                .on_click(cx.listener(move |s, _, window, cx| {
                    s.import_workspace(&token, import.clone(), window, cx)
                })),
            );
            let token = doc.request.clone();
            content = content.child(
                self.button(
                    "workspace-launch",
                    if state.failed {
                        self.tr("重试启动…", "Retry launch…")
                    } else {
                        self.tr("启动工作区…", "Start workspace…")
                    },
                )
                .on_click(cx.listener(move |s, _, window, cx| {
                    s.launch_workspace(&token, spec.clone(), window, cx)
                })),
            );
        }
        content.into_any_element()
    }
    fn import_workspace(
        &mut self,
        request: &Arc<()>,
        spec: runtime::Spec,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.live_inspector(request, window)
            || self.plugin_ui.provider.pending.is_some()
            || self.workspace_running()
        {
            return;
        }
        let Some(surface) = self.plugin_ui.inspector.clone() else {
            return;
        };
        let Some(root) = self.provider_root(&surface).map(str::to_owned) else {
            return;
        };
        let Some(record) = self
            .desktop_plugins
            .archives
            .records()
            .iter()
            .find(|r| r.manifest.id == surface.key.plugin)
        else {
            return;
        };
        let digest = record.sha256.clone();
        if !self.provider_granted(&surface, &digest) {
            return;
        }
        let revision = self.desktop_plugins.archives.revision;
        let picker = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(
                self.tr(
                    "选择解压后的 runtime 目录",
                    "Choose the extracted runtime folder",
                )
                .into(),
            ),
        });
        let token = Arc::new(());
        let weak = Arc::downgrade(&token);
        self.plugin_ui.provider.pending = Some(token);
        cx.notify();
        let pool = cx.background_executor().clone();
        cx.spawn(async move |shell, cx| {
            let result = match picker.await {
                Ok(Ok(Some(paths))) if paths.len() == 1 => {
                    let current = shell.update(cx, |s, _| {
                        weak.upgrade().is_some()
                            && s.plugin_ui.inspector.as_ref() == Some(&surface)
                            && s.provider_root(&surface) == Some(root.as_str())
                            && s.provider_granted(&surface, &digest)
                            && s.desktop_plugins.archives.revision == revision
                    });
                    if matches!(current, Ok(true)) {
                        let active = weak.clone();
                        let id = surface.key.plugin;
                        let task = pool.spawn(async move {
                            spec.import(&id, &paths[0], || {
                                let grant = Store::admit_inspector_call(revision, &id, &digest, LAUNCH_WORKSPACE).ok()?;
                                active.upgrade().map(|_| grant)
                            }).is_ok()
                        });
                        Some(task.await)
                    } else { Some(false) }
                }
                Ok(Ok(None)) => None,
                _ => Some(false),
            };
            let _ = shell.update(cx, |s, cx| {
                if weak.upgrade().is_none() {return;}
                s.plugin_ui.provider.pending = None;
                if let Some(ok) = result {
                    s.plugin_ui.provider.failed = !ok;
                    let message = if ok {
                        s.tr("运行包已校验，可以启动工作区。", "Runtime verified. You can now start the workspace.")
                    } else {
                        s.tr("导入失败。请检查目录、摘要或权限。已有文件未被覆盖。", "Import failed. Check the folder, digest and grant. Existing files were preserved.")
                    };
                    s.show_workbench_notice(message, Duration::from_secs(5), cx);
                }
                cx.notify();
            });
        }).detach();
    }
    fn launch_workspace(
        &mut self,
        request: &Arc<()>,
        spec: runtime::Spec,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.live_inspector(request, window)
            || self.plugin_ui.provider.pending.is_some()
            || self.workspace_running()
        {
            return;
        }
        let Some(surface) = self.plugin_ui.inspector.clone() else {
            return;
        };
        let Some(root) = self.provider_root(&surface).map(str::to_owned) else {
            return;
        };
        let Some(record) = self
            .desktop_plugins
            .archives
            .records()
            .iter()
            .find(|r| r.manifest.id == surface.key.plugin)
        else {
            return;
        };
        let digest = record.sha256.clone();
        if !self.provider_granted(&surface, &digest) {
            return;
        }
        if self
            .retained_edits()
            .any(|(e, _)| Some(&e.id.project) == surface.binding.project.as_ref())
        {
            self.show_workbench_notice(
                self.tr(
                    "请先保存内置编辑器中的修改。",
                    "Save changes in the built-in editor first.",
                ),
                Duration::from_secs(5),
                cx,
            );
            return;
        }
        let revision = self.desktop_plugins.archives.revision;
        let terminal = record.inspector_grants.contains(WORKSPACE_TERMINAL);
        let drafts = record.inspector_grants.contains(bridge::DRAFT);
        let can_recover = record
            .inspector_grants
            .contains(work_plugin_api::WORKSPACE_RECOVERY);
        let can_context = record
            .inspector_grants
            .contains(work_plugin_api::WORKSPACE_CONTEXT);
        let can_review = record
            .inspector_grants
            .contains(work_plugin_api::WORKSPACE_REVIEW);
        let can_follow = record
            .inspector_grants
            .contains(work_plugin_api::WORKSPACE_FOLLOW);
        let persist = record.inspector_grants.contains(bridge::READ);
        let identity =
            serde_json::json!([surface.binding.node, surface.binding.project, root]).to_string();
        let recovery = can_recover.then(|| recovery::Recovery::new(&identity));
        let warning = if terminal {
            self.tr(
                "允许读写项目、运行程序和创建交互终端。退出或切换项目前请保存修改。",
                "Allow project edits, program execution and interactive terminals. Save before leaving the project.",
            )
        } else {
            self.tr(
                "允许读写该项目并运行本机程序。退出或切换项目之前，请保存所有修改。",
                "Allow project writes and local programs. Save all edits before exiting or switching projects.",
            )
        };
        let Some(approved) = runtime::ProjectRoot::capture(Path::new(&root)).map(Arc::new) else {
            self.show_workbench_notice(
                self.tr(
                    "项目目录不可用，请检查工作树。",
                    "Project directory unavailable. Check the working tree.",
                ),
                Duration::from_secs(5),
                cx,
            );
            return;
        };
        let detail = format!("{}\n{}\n{warning}", surface.key.plugin, root);
        let answer = window.prompt(
            PromptLevel::Warning,
            self.tr("信任此工作区和项目？", "Trust this workspace and project?"),
            Some(&detail),
            &[
                PromptButton::ok(self.tr("与内置页签共存", "Keep native tabs")),
                PromptButton::ok(self.tr("设为项目默认", "Use as project default")),
                PromptButton::cancel(self.tr("取消", "Cancel")),
            ],
            cx,
        );
        let token = Arc::new(());
        self.plugin_ui.provider.pending = Some(token.clone());
        let pool = cx.background_executor().clone();
        let weak = Arc::downgrade(&token);
        drop(token);
        cx.notify();
        cx.spawn_in(window, async move |shell, cx| {
            let Ok(choice @ (0 | 1)) = answer.await else {
                let _ = shell.update(cx, |s, cx| {
                    if weak.upgrade().is_some() {
                        s.plugin_ui.provider.pending = None;
                        cx.notify()
                    }
                });
                return;
            };
            let id = surface.key.plugin.clone();
            let valid = |s: &Shell| {
                weak.upgrade().is_some()
                    && s.plugin_ui.inspector.as_ref() == Some(&surface)
                    && s.provider_root(&surface) == Some(root.as_str())
                    && s.provider_granted(&surface, &digest)
                    && s.desktop_plugins.archives.revision == revision
            };
            let task = shell.update(cx, |s, _| {
                if !valid(s) {
                    return None;
                }
                let (digest, spec, weak) = (digest.clone(), spec.clone(), weak.clone());
                Some(pool.spawn(async move {
                    let service = runtime::Service::start(&spec, &id, approved, || {
                        let pty = if terminal {
                            Some(
                                Store::admit_inspector_call(
                                    revision,
                                    &id,
                                    &digest,
                                    WORKSPACE_TERMINAL,
                                )
                                .ok()?,
                            )
                        } else {
                            None
                        };
                        let grant =
                            Store::admit_inspector_call(revision, &id, &digest, LAUNCH_WORKSPACE)
                                .ok()?;
                        weak.upgrade().map(|_| (grant, pty))
                    })?;
                    // Recheck after the server handshake, before passing credentials to WebKit.
                    let _current =
                        Store::admit_inspector_call(revision, &id, &digest, LAUNCH_WORKSPACE)
                            .ok()?;
                    let resume = if persist {
                        bridge::Resume::load(revision, &id, &digest, identity.as_bytes())
                    } else {
                        None
                    };
                    Some((service, resume))
                }))
            });
            let service = if let Ok(Some(task)) = task {
                task.await
            } else {
                None
            };
            let _ = cx.update(|window, cx| {
                shell.update(cx, |s, cx| {
                    if weak.upgrade().is_none() {
                        return;
                    }
                    let current = valid(s);
                    s.plugin_ui.provider.pending = None;
                    cx.notify();
                    if !current {
                        return;
                    }
                    s.plugin_ui.provider.failed = true;
                    let Some((service, resume)) = service else {
                        return;
                    };
                    let Some(view) =
                        view::View::new(window, service.port, &spec.cookie, &service.token)
                    else {
                        return;
                    };
                    let started = Instant::now();
                    if drafts {
                        view.watch_drop();
                    }
                    let watch = s.watch_provider(
                        window.window_handle(),
                        service.project.clone(),
                        started,
                        surface.key.plugin.clone(),
                        digest.clone(),
                        cx,
                    );
                    let layout = resume.is_some().then(|| s.watch_layout(started, cx));
                    if persist && resume.is_none() {
                        s.show_workbench_notice(
                            s.tr(
                                "无法恢复布局，原记录已保留。",
                                "Could not restore layout. The saved snapshot is unchanged.",
                            ),
                            Duration::from_secs(5),
                            cx,
                        );
                    }
                    s.plugin_ui.provider.running = Some(Instance {
                        surface: surface.clone(),
                        root: root.clone(),
                        digest: digest.clone(),
                        view,
                        service,
                        _watch: watch,
                        _layout: layout,
                        resume,
                        drafts,
                        draft_navigation: None,
                        draft_epoch: Arc::default(),
                        can_review,
                        recovery,
                        context_epoch: can_context.then(|| Arc::new(())),
                        review: None,
                        captures: Vec::new(),
                        conflict: None,
                        active_file: None,
                        can_follow,
                        follow: None,
                        appearance: None,
                        stalled_since: Some(started),
                        started,
                        preferred: false,
                        monitor: None,
                        last_state: 0,
                        idle_suspend: (spec.idle_suspend && view::View::sleep_supported())
                            .then_some(false),
                        separate_window: spec.separate_window,
                        detached: false,
                        terminal,
                    });
                    s.plugin_ui.provider.failed = false;
                    s.remember_provider(choice == 1, cx);
                })
            });
        })
        .detach();
    }

    // Device policy and safe mode can change without a new archive revision.
    // Check only the running workspace on the background executor.
    pub(in crate::shell) fn workspace_grants(
        plugin: &str,
        digest: &str,
    ) -> Option<std::collections::BTreeSet<String>> {
        if work_host::plugins::Preferences::load().ok()?.safe_mode() {
            return None;
        }
        let store = Store::load().ok()?;
        let record = store.records().iter().find(|r| {
            r.enabled
                && r.manifest.id == plugin
                && r.sha256 == digest
                && r.inspector_grants.contains(LAUNCH_WORKSPACE)
        })?;
        work_host::plugins::policy::inspect(record).ok()?;
        Some(record.inspector_grants.clone())
    }

    fn watch_provider(
        &self,
        handle: gpui::AnyWindowHandle,
        project: Arc<runtime::ProjectRoot>,
        started: Instant,
        plugin: String,
        digest: String,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let pool = cx.background_executor().clone();
        cx.spawn(async move |shell, cx| {
            loop {
                pool.timer(WATCH).await;
                let id = plugin.clone();
                let sha = digest.clone();
                let approved=project.clone();
                let grants = pool.spawn(async move {
                    if !approved.current() {return None;}
                    Self::workspace_grants(&id, &sha)
                }).await;
                let keep = shell.update(cx, |s, cx| {
                    let locale = s.tr("zh-CN", "en-US");
                    let Some(app) = s
                        .plugin_ui
                        .provider
                        .running
                        .as_mut()
                        .filter(|app| app.started == started)
                    else {
                        return false;
                    };
                    let state = app.view.state();
                    let timeout = if app.view.sleeping() {
                        app.stalled_since=None;
                        false
                    }else{stalled(&mut app.stalled_since, state, Instant::now())};
                    if grants.is_some_and(|g| {
                        app.surface.key.plugin == plugin && app.digest == digest
                            && (!app.drafts || g.contains(bridge::DRAFT))
                            && (!app.can_follow || g.contains(work_plugin_api::WORKSPACE_FOLLOW))
                            && (app.context_epoch.is_none() || g.contains(work_plugin_api::WORKSPACE_CONTEXT))
                            && (app.recovery.is_none() || g.contains(work_plugin_api::WORKSPACE_RECOVERY))
                            && (!app.can_review || g.contains(work_plugin_api::WORKSPACE_REVIEW))
                            && (app.resume.is_none() || (g.contains(bridge::READ) && g.contains(bridge::WRITE)))
                            && (!app.terminal || g.contains(WORKSPACE_TERMINAL))
                    }) && app.service.alive()
                        && state >= 0
                        && !timeout
                    {
                        let now=Instant::now();
                        if let Some(monitor)=app.monitor.as_mut() && monitor.due(now) {
                            monitor.update(now,app.service.usage());
                            monitor.tree = app.service.tree_usage();
                            cx.notify();
                        }
                        if app.idle_suspend==Some(true) && state==READY {app.view.check_idle();}
                        app.sync_context(locale, s.dark, state);
                        let detached=app.view.detached();
                        if app.last_state != state || app.detached!=detached {
                            app.detached=detached;
                            app.last_state = state;
                            cx.notify();
                        }
                        s.check_peer_sources(cx);
                        return true;
                    }
                    let selected = s.provider_selected();
                    s.plugin_ui.provider.running = None;
                    s.plugin_ui.provider.failed = true;
                    if selected {
                        s.plugin_ui.close_inspector();
                        let message=if timeout {s.tr("工作区加载超时。已恢复内置页签，可重新打开工作区。","Workspace timed out. Native tabs restored. Reopen the workspace to retry.")}else{s.tr("工作区已停止，已恢复内置页签。","Workspace stopped. Native tabs restored.")};
                        s.show_workbench_notice(message, Duration::from_secs(5),cx);
                    }
                    cx.notify();
                    false
                });
                if !matches!(keep, Ok(true)) {
                    break;
                }
                let _ = handle.update(cx, |_, window, cx| {
                    shell.update(cx, |s, cx| {
                        let Some(app) = s.plugin_ui.provider.running.as_ref()
                            .filter(|a| a.started == started && a.drafts) else { return };
                        if app.view.take_drop(s.workspace_drop_bounds())
                            && app.draft_navigation == Some(s.navigation_revision) {
                            s.workspace_excerpt(view::Request::DroppedPaths, window, cx);
                        }
                    })
                });
            }
        })
    }
}

// A loading page is not ready. A recovered connection starts a fresh grace period.
fn stalled(since: &mut Option<Instant>, state: i32, now: Instant) -> bool {
    if state >= READY {
        *since = None;
        return false;
    }
    now.saturating_duration_since(*since.get_or_insert(now)) >= PAGE_TIMEOUT
}
#[cfg(test)]
mod health_tests {
    use super::*;
    #[test]
    fn loading_and_reconnecting_have_separate_deadlines() {
        let t = Instant::now();
        let mut since = Some(t);
        assert!(!stalled(&mut since, 0, t));
        assert!(stalled(&mut since, 1, t + PAGE_TIMEOUT));
        assert!(!stalled(&mut since, READY, t + PAGE_TIMEOUT));
        assert!(!stalled(&mut since, 1, t + PAGE_TIMEOUT));
        assert!(stalled(&mut since, 0, t + PAGE_TIMEOUT * 2));
        assert!(!stalled(&mut since, 3, t + PAGE_TIMEOUT * 3));
    }
}
