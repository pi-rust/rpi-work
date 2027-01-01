//! A device-wide metadata snapshot. TAR bytes exist only in the selected review.
use super::*;
use crate::shell::resource_settings::ResourceTab;
use std::collections::BTreeSet;
use work_host::plugins::Store as Registry;

const DIGEST_PREFIX: usize = 12;

#[derive(Default)]
struct Index {
    revision: Option<u64>,
    digests: BTreeSet<String>,
    generation: uuid::Uuid,
}
impl gpui::Global for Index {}

// One set of observers per reviewing shell. No strong shell or TAR references.
#[derive(Default)]
struct Reviews(Vec<(gpui::WeakEntity<Shell>, [gpui::Subscription; 3])>);
impl gpui::Global for Reviews {}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Request {
    registry: u64,
    preferences: u64,
    navigation: u64,
    review: uuid::Uuid,
    generation: uuid::Uuid,
}

impl Request {
    fn new(shell: &Shell, cx: &Context<Shell>) -> Self {
        Self {
            registry: shell.desktop_plugins.archives.revision,
            preferences: shell.desktop_plugins.preferences.revision(),
            navigation: shell.navigation_revision,
            review: shell.resource_settings.plugins.review_instance,
            generation: cx
                .try_global::<Index>()
                .map(|index| index.generation)
                .unwrap_or_default(),
        }
    }

    fn current(self, shell: &Shell, cx: &Context<Shell>) -> bool {
        let page = &shell.resource_settings.plugins;
        self == Self::new(shell, cx)
            && cx
                .try_global::<Store>()
                .is_none_or(|s| s.revision <= self.registry)
            && cx
                .try_global::<DevicePreferences>()
                .is_none_or(|p| p.0.revision() <= self.preferences)
            && shell.resource_tab == Some(ResourceTab::Plugins)
            && !shell.resource_settings.downloads
            && page.market.open
            && page.market.installed
            && shell.market_ready()
    }
}

fn can_review(record: &Record, prefs: &Preferences) -> bool {
    record.enabled
        && !record.development
        && prefs.archive_history()
        && !prefs.safe_mode()
        && prefs.update_policy(&record.manifest.id) != UpdatePolicy::Pinned
}

impl Shell {
    pub(super) fn history_controls(&self, cx: &Context<Self>) -> Div {
        let prefs = &self.desktop_plugins.preferences;
        let revision = prefs.revision();
        let enabled = prefs.archive_history();
        let label = if enabled {
            self.tr("关闭本机历史缓存", "Disable local archive history")
        } else {
            self.tr("启用本机历史缓存", "Enable local archive history")
        };
        let request = Request::new(self, cx);
        let ready = self.market_ready();
        let mut controls = row().child(self.market_action(
            "market-history-toggle",
            label,
            ready,
            cx,
            move |shell, cx| {
                shell.change_market(revision, MarketChange::ArchiveHistory(!enabled), cx)
            },
        ));
        if self
            .desktop_plugins
            .archives
            .records()
            .iter()
            .any(|r| !r.development && !r.data_predecessors.is_empty())
        {
            controls = controls.child(self.market_action(
                "market-history-scan",
                self.tr("查看本机缓存", "List local archives"),
                ready,
                cx,
                move |shell, cx| shell.scan_history(request, cx),
            ));
            if cx.try_global::<Index>().is_some_and(|index| {
                index.revision == Some(request.registry) && index.digests.is_empty()
            }) {
                controls = controls.child(self.text(
                    self.tr("没有可用的历史归档。", "No previous archives available."),
                    12.,
                    self.palette.muted,
                ));
            }
        }
        controls.child(self.text(self.tr(
            "仅缓存升级前已核验的 TAR。关闭后停止缓存和预览，已有归档可逐个删除。",
            "Keep verified TARs on upgrade. Turning this off stops caching and previews. Delete existing archives individually.",
        ), 12., self.palette.muted))
    }

