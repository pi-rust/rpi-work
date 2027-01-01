//! Device-local exchange of allowlisted plugin preferences. A preview owns its input.
#[path = "migration/health.rs"]
mod health;
#[path = "migration/mobile_review.rs"]
mod mobile_review;

use super::{Context, Div, HOST_VERSION, PathPromptOptions, Preferences, Shell, Store, Task, div};
use gpui::prelude::*;
use std::{
    fs::File,
    io::{self, Read, Write},
    path::Path,
    sync::{Arc, OnceLock},
};
use work_host::plugins::{MarketChange, MigrationItem, MigrationReview, UpdatePolicy};

#[derive(Default)]
pub(super) struct State {
    pending: Option<Task<()>>,
    output: Output,
}

#[derive(Default)]
enum Output {
    #[default]
    Idle,
    Review(Revision, Arc<MigrationReview>),
    Health(u64, Vec<health::Finding>),
    Mobile(Arc<mobile_review::Page>),
    MobileInvalid,
    MobileDecided,
    Exported,
    Import(Arc<OnceLock<()>>),
    Exists,
    Invalid,
    ExportFailed,
    Stale,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Revision {
    registry: u64,
    preferences: u64,
}

fn read_list(path: &Path) -> Option<Vec<u8>> {
    read_bounded(path, Preferences::MAX_MIGRATION_BYTES as u64)
}

fn read_bounded(path: &Path, limit: u64) -> Option<Vec<u8>> {
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() > limit {
        return None;
    }
    let mut options = File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // Do not follow a link or block on a FIFO substituted after the metadata check.
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let file = options.open(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= limit).then_some(bytes)
}

fn export_list(path: &Path, prefs: &Preferences, store: &Store) -> Output {
    let Some(bytes) = prefs.export_migration(store, HOST_VERSION) else {
        return Output::ExportFailed;
    };
    match save_new_json(path, &bytes) {
        Ok(()) => Output::Exported,
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Output::Exists,
        Err(_) => Output::ExportFailed,
    }
}

/// Publish a user-selected export atomically. A pre-existing file or symlink wins.
pub(super) fn save_new_json(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let mut stage = tempfile::NamedTempFile::new_in(parent)?;
    stage.write_all(bytes)?;
    stage.as_file().sync_all()?;
    stage.persist_noclobber(path).map_err(|error| error.error)?;
    Ok(())
}

fn preview_list(path: &Path, prefs: &Preferences, store: &Store) -> Output {
    read_list(path)
        .and_then(|bytes| prefs.preview_migration(&bytes, store, HOST_VERSION))
        .map_or(Output::Invalid, |review| {
            Output::Review(
                Revision {
                    registry: store.revision,
                    preferences: prefs.revision(),
                },
                Arc::new(review),
            )
        })
}

fn changed(item: &MigrationItem) -> bool {
    item.favorite_changed || item.policy_changed || item.layout_changes != 0
}

impl Shell {
    fn migration_revision(&self) -> Revision {
        Revision {
            registry: self.desktop_plugins.archives.revision,
            preferences: self.desktop_plugins.preferences.revision(),
        }
    }

    fn migration_ready(&self) -> bool {
        let page = &self.resource_settings.plugins;
        page.market.open
            && page.preview.is_none()
            && page.pending.is_none()
            && page.migration.pending.is_none()
            && !self.plugin_ui.saving
    }

