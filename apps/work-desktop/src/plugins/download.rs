//! One cancellable transfer per plugin page. Installation writes finish once started.
use super::{Page, Shell};
use gpui::{Context, Div, div, prelude::*};
use tokio::sync::watch;
use work_host::plugins::catalog::ArchiveProgress;

pub(super) struct PluginDownload {
    pub(super) instance: uuid::Uuid,
    pub(super) target: DownloadTarget,
    pub(super) cancel: watch::Sender<bool>,
    phase: ArchiveProgress,
    observer: Option<gpui::Task<()>>,
}

pub(super) enum DownloadTarget {
    Single {
        key: String,
        release: String,
    },
    Batch {
        finished: usize,
        total: usize,
        release: String,
        writing: bool,
    },
}

impl PluginDownload {
    pub(super) fn start(target: DownloadTarget) -> (Self, watch::Receiver<bool>) {
        let (cancel, cancelled) = watch::channel(false);
        (Self::new(target, cancel), cancelled)
    }

    pub(super) fn new(target: DownloadTarget, cancel: watch::Sender<bool>) -> Self {
        Self {
            instance: uuid::Uuid::new_v4(),
            target,
            cancel,
            phase: ArchiveProgress::Resolving,
            observer: None,
        }
    }

    // A watch channel coalesces chunks and the job owns its observer. Replacing
    // the job (including the next batch item) drops the previous subscription.
    pub(super) fn observe(&mut self, cx: &mut Context<Shell>) -> watch::Sender<ArchiveProgress> {
        let (tx, mut rx) = watch::channel(self.phase);
        let cancel = self.cancel.clone();
        let instance = self.instance;
        self.observer = Some(cx.spawn(async move |this, cx| {
            while rx.changed().await.is_ok() {
                let next = *rx.borrow_and_update();
                let _ = this.update(cx, |shell, cx| {
                    if let Some(job) = shell.resource_settings.plugins.download.as_mut()
                        && job.instance == instance
                        && job.cancel.same_channel(&cancel)
                        && !*cancel.borrow()
                        && job.phase != next
                    {
                        job.phase = next;
                        cx.notify();
                    }
                });
            }
        }));
        tx
    }

    pub(super) fn matches(&self, key: &str) -> bool {
        matches!(&self.target, DownloadTarget::Single{ key:active, .. } if active == key)
    }

    pub(super) fn batch(&self) -> bool {
        matches!(self.target, DownloadTarget::Batch { .. })
    }

    pub(super) fn status(&self) -> &'static str {
        if *self.cancel.borrow() {
            return "cancelling";
        }
        if matches!(self.target, DownloadTarget::Batch { writing: true, .. }) {
            return "installing";
        }
        match self.phase {
            ArchiveProgress::Resolving => "resolving",
            ArchiveProgress::Transferring { .. } => "downloading",
            ArchiveProgress::Verifying => "verifying",
        }
    }

    pub(super) fn transfer(&self) -> Option<(u64, usize, usize)> {
        if *self.cancel.borrow()
            || matches!(self.target, DownloadTarget::Batch { writing: true, .. })
        {
            return None;
        }
        match self.phase {
            ArchiveProgress::Transferring { received, total } if total > 0 && received <= total => {
                Some(((received as u64 * 100) / total as u64, received, total))
            }
            _ => None,
        }
    }

    fn can_cancel(&self) -> bool {
        if *self.cancel.borrow() {
            return false;
        }
        match self.target {
            DownloadTarget::Batch {
                finished,
                total,
                writing: true,
                ..
            } => finished + 1 < total,
            _ => true,
        }
    }
}

// Drop the HTTP future, including retries, when cancelled or the page is released.
pub(super) fn download_preview<T>(
    mut cancelled: watch::Receiver<bool>,
    download: impl Future<Output = Result<T, String>>,
) -> Result<Option<T>, String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| error.to_string())?;
    runtime.block_on(async {
        tokio::select! {
            biased;
            _ = cancelled.wait_for(|stop| *stop) => Ok(None),
            result = download => result.map(Some),
        }
    })
}