    fn scan_history(&mut self, request: Request, cx: &mut Context<Self>) {
        if !request.current(self, cx) {
            return;
        }
        self.resource_settings.plugins.notice = None;
        let worker = cx
            .background_executor()
            .spawn(async move { Registry::cached_archive_digests(request.registry) });
        self.resource_settings.plugins.pending = Some(cx.spawn(async move |this, cx| {
            let result = worker.await;
            let _ = this.update(cx, |shell, cx| {
                shell.resource_settings.plugins.pending = None;
                cx.notify();
                if !request.current(shell, cx) {
                    return;
                }
                match result {
                    Ok(digests) => cx.set_global(Index {
                        revision: Some(request.registry),
                        digests,
                        generation: uuid::Uuid::new_v4(),
                    }),
                    Err(_) => shell.history_error(),
                }
            });
        }));
        cx.notify();
    }

    fn history_error(&mut self) {
        self.resource_settings.plugins.notice = Some(Err(self
            .tr(
                "历史归档不可用、与当前版本不兼容或登记已变化。请刷新后重试。",
                "Archive unavailable, incompatible or registration changed. Refresh and retry.",
            )
            .to_owned()));
    }

    pub(super) fn history_actions(&self, record: &Record, cx: &Context<Self>) -> Vec<Div> {
        let request = Request::new(self, cx);
        let Some(index) = cx
            .try_global::<Index>()
            .filter(|i| i.revision == Some(request.registry) && !record.development)
        else {
            return Vec::new();
        };
        let mut rows = Vec::new();
        for (version, digest) in &record.data_predecessors {
            if !work_plugin_api::is_digest(digest) || !index.digests.contains(digest) {
                continue;
            }
            let mut actions = row().child(self.text(
                format!("v{version} · {}", &digest[..DIGEST_PREFIX]),
                12.,
                self.palette.muted,
            ));
            if can_review(record, &self.desktop_plugins.preferences) {
                let previous = record.clone();
                let hash = digest.clone();
                actions = actions.child(self.market_action(
                    format!("market-history-review/{digest}"),
                    self.tr("预览离线回滚", "Review offline rollback"),
                    self.market_ready(),
                    cx,
                    move |shell, cx| shell.preview_history(request, &previous, &hash, cx),
                ));
            }
            let previous = record.clone();
            let hash = digest.clone();
            let selector = format!("market-history-delete/{digest}");
            let ready = self.market_ready();
            let delete = self
                .catalog_text_action(
                    SharedString::from(selector.clone()),
                    self.tr("删除此缓存", "Delete cached TAR"),
                    ready,
                )
                .debug_selector(move || selector.clone())
                .when(ready, |button| {
                    button.on_click(cx.listener(move |shell, _, window, cx| {
                        shell.confirm_forget(request, &previous, &hash, window, cx);
                    }))
                });
            rows.push(actions.child(delete));
        }
        rows
    }

