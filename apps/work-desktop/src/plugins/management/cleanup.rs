//! Only the local management card can start a cleanup. No bridge command.
use super::{
    Arc, Context, Contribution, Div, HOST_VERSION, LocalScope, Record, SharedString, Shell, Window,
    div,
};
use crate::shell::workbench::Workbench;
use gpui::{PromptButton, PromptLevel, prelude::*};
use std::time::Duration;
use work_host::plugins::{DataScope, Store};
use work_plugin_api::UiScope;

const NOTICE: Duration = Duration::from_secs(5);

#[cfg(all(test, feature = "ui-tests"))]
struct Sandbox(Arc<tempfile::TempDir>);
#[cfg(all(test, feature = "ui-tests"))]
impl gpui::Global for Sandbox {}

struct Selection {
    local: LocalScope,
    binding: u64,
    epoch: u64,
    plugin: String,
    digest: String,
    scope: DataScope,
    capability: &'static str,
    label: &'static str,
}

fn scope(shell: &Shell, session: bool) -> Option<DataScope> {
    let project = shell
        .snapshot
        .projects
        .get(shell.project?)
        .filter(|p| !p.removed)?;
    if session {
        let chat = shell
            .snapshot
            .sessions
            .get(shell.session?)
            .filter(|s| !s.deleted && s.project_id == project.id)?;
        Some(DataScope::Session(project.id.clone(), chat.id.clone()))
    } else {
        Some(DataScope::Project(project.id.clone()))
    }
}

impl Selection {
    fn current<'a>(
        &self,
        shell: &'a Shell,
        window: &Window,
        cx: &Context<Shell>,
    ) -> Option<&'a Record> {
        if !shell.settings.open
            || shell.automation_section() != Some("settings-plugin-management")
            || shell.resource_settings.plugins.layout_open
            || !Workbench::shows(cx.entity_id(), window, cx)
            || !self.local.current(shell)
            || shell.runtime.binding != self.binding
            || shell.desktop_plugins.preferences.safe_mode()
            || shell.desktop_plugins.preferences.safe_epoch() != self.epoch
            || scope(shell, matches!(self.scope, DataScope::Session(..))).as_ref()
                != Some(&self.scope)
        {
            return None;
        }
        shell
            .desktop_plugins
            .archives
            .records()
            .iter()
            .find(|record| {
                record.enabled
                    && !record.development
                    && record.sha256 == self.digest
                    && record.manifest.id == self.plugin
                    && record.inspector_grants.contains(self.capability)
                    && record.manifest.validate(HOST_VERSION).is_ok()
            })
    }

    fn detail(&self, shell: &Shell, count: usize, version: u64) -> String {
        let project_label = shell.tr("本机项目", "Local project");
        let scope = match &self.scope {
            DataScope::Project(project) => format!("{project_label} · {}", project.escape_debug()),
            DataScope::Session(project, session) => format!(
                "{project_label} · {}\n{} · {}",
                project.escape_debug(),
                shell.tr("仅此会话", "Only this session"),
                session.escape_debug()
            ),
        };
        let items = shell.tr("条目数", "Items");
        let revision = shell.tr("分区版本", "Partition version");
        let warning = shell.tr(
            "将永久删除所选分区的全部条目。其他分区、插件、任务、设备和系统凭据保持不变。",
            "Permanently delete every item in this partition. Other partitions, plugins, tasks, devices and system credentials stay unchanged.",
        );
        format!(
            "{}\nSHA-256 · {}\n{scope}\n{} · {items} {count} · {revision} {version}\n{warning}",
            self.plugin, self.digest, self.label
        )
    }
}