    fn migration_job(
        &mut self,
        job: impl Future<Output = Output> + 'static,
        cx: &mut Context<Self>,
    ) {
        let state = &mut self.resource_settings.plugins.migration;
        state.output = Output::Idle;
        state.pending = Some(cx.spawn(async move |this, cx| {
            let output = job.await;
            let _ = this.update(cx, |shell, cx| {
                let state = &mut shell.resource_settings.plugins.migration;
                state.pending = None;
                state.output = output;
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn choose_migration_file(&mut self, export: bool, cx: &mut Context<Self>) {
        if !self.migration_ready() {
            return;
        }
        let executor = cx.background_executor().clone();
        let prefs = self.desktop_plugins.preferences.clone();
        let store = self.desktop_plugins.archives.clone();
        if export {
            let picker = cx.prompt_for_new_path(Path::new("."), Some("workrpi-plugins.json"));
            self.migration_job(
                async move {
                    match picker.await {
                        Ok(Ok(Some(path))) => {
                            executor
                                .spawn(async move { export_list(&path, &prefs, &store) })
                                .await
                        }
                        Ok(Ok(None)) => Output::Idle,
                        _ => Output::ExportFailed,
                    }
                },
                cx,
            );
        } else {
            let picker = cx.prompt_for_paths(PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some(
                    self.tr("选择插件清单 JSON", "Choose plugin list JSON")
                        .into(),
                ),
            });
            self.migration_job(
                async move {
                    match picker.await {
                        Ok(Ok(Some(paths))) if paths.len() == 1 => {
                            executor
                                .spawn(async move { preview_list(&paths[0], &prefs, &store) })
                                .await
                        }
                        Ok(Ok(None)) => Output::Idle,
                        _ => Output::Invalid,
                    }
                },
                cx,
            );
        }
    }

    fn confirm_migration(&mut self, reviewed: &Arc<MigrationReview>, cx: &mut Context<Self>) {
        if !self.migration_ready() {
            return;
        }
        let Output::Review(revision, current) = &self.resource_settings.plugins.migration.output
        else {
            return;
        };
        if !Arc::ptr_eq(reviewed, current) || !reviewed.items().iter().any(changed) {
            return;
        }
        if *revision != self.migration_revision() {
            self.resource_settings.plugins.migration.output = Output::Stale;
            cx.notify();
            return;
        }
        let review = reviewed.clone();
        // A preference revision can advance for unrelated reasons in another window.
        // Only the actual save callback may mark this specific import successful.
        let committed = Arc::new(OnceLock::new());
        self.resource_settings.plugins.migration.output = Output::Import(committed.clone());
        let error = self.tr(
            "导入失败，请刷新后重新预览。",
            "Import failed. Refresh and preview again.",
        );
        self.save_plugin_preference(
            move || {
                let preferences = Preferences::apply_migration(&review)
                    .ok()
                    .flatten()
                    .ok_or_else(|| error.to_owned())?;
                let _ = committed.set(());
                Ok(preferences)
            },
            cx,
        );
    }

    fn change_market_safe_mode(&mut self, revision: u64, enable: bool, cx: &mut Context<Self>) {
        if !self.migration_ready() {
            return;
        }
        let error = self.tr(
            "安全模式未更改，请刷新后重试。",
            "Safe mode was unchanged. Refresh and retry.",
        );
        self.save_plugin_preference(
            move || {
                Preferences::set_market(revision, MarketChange::SafeMode(enable))
                    .ok()
                    .flatten()
                    .ok_or_else(|| error.to_owned())
            },
            cx,
        );
    }

    fn migration_row(&self, item: &MigrationItem) -> Div {
        let identity = match item.version.as_deref() {
            Some(version) => format!("{} v{version}", item.id),
            None => item.id.clone(),
        };
        let mut row = vec![identity];
        if !item.installed {
            row.push(
                self.tr("待安装，全部跳过", "Not installed, skip all")
                    .into(),
            );
        } else {
            if !item.exact {
                row.push(self.tr("归档未匹配", "No exact archive match").into());
            }
            if item.favorite_changed {
                row.push(
                    if item.favorite {
                        self.tr("添加收藏", "Add favorite")
                    } else {
                        self.tr("取消收藏", "Remove favorite")
                    }
                    .into(),
                );
            }
            if item.policy_changed {
                row.push(
                    match item.policy {
                        UpdatePolicy::Manual => self.tr("手动更新", "Manual updates"),
                        UpdatePolicy::CheckOnly => self.tr("仅检查更新", "Check only"),
                        UpdatePolicy::Pinned => self.tr("固定本机版本", "Pin local version"),
                    }
                    .into(),
                );
            }
            if item.layout_changes > 0 {
                row.push(format!(
                    "{} {}",
                    self.tr("更改布局项", "Layout changes"),
                    item.layout_changes
                ));
            }
            if !changed(item) {
                row.push(self.tr("无更改", "No changes").into());
            }
        }
        if item.layout_skipped > 0 {
            row.push(format!(
                "{} {}",
                self.tr("跳过布局项", "Skipped layout entries"),
                item.layout_skipped
            ));
        }
        self.text(row.join(" · "), 12., self.palette.text)
    }

    fn migration_result(&self, cx: &Context<Self>) -> Div {
        let state = &self.resource_settings.plugins.migration;
        let pane = div().flex().flex_col().gap_1().min_w_0();
        let stale = self.tr(
            "插件或偏好已更改，请重新检查。",
            "Plugins or preferences changed. Review again.",
        );
        let message = match &state.output {
            Output::Idle => return pane,
            Output::Mobile(page) => return self.mobile_review_panel(page, cx),
            Output::MobileInvalid => self.tr(
                "无法处理申请。请核对文件名、内容和申请有效期。",
                "Check the file name, contents and request validity.",
            ),
            Output::MobileDecided => {
                return pane.child(self.text(
                    self.tr("已处理该申请。", "Request resolved."),
                    12.,
                    self.palette.muted,
                ));
            }
            Output::Import(committed) => {
                return pane.when(
                    committed.get().is_some() && !self.plugin_ui.saving,
                    |pane| {
                        pane.child(self.text(
                            self.tr("已导入确认的偏好。", "Reviewed preferences imported."),
                            12.,
                            self.palette.muted,
                        ))
                    },
                );
            }
            Output::Exported => {
                return pane.child(self.text(
                    self.tr("清单已导出。", "Plugin list exported."),
                    12.,
                    self.palette.muted,
                ));
            }
            Output::Invalid => self.tr(
                "无法读取清单，请检查 JSON 格式、大小和插件标识。",
                "Check the file's JSON format, size and plugin IDs.",
            ),
            Output::ExportFailed => self.tr(
                "导出失败，请检查清单是否为空、超限或目录不可写。",
                "Export failed. Check for an empty or oversized list or an unwritable folder.",
            ),
            Output::Exists => self.tr(
                "文件已存在，请选择新文件名。",
                "File already exists. Choose a new name.",
            ),
            Output::Health(rev, findings) if *rev == self.desktop_plugins.archives.revision => {
                return pane.children(
                    self.desktop_plugins
                        .archives
                        .records()
                        .iter()
                        .zip(findings)
                        .map(|(record, result)| self.health_row(record, result)),
                );
            }
            Output::Review(revision, review) if *revision == self.migration_revision() => {
                let enabled = self.migration_ready() && review.items().iter().any(changed);
                let reviewed = review.clone();
                let title = self.tr(
                    "导入预览 · 仅应用列出的更改，不安装、启用或授权插件。",
                    "Import preview · Only listed changes apply. No plugins are installed, enabled or granted permissions.",
                );
                return pane
                    .child(self.text(title, 13., self.palette.text))
                    .children(review.items().iter().map(|item| self.migration_row(item)))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .child(
                                self.catalog_text_action(
                                    "migration-confirm",
                                    self.tr("确认导入", "Confirm import"),
                                    enabled,
                                )
                                .debug_selector(|| "migration-confirm".into())
                                .when(enabled, |b| {
                                    b.on_click(cx.listener(move |shell, _, _, cx| {
                                        shell.confirm_migration(&reviewed, cx)
                                    }))
                                }),
                            )
                            .child(
                                self.catalog_text_action(
                                    "migration-cancel",
                                    self.tr("取消", "Cancel"),
                                    true,
                                )
                                .debug_selector(|| "migration-cancel".into())
                                .on_click(cx.listener(
                                    |shell, _, _, cx| {
                                        shell.resource_settings.plugins.migration.output =
                                            Output::Idle;
                                        cx.notify();
                                    },
                                )),
                            ),
                    );
            }
            Output::Stale | Output::Health(..) | Output::Review(..) => stale,
        };
        pane.child(self.text(message, 12., self.palette.danger))
    }

    pub(super) fn migration_controls(&self, cx: &Context<Self>) -> Div {
        let prefs = &self.desktop_plugins.preferences;
        let safe = prefs.safe_mode();
        let revision = prefs.revision();
        let state = &self.resource_settings.plugins.migration;
        let ready = self.migration_ready();
        let installed = !self.desktop_plugins.archives.records().is_empty();
        let health = matches!(state.output, Output::Health(rev, _) if rev == self.desktop_plugins.archives.revision);
        let actions = div()
            .flex()
            .flex_wrap()
            .gap_2()
            .items_center()
            .child(
                self.catalog_text_action(
                    "migration-import",
                    self.tr("预览导入", "Preview import"),
                    ready,
                )
                .when(ready, |b| {
                    b.on_click(
                        cx.listener(|shell, _, _, cx| shell.choose_migration_file(false, cx)),
                    )
                }),
            )
            .child(
                self.catalog_text_action(
                    "migration-export",
                    self.tr("导出清单", "Export list"),
                    ready,
                )
                .when(ready, |b| {
                    b.on_click(cx.listener(|shell, _, _, cx| shell.choose_migration_file(true, cx)))
                }),
            )
            .when(
                self.node
                    .as_ref()
                    .is_some_and(|n| n.resource_client().has_mobile_reviews()),
                |row| {
                    row.child(
                        self.catalog_text_action(
                            "mobile-reviews",
                            self.tr("审核移动端申请", "Review mobile requests"),
                            ready,
                        )
                        .debug_selector(|| "mobile-reviews".into())
                        .when(ready, |b| {
                            b.on_click(
                                cx.listener(|shell, _, _, cx| shell.open_mobile_review(None, cx)),
                            )
                        }),
                    )
                },
            )
            .when(installed, |row| {
                row.child(
                    self.catalog_text_action(
                        "migration-health",
                        if health {
                            self.tr("收起检查结果", "Hide results")
                        } else {
                            self.tr("检查已安装插件", "Check installed plugins")
                        },
                        ready,
                    )
                    .debug_selector(|| "migration-health".into())
                    .when(ready, |b| {
                        b.on_click(
                            cx.listener(move |shell, _, _, cx| {
                                shell.check_market_health(health, cx)
                            }),
                        )
                    }),
                )
            })
            .child(self.text(self.tr("安全模式", "Safe mode"), 13., self.palette.text))
            .child(
                self.setting_switch("market-safe-mode", safe)
                    .when(!ready, |b| b.opacity(0.5).tab_stop(false))
                    .when(ready, |b| {
                        b.on_click(cx.listener(move |shell, _, _, cx| {
                            shell.change_market_safe_mode(revision, !safe, cx)
                        }))
                    }),
            );
        let contents = self.tr(
            "清单仅含插件标识、版本及摘要、收藏、更新策略和界面布局。",
            "Lists include only plugin IDs, versions, digests, favorites, update policies and layout.",
        );
        let scope = self.tr(
            "安全模式暂停工作台插件面板、入口及项目和设备后台。退出后，已授权的自启动后台会重新运行。节点扩展保持安装。",
            "Safe mode pauses workbench panels, commands and project and device workers. Authorized startup workers resume on exit. Node extensions stay installed.",
        );
        div()
            .flex()
            .flex_col()
            .gap_1()
            .min_w_0()
            .child(actions)
            .child(self.text(contents, 12., self.palette.muted))
            .child(self.text(scope, 12., self.palette.muted))
            .when(state.pending.is_some() || self.plugin_ui.saving, |pane| {
                pane.child(self.text(self.tr("正在处理…", "Working…"), 12., self.palette.muted))
            })
            .child(self.migration_result(cx))
    }
}

#[cfg(test)]
#[path = "migration/tests.rs"]
mod tests;