    fn preview_history(
        &mut self,
        request: Request,
        record: &Record,
        digest: &str,
        cx: &mut Context<Self>,
    ) {
        if !request.current(self, cx) || !can_review(record, &self.desktop_plugins.preferences) {
            return;
        }
        let previous = record.clone();
        let hash = digest.to_owned();
        self.resource_settings.plugins.notice = None;
        let worker = cx.background_executor().spawn(async move {
            let (archive, bytes) = Registry::read_cached_archive(
                &previous,
                request.registry,
                request.preferences,
                &hash,
                HOST_VERSION,
            )?;
            Ok::<_, String>(Preview {
                #[cfg(target_os = "macos")]
                workspace: None,
                archive,
                bytes,
                source: previous.source,
            })
        });
        self.resource_settings.plugins.pending = Some(cx.spawn(async move |this, cx| {
            let result = worker.await;
            let _ = this.update(cx, |shell, cx| {
                shell.resource_settings.plugins.pending = None;
                shell.finish_history(request, result, cx);
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn finish_history(
        &mut self,
        request: Request,
        result: Result<Preview, String>,
        cx: &mut Context<Self>,
    ) {
        if !request.current(self, cx) {
            return;
        }
        let Ok(preview) = result else {
            self.history_error();
            return;
        };
        if !self
            .registered_plugin(preview.archive.manifest())
            .is_some_and(|r| {
                r.source == preview.source
                    && r.permits_rollback(&preview.archive)
                    && can_review(r, &self.desktop_plugins.preferences)
            })
        {
            return;
        }
        let digest = preview.archive.sha256().to_owned();
        if !cx
            .try_global::<Index>()
            .is_some_and(|i| i.revision == Some(request.registry) && i.digests.contains(&digest))
        {
            return;
        }
        self.show_plugin_preview(
            Arc::new(preview),
            self.resource_settings.scroll.offset(),
            cx,
        );
        let instance = self.resource_settings.plugins.review_instance;
        let close = move |shell: &mut Shell, cx: &mut Context<Shell>| {
            let page = &mut shell.resource_settings.plugins;
            if page.review_instance == instance && page.preview.is_some() {
                page.preview = None;
                cx.notify();
            }
        };
        let watchers = [
            cx.observe_global::<Store>(move |shell, cx| {
                if cx.global::<Store>().revision != request.registry {
                    close(shell, cx);
                }
            }),
            cx.observe_global::<DevicePreferences>(move |shell, cx| {
                if cx.global::<DevicePreferences>().0.revision() != request.preferences {
                    close(shell, cx);
                }
            }),
            cx.observe_global::<Index>(move |shell, cx| {
                if !cx.global::<Index>().digests.contains(&digest) {
                    close(shell, cx);
                }
            }),
        ];
        let entity = cx.weak_entity();
        let id = cx.entity_id();
        let reviews = &mut cx.default_global::<Reviews>().0;
        reviews.retain(|(other, _)| other.upgrade().is_some_and(|other| other.entity_id() != id));
        reviews.push((entity, watchers));
    }

    fn confirm_forget(
        &mut self,
        request: Request,
        record: &Record,
        digest: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !request.current(self, cx) {
            return;
        }
        let answer = window.prompt(
            PromptLevel::Warning,
            self.tr(
                "删除选中的本机历史归档？",
                "Delete this local history archive?",
            ),
            Some(&format!("{}\nSHA-256 {digest}", record.manifest.id)),
            &[
                PromptButton::ok(self.tr("删除", "Delete")),
                PromptButton::cancel(self.tr("取消", "Cancel")),
            ],
            cx,
        );
        let previous = record.clone();
        let hash = digest.to_owned();
        cx.spawn(async move |this, cx| {
            if answer.await != Ok(0) {
                return;
            }
            let _ = this.update(cx, |shell, cx| {
                if !request.current(shell, cx) {
                    return;
                }
                shell.resource_settings.plugins.notice = None;
                let target = hash.clone();
                let worker = cx.background_executor().spawn(async move {
                    Registry::forget_cached_archive(&previous, request.registry, &target)
                });
                shell.resource_settings.plugins.pending = Some(cx.spawn(async move |this, cx| {
                    let result = worker.await;
                    let _ = this.update(cx, |shell, cx| {
                        shell.resource_settings.plugins.pending = None;
                        cx.notify();
                        // A confirmed deletion invalidates reviews in other windows
                        // even when the requester has since left the market.
                        if result.is_ok() {
                            if cx
                                .try_global::<Index>()
                                .is_some_and(|index| index.revision == Some(request.registry))
                            {
                                let index = cx.global_mut::<Index>();
                                index.digests.remove(&hash);
                                index.generation = uuid::Uuid::new_v4();
                            }
                        } else if request.current(shell, cx) {
                            shell.history_error();
                        }
                    });
                }));
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(all(test, feature = "ui-tests"))]
#[path = "history_tests.rs"]
mod tests;