impl Shell {
    pub(super) fn plugin_cleanup_controls(
        &self,
        record: &Record,
        cx: &Context<Self>,
    ) -> Option<Div> {
        if record.development || self.desktop_plugins.preferences.safe_mode() {
            return None;
        }
        let mut row = div().flex().flex_wrap().gap_2().items_center();
        let mut any = false;
        let enabled = self.resource_settings.plugins.pending.is_none();
        for (kind, prefix, tag) in [
            (
                UiScope::Project,
                self.tr("当前项目", "Current project"),
                "project",
            ),
            (
                UiScope::Session,
                self.tr("当前会话", "Current session"),
                "session",
            ),
        ] {
            let supported = record.manifest.contributions.iter().any(|item| {
                matches!(item, Contribution::Ui { scope, slot, .. } if *scope == kind && slot.is_panel())
            });
            if !supported {
                continue;
            }
            let Some(scope) = scope(self, kind == UiScope::Session) else {
                continue;
            };
            for (capability, label) in [
                ("desktop.data.commit", self.tr("普通记录", "Records")),
                (
                    "desktop.scopedConfig.commit",
                    self.tr("配置覆盖项", "Setting overrides"),
                ),
                (
                    "desktop.vault.clear",
                    self.tr("加密文档", "Encrypted document"),
                ),
            ] {
                if !record.inspector_grants.contains(capability) {
                    continue;
                }
                let selection = Arc::new(Selection {
                    local: LocalScope::capture(self)?,
                    binding: self.runtime.binding,
                    epoch: self.desktop_plugins.preferences.safe_epoch(),
                    plugin: record.manifest.id.clone(),
                    digest: record.sha256.clone(),
                    scope: scope.clone(),
                    capability,
                    label,
                });
                let id = format!("manage-cleanup/{}/{tag}/{capability}", selection.plugin);
                if !any {
                    row = row.child(self.text(
                        self.tr("清理本机数据", "Clear local data"),
                        13.,
                        self.palette.text,
                    ));
                    any = true;
                }
                row = row.child(
                    self.catalog_text_action(
                        SharedString::from(id.clone()),
                        &format!("{prefix} · {label}…"),
                        enabled,
                    )
                    .debug_selector(|| id.clone())
                    .when(enabled, |button| {
                        button.on_click(cx.listener(move |shell, _, window, cx| {
                            shell.review_cleanup(selection.clone(), window, cx)
                        }))
                    }),
                );
            }
        }
        any.then_some(row)
    }

    fn review_cleanup(
        &mut self,
        selection: Arc<Selection>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.resource_settings.plugins.pending.is_some() {
            return;
        }
        let Some(record) = selection.current(self, window, cx).cloned() else {
            return;
        };
        let registration = selection.local.registration;
        let scope = selection.scope.clone();
        let capability = selection.capability;
        #[cfg(all(test, feature = "ui-tests"))]
        let Some(sandbox) = cx.try_global::<Sandbox>().map(|s| s.0.clone()) else {
            return;
        };
        let background = cx.background_executor().clone();
        let task = cx.spawn_in(window, async move |this, cx| {
            let preview = background.spawn(async move {
                #[cfg(all(test, feature = "ui-tests"))]
                {
                    Store::preview_cleanup_fixture(&sandbox, &record, registration, scope, capability)
                }
                #[cfg(not(all(test, feature = "ui-tests")))]
                {
                    Store::preview_scoped_cleanup(&record, registration, scope, capability)
                }
            }).await;
            let answer = cx.update(|window, cx| {
                this.update(cx, |shell, cx| {
                    selection.current(shell, window, cx)?;
                    let preview = match &preview {
                        Ok(p) if p.count() > 0 => p,
                        result => {
                            let message = if result.is_ok() {
                                shell.tr("所选分区没有已保存的数据。", "This partition has no saved data.")
                            } else {
                                shell.tr(
                                    "无法核验本机数据或权限，请刷新插件后重试。",
                                    "Could not verify local data or permissions. Refresh the plugin and try again.",
                                )
                            };
                            shell.show_workbench_notice(message, NOTICE, cx);
                            return None;
                        }
                    };
                    let detail = selection.detail(shell, preview.count(), preview.version());
                    Some(window.prompt(
                        PromptLevel::Warning,
                        shell.tr("永久清理所选插件数据？", "Permanently clear the selected plugin data?"),
                        Some(&detail),
                        &[
                            PromptButton::cancel(shell.tr("取消", "Cancel")),
                            PromptButton::ok(shell.tr("永久清理", "Clear permanently")),
                        ],
                        cx,
                    ))
                })
            });
            if let (Ok(Ok(Some(answer))), Ok(preview)) = (answer, preview)
                && answer.await == Ok(1)
                && let Ok(Ok(true)) = cx.update(|window, cx| {
                    this.update(cx, |shell, cx| selection.current(shell, window, cx).is_some())
                })
            {
                let pending = background.spawn(async move { preview.prepare() }).await;
                let _ = cx.update(|window, cx| {
                    this.update(cx, |shell, cx| {
                        // A late worker can only hand back an uncommitted transaction.
                        if selection.current(shell, window, cx).is_none() {
                            return;
                        }
                        let message = if pending.and_then(|tx| tx.commit()).is_ok() {
                            shell.tr("已清理所选本机分区。", "Selected local partition cleared.")
                        } else {
                            shell.tr(
                                "未能确认清理结果，请重新查看数据和权限。",
                                "Cleanup could not be verified. Review the data and permissions again.",
                            )
                        };
                        shell.show_workbench_notice(message, NOTICE, cx);
                    })
                });
            }
            let _ = this.update(cx, |shell, cx| {
                shell.resource_settings.plugins.pending = None;
                cx.notify();
            });
        });
        self.resource_settings.plugins.pending = Some(task);
        cx.notify();
    }
}