impl Page {
    // A click can arrive while the completed HTTP result is waiting for the UI.
    pub(super) fn finish_download<T>(
        &mut self,
        result: Result<Option<T>, String>,
    ) -> Result<Option<T>, String> {
        self.pending = None;
        if self.download.take().is_some_and(|job| *job.cancel.borrow()) {
            Ok(None)
        } else {
            result
        }
    }
}

impl Shell {
    pub(super) fn plugin_download_controls(
        &self,
        job: &PluginDownload,
        cx: &mut Context<Self>,
    ) -> Div {
        let cancelling = *job.cancel.borrow();
        let (release, label, writing) = match &job.target {
            DownloadTarget::Single { release, .. } => (
                release.clone(),
                self.tr("取消下载", "Cancel Download"),
                false,
            ),
            DownloadTarget::Batch {
                finished,
                total,
                release,
                writing,
            } => {
                let label = if *writing {
                    self.tr("取消剩余更新", "Cancel Remaining")
                } else {
                    self.tr("取消批量更新", "Cancel Batch")
                };
                (
                    format!("{release} · {}/{total}", finished + 1),
                    label,
                    *writing,
                )
            }
        };
        let transfer = job.transfer();
        let status = if cancelling {
            self.tr("正在取消…", "Cancelling…")
        } else if writing {
            self.tr("正在安装", "Installing")
        } else {
            match job.phase {
                ArchiveProgress::Resolving => self.tr("正在核对版本", "Checking release"),
                ArchiveProgress::Verifying => self.tr("正在校验插件", "Verifying plugin"),
                ArchiveProgress::Transferring { .. } => {
                    self.tr("正在下载插件", "Downloading plugin")
                }
            }
        };
        let cancel = job.cancel.clone();
        let instance = job.instance;
        let header = div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_2()
            .child(
                self.text(release, 13., self.palette.text)
                    .min_w_0()
                    .truncate(),
            )
            .when(job.can_cancel(), |row| {
                row.child(
                    self.catalog_text_action("cancel-plugin-download", label, true)
                        .debug_selector(|| "cancel-plugin-download".into())
                        .on_click(cx.listener(move |shell, _, _, cx| {
                            if let Some(job) = &shell.resource_settings.plugins.download
                                && job.instance == instance
                                && job.cancel.same_channel(&cancel)
                                && job.can_cancel()
                            {
                                job.cancel.send_replace(true);
                                cx.notify();
                            }
                        })),
                )
            });
        let bar = if let Some((percent, received, total)) = transfer {
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(self.install_progress_bar(percent).flex_1())
                .child(
                    self.text(
                        format!(
                            "{percent}% · {} / {}",
                            byte_label(received),
                            byte_label(total)
                        ),
                        12.,
                        self.palette.muted,
                    )
                    .debug_selector(|| format!("plugin-download-percent-{percent}")),
                )
        } else {
            self.pending_download_bar("plugin-download-progress")
        };
        div()
            .flex()
            .flex_col()
            .min_w_0()
            .gap_1()
            .w_full()
            .child(header)
            .child(self.text(status, 12., self.palette.muted))
            .child(bar.debug_selector(|| "plugin-download-bar".into()))
    }
}