#[cfg(all(test, feature = "ui-tests"))]
#[gpui::test]
fn cleanup_click_confirms_only_the_live_local_selection(cx: &mut gpui::TestAppContext) {
    use crate::{
        data::{Node, Snapshot},
        shell::desktop_plugins,
    };
    use gpui::px;
    let snapshot = Snapshot::fixture();
    let scope = DataScope::Project(snapshot.projects[0].id.clone());
    let (dir, store) = Store::scoped_cleanup_fixture(scope.clone());
    let dir = Arc::new(dir);
    let root = tempfile::tempdir().unwrap();
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::updates::Updates::initialize(vec![], cx);
        cx.set_global(Sandbox(dir.clone()));
    });
    let (_, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| Shell::new(snapshot, None, window.appearance(), cx));
        crate::prepare_node_view(&view, window, cx, false);
        Workbench::root(view, window, cx)
    });
    cx.simulate_resize(gpui::size(px(1400.), px(1100.)));
    cx.run_until_parked();
    let view = cx.update(|window, cx| {
        let view = Workbench::from_window(window, cx)
            .unwrap()
            .read(cx)
            .active();
        view.update(cx, |shell, cx| {
            shell.node = Some(Node::share_test_node(root.path()));
            shell.project = Some(0);
            shell
                .desktop_plugins
                .set_archives(desktop_plugins::Store(store.clone()));
            shell
                .desktop_settings_section("settings-plugin-management", window, cx)
                .unwrap()
        });
        view
    });
    cx.run_until_parked();
    let state = || {
        let p = Store::preview_cleanup_fixture(
            &dir,
            &store.records()[0],
            store.revision,
            scope.clone(),
            "desktop.data.commit",
        )
        .unwrap();
        (p.version(), p.count())
    };
    let click = |cx: &mut gpui::VisualTestContext| {
        let bounds = cx
            .debug_bounds("manage-cleanup/review-workbench-panel/project/desktop.data.commit")
            .unwrap();
        cx.simulate_click(bounds.center(), Default::default());
        cx.run_until_parked();
    };
    assert!(
        cx.debug_bounds("manage-cleanup/review-workbench-panel/project/desktop.vault.clear")
            .is_none()
    );
    let (cancel, clear) = cx.update(|_, cx| {
        let shell = view.read(cx);
        (
            shell.tr("取消", "Cancel"),
            shell.tr("永久清理", "Clear permanently"),
        )
    });
    for (answer, switch, expected) in [
        (cancel, false, (1, 1)),
        (clear, true, (1, 1)),
        (clear, false, (2, 0)),
    ] {
        click(cx);
        assert!(cx.has_pending_prompt());
        assert_eq!(state(), (1, 1));
        if switch {
            cx.update(|_, cx| {
                view.update(cx, |shell, cx| {
                    shell.navigation_revision = shell.navigation_revision.wrapping_add(1);
                    cx.notify();
                })
            });
        }
        cx.simulate_prompt_answer(answer);
        cx.run_until_parked();
        assert_eq!(state(), expected);
        cx.update(|_, cx| assert!(view.read(cx).resource_settings.plugins.pending.is_none()));
    }
    click(cx);
    assert!(!cx.has_pending_prompt());
    assert_eq!(state(), (2, 0));
}