fn byte_label(bytes: usize) -> String {
    const KIB: usize = 1024;
    const MIB: usize = KIB * KIB;
    if bytes >= MIB {
        format!("{:.1} MiB", bytes as f64 / MIB as f64)
    } else if bytes >= KIB {
        format!("{:.1} KiB", bytes as f64 / KIB as f64)
    } else {
        format!("{bytes} B")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::Task;
    use std::time::Duration;
    #[cfg(feature = "ui-tests")]
    use {crate::data::Node, gpui::px, serde_json::json};
    #[test]
    fn plugin_download_cancellation_interrupts_transfer_and_beats_ready_results() {
        let (job, stop) = PluginDownload::start(DownloadTarget::Single {
            key: "id".into(),
            release: "Fixture v1.0.0".into(),
        });
        let (started, ready) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            download_preview(stop, async move {
                started.send(()).unwrap();
                tokio::time::sleep(Duration::from_secs(4)).await;
                Ok(1)
            })
        });
        ready.recv_timeout(Duration::from_secs(5)).unwrap();
        job.cancel.send_replace(true);
        assert_eq!(worker.join().unwrap().unwrap(), None);
        assert!(!job.can_cancel());
        assert_eq!(
            download_preview(job.cancel.subscribe(), async { Ok(2) }).unwrap(),
            None
        );
        let (next, stop) = PluginDownload::start(DownloadTarget::Single {
            key: "id".into(),
            release: "Fixture v1.0.0".into(),
        });
        assert!(next.can_cancel());
        assert!(!next.cancel.same_channel(&job.cancel));
        assert_eq!(download_preview(stop, async { Ok(3) }).unwrap(), Some(3));
    }

    #[test]
    fn plugin_download_cancellation_discards_late_success_and_allows_retry() {
        let mut page = Page::default();
        let (first, _) = PluginDownload::start(DownloadTarget::Single {
            key: "file".into(),
            release: "Fixture v1.0.0".into(),
        });
        first.cancel.send_replace(true);
        page.download = Some(first);
        page.pending = Some(Task::ready(()));
        assert_eq!(page.finish_download(Ok(Some(1))), Ok(None));
        assert!(page.download.is_none() && page.pending.is_none());
        let (next, _) = PluginDownload::start(DownloadTarget::Single {
            key: "file".into(),
            release: "Fixture v1.0.0".into(),
        });
        page.download = Some(next);
        assert_eq!(page.finish_download(Ok(Some(2))), Ok(Some(2)));
    }

    #[test]
    fn plugin_batch_only_offers_to_cancel_remaining_items_during_writes() {
        for (finished, writing, expected) in [
            (0, false, true),
            (0, true, true),
            (1, false, true),
            (1, true, false),
        ] {
            let (job, _) = PluginDownload::start(DownloadTarget::Batch {
                finished,
                total: 2,
                writing,
                release: "Test v1".into(),
            });
            assert!(job.batch());
            assert_eq!(job.can_cancel(), expected);
            let next = PluginDownload::new(
                DownloadTarget::Batch {
                    finished: finished + 1,
                    total: 3,
                    writing: false,
                    release: "Next".into(),
                },
                job.cancel.clone(),
            );
            assert!(next.cancel.same_channel(&job.cancel));
            assert_ne!(next.instance, job.instance);
        }
    }

    #[cfg(feature = "ui-tests")]
    #[gpui::test]
    fn plugin_download_cancel_button_is_visible_and_stops_the_selected_job(
        cx: &mut gpui::TestAppContext,
    ) {
        use crate::shell::workbench::Workbench;
        cx.update(|cx| {
            gpui_component::init(cx);
            crate::updates::Updates::initialize(vec![], cx);
        });
        let (_, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| {
                Shell::new(
                    crate::data::Snapshot::fixture(),
                    Some(Node::column_test_node()),
                    window.appearance(),
                    cx,
                )
            });
            crate::prepare_node_view(&view, window, cx, false);
            Workbench::root(view, window, cx)
        });
        let viewport = gpui::size(px(940.), px(700.));
        cx.simulate_resize(viewport);
        cx.run_until_parked();
        let view = cx.update(|window, cx| {
            Workbench::from_window(window, cx)
                .unwrap()
                .read(cx)
                .active()
        });
        for (downloads, target) in [
            (
                false,
                DownloadTarget::Single {
                    key: "portal:fixture/1.0.0".into(),
                    release: "Fixture v1.0.0".into(),
                },
            ),
            (
                true,
                DownloadTarget::Single {
                    key: "id".into(),
                    release: "Fixture v1.0.0".into(),
                },
            ),
            (
                false,
                DownloadTarget::Batch {
                    finished: 0,
                    total: 2,
                    release: "Test v1".into(),
                    writing: false,
                },
            ),
            (
                true,
                DownloadTarget::Batch {
                    finished: 0,
                    total: 2,
                    release: "Test v1".into(),
                    writing: false,
                },
            ),
        ] {
            let (mut job, stop) = PluginDownload::start(target);
            let instance = job.instance;
            let progress = cx.update(|window, cx| {
                view.update(cx, |shell, cx| {
                    let progress = job.observe(cx);
                    let page = &mut shell.resource_settings.plugins;
                    page.installed = job.batch();
                    page.index = Some(Err(String::new()));
                    page.portal = Some(Ok(serde_json::from_value(json!({
                        "meta":{"total":1,"page":1,"perPage":20},
                        "items":[{"name":"fixture","type":"plugin","version":"1.0.0"}]
                    }))
                    .unwrap()));
                    page.download = Some(job);
                    page.pending = Some(Task::ready(()));
                    assert_eq!(shell.plugin_task_count(), 1);
                    shell.open_resource_downloads(window, cx);
                    shell.resource_tab = Some(super::super::super::ResourceTab::Plugins);
                    shell.resource_settings.downloads = downloads;
                    cx.notify();
                    progress
                })
            });
            cx.run_until_parked();
            progress.send_replace(ArchiveProgress::Transferring {
                received: 256,
                total: 1024,
            });
            cx.run_until_parked();
            cx.update(|_, cx| {
                assert_eq!(
                    view.read(cx)
                        .resource_settings
                        .plugins
                        .download
                        .as_ref()
                        .unwrap()
                        .transfer(),
                    Some((25, 256, 1024))
                )
            });
            if downloads {
                cx.update(|_, cx| {
                    let shell = view.read(cx);
                    let mut items = Vec::new();
                    shell.plugin_task_controls(&mut items);
                    let item = items.first().unwrap().describe(shell);
                    assert_eq!(item["state"], "downloading");
                    assert_eq!(item["instance"], instance.to_string());
                    assert_eq!(
                        item["progress"],
                        json!({"percent":25,"received":256,"total":1024})
                    );
                });
            }
            let bar = cx.debug_bounds("plugin-download-bar").unwrap();
            assert!(
                bar.size.width > px(150.) && bar.size.height >= px(5.),
                "{bar:?}"
            );
            let percent = cx.debug_bounds("plugin-download-percent-25").unwrap();
            assert!(bar.contains(&percent.center()));
            let button = cx.debug_bounds("cancel-plugin-download").unwrap();
            assert!(
                button.size.width > px(48.)
                    && button.right() <= viewport.width
                    && button.bottom() <= viewport.height,
                "{button:?}"
            );
            cx.simulate_click(button.center(), Default::default());
            cx.run_until_parked();
            assert!(*stop.borrow());
            cx.update(|_, cx| {
                assert!(
                    view.read(cx)
                        .resource_settings
                        .plugins
                        .download
                        .as_ref()
                        .unwrap()
                        .transfer()
                        .is_none()
                )
            });
            progress.send_replace(ArchiveProgress::Verifying);
            cx.run_until_parked();
            cx.update(|_, cx| {
                assert!(matches!(
                    view.read(cx)
                        .resource_settings
                        .plugins
                        .download
                        .as_ref()
                        .unwrap()
                        .phase,
                    ArchiveProgress::Transferring {
                        received: 256,
                        total: 1024
                    }
                ))
            });
        }
    }

    #[cfg(feature = "ui-tests")]
    #[gpui::test]
    fn plugin_install_progress_survives_missing_index_and_opens_the_same_review(
        cx: &mut gpui::TestAppContext,
    ) {
        use super::super::{Archive, HOST_VERSION, Installation, InstallationStage, Preview};
        use crate::shell::{resource_settings::ResourceTab, workbench::Workbench};
        use std::sync::Arc;
        let bytes =
            include_bytes!("../../../../examples/work-plugin-token-usage/token-usage-1.0.1.tar")
                .to_vec();
        let preview = Arc::new(Preview {
            #[cfg(target_os = "macos")]
            workspace: None,
            archive: Archive::parse(&bytes, HOST_VERSION).unwrap(),
            bytes,
            source: Some("https://example.test/plugin-index.json".into()),
        });
        cx.update(|cx| {
            gpui_component::init(cx);
            crate::updates::Updates::initialize(vec![], cx);
        });
        let (_, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| {
                Shell::new(
                    crate::data::Snapshot::fixture(),
                    Some(Node::column_test_node()),
                    window.appearance(),
                    cx,
                )
            });
            crate::prepare_node_view(&view, window, cx, false);
            Workbench::root(view, window, cx)
        });
        cx.simulate_resize(gpui::size(px(940.), px(720.)));
        cx.run_until_parked();
        let portal = serde_json::from_value(json!({
            "meta":{"total":1,"page":1,"perPage":20},
            "items":[{"name":"token-usage","type":"plugin","version":"1.0.1","official":true,
                "repository":"https://github.com/pi-rust/rpi-plugins"}]
        }))
        .unwrap();
        let view = cx.update(|window, cx| {
            let view = Workbench::from_window(window, cx)
                .unwrap()
                .read(cx)
                .active();
            view.update(cx, |shell, cx| {
                let page = &mut shell.resource_settings.plugins;
                page.index = Some(Err(String::new()));
                page.portal = Some(Ok(portal));
                page.preview = Some(preview.clone());
                assert_eq!(shell.plugin_task_count(), 1);
                shell
                    .resource_settings
                    .plugins
                    .installations
                    .push(Installation {
                        instance: uuid::Uuid::new_v4(),
                        preview: preview.clone(),
                        stage: InstallationStage::Installing,
                        task: Some(Task::ready(())),
                    });
                assert_eq!(shell.plugin_task_count(), 1);
                assert!(
                    shell
                        .resource_settings
                        .plugins
                        .active_release("token-usage", "1.0.1")
                        .is_some()
                );
                assert!(
                    shell
                        .resource_settings
                        .plugins
                        .active_release("token-usage", "1.0.2")
                        .is_none()
                );
                shell.open_resource_downloads(window, cx);
                shell.resource_tab = Some(ResourceTab::Plugins);
                shell.resource_settings.plugins.preview = None;
                shell.resource_settings.downloads = false;
                cx.notify();
            });
            view
        });
        cx.run_until_parked();
        let catalog = cx.debug_bounds("plugin-install-bar-catalog").unwrap();
        assert!(catalog.size.width > px(150.) && catalog.size.height >= px(5.));
        cx.update(|window, cx| {
            view.update(cx, |shell, cx| {
                shell.resource_settings.plugins.installations[0].stage =
                    InstallationStage::Registering;
                shell.show_resource_downloads(window, cx);
            })
        });
        cx.run_until_parked();
        let stage = cx.debug_bounds("plugin-install-stage-task").unwrap();
        let bar = cx.debug_bounds("plugin-install-bar-task").unwrap();
        assert!(stage.size.width > px(50.) && stage.bottom() <= bar.top());
        assert!(bar.size.width > px(150.) && bar.size.height >= px(5.));
        let details = cx.debug_bounds("plugin-install-details-task").unwrap();
        cx.simulate_click(details.center(), Default::default());
        cx.run_until_parked();
        assert!(
            cx.debug_bounds("plugin-review-progress")
                .unwrap()
                .size
                .width
                > px(150.)
        );
        cx.update(|window, cx| {
            view.update(cx, |shell, cx| {
                assert!(shell.plugin_review_open());
                assert!(Arc::ptr_eq(
                    shell.resource_settings.plugins.preview.as_ref().unwrap(),
                    &preview
                ));
                let job = &mut shell.resource_settings.plugins.installations[0];
                job.task = None;
                job.stage = InstallationStage::Finished(Err("fixture".into()));
                shell.show_resource_downloads(window, cx);
                assert_eq!(shell.plugin_task_count(), 0);
                assert!(shell.plugin_tasks(cx).is_some());
            })
        });
    }
}
