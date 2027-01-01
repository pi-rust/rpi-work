//! Explicit, read-only discovery. A row belongs to one immutable source snapshot.
use super::*;
use crate::shell::resource_settings::{ResourceTab, outlet_key};
use catalog::market::{
    Channel, Compatibility, Error, Listing, Metadata, Publisher, Release, Risk,
    Source as CatalogSource,
};
use gpui::SharedString;
use work_host::plugins::{MarketChange, MarketSource, UpdatePolicy};

#[path = "market/browser.rs"]
mod browser;
#[cfg(test)]
#[path = "market/tests.rs"]
mod tests;

#[derive(Default)]
pub(super) struct State {
    pub(super) open: bool,
    snapshot: Option<Snapshot>,
    discovery: browser::discovery::Discovery,
    picker: Option<Task<()>>,
    candidate: Option<String>,
    invalid_source: bool,
    write_revision: Option<u64>,
    installed: bool,
    favorites: bool,
    policy: Option<UpdatePolicy>,
    tag: Option<String>,
    notes: Option<usize>,
    group: Option<Group>,
    copied: Option<usize>,
    export: Option<Task<()>>,
    exported: Option<bool>,
    page: usize,
    _observer: Option<gpui::Subscription>,
}

#[derive(Clone, PartialEq, Eq)]
enum Group {
    Publisher(String, Publisher),
    Collection(String),
    Matrix(String),
}

impl Group {
    fn contains(&self, release: &Release) -> bool {
        let m = release.metadata();
        match self {
            Self::Publisher(name, badge) => {
                m.author.as_ref() == Some(name) && m.publisher == *badge
            }
            Self::Collection(name) => release.collections().contains(name),
            Self::Matrix(id) => canonical_plugin_id(id) == canonical_plugin_id(&m.id),
        }
    }
}

struct Snapshot {
    request: uuid::Uuid,
    source: MarketSource,
    channel: Channel,
    read: Option<Task<()>>,
    result: Option<Result<Listing, Error>>,
    selected: Option<usize>,
    checked: Option<(usize, Arc<std::sync::OnceLock<Risk>>)>,
}

impl Snapshot {
    fn new(prefs: &Preferences) -> Self {
        Self {
            request: uuid::Uuid::new_v4(),
            source: prefs.market_source().clone(),
            channel: if prefs.preview() {
                Channel::IncludePreview
            } else {
                Channel::Stable
            },
            read: None,
            result: None,
            selected: None,
            checked: None,
        }
    }

    fn current(&self, prefs: &Preferences) -> bool {
        &self.source == prefs.market_source()
            && (self.channel == Channel::IncludePreview) == prefs.preview()
    }

    fn listing(&self) -> Option<&Listing> {
        self.result.as_ref()?.as_ref().ok()
    }

    fn action_key(&self, position: usize) -> String {
        outlet_key(("market-release", self.request, position))
    }

    fn key(&self, position: usize) -> String {
        format!("market:{}/{position}", self.request)
    }
}

impl State {
    fn source_confirmed(&self) -> bool {
        !self.invalid_source && self.candidate.is_none()
    }

    fn finish(&mut self, request: uuid::Uuid, prefs: &Preferences, result: Result<Listing, Error>) {
        if let Some(snapshot) = &mut self.snapshot
            && snapshot.request == request
            && snapshot.current(prefs)
            && snapshot.result.is_none()
        {
            snapshot.read = None;
            snapshot.result = Some(result);
        }
    }

    fn reset_results(&mut self) {
        self.discovery.stop_checks();
        self.snapshot = None;
        self.notes = None;
        self.group = None;
        self.copied = None;
        self.export = None;
        self.exported = None;
        self.tag = None;
        self.page = 0;
    }
}

// Only retain the validated, canonical public index URL, never clipboard contents.
fn public_index(value: &str) -> Option<String> {
    let source = CatalogSource::https(value.trim()).ok()?;
    let url = source.identity();
    CatalogSource::https(url).ok().map(|_| url.to_owned())
}

impl Shell {
    // These helpers never receive a release identity, archive, source or local query.
    pub(super) fn market_plugin_section(
        &self,
        slot: UiSlot,
        instance: Option<&str>,
        heading: &'static str,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let content = self.plugin_outlet(slot, instance, cx)?;
        Some(
            div()
                .flex()
                .flex_col()
                .min_w_0()
                .gap_1()
                .p_2()
                .rounded_md()
                .border_1()
                .border_color(self.palette.line)
                .bg(self.palette.subtle)
                .child(self.text(heading, 12., self.palette.muted))
                .child(content),
        )
    }

    pub(super) fn market_review_key(&self, slot: UiSlot) -> String {
        outlet_key((
            slot.wire_name(),
            self.resource_settings.plugins.review_instance,
        ))
    }

    pub(in crate::shell) fn market_outlet_current(
        &self,
        slot: UiSlot,
        instance: Option<&str>,
    ) -> bool {
        use UiSlot::*;
        let page = &self.resource_settings.plugins;
        let state = &page.market;
        // Opening a panel closes settings. The retained source snapshot and review
        // generation still have to match when the panel claims the invocation.
        let on_page = || {
            !self.settings_plugin_open()
                || (self.market_settings_visible()
                    && self.resource_tab == Some(ResourceTab::Plugins)
                    && !self.resource_settings.downloads)
        };
        match slot {
            MarketCategoryProviders | MarketInstallProviders | MarketPluginActions => {
                if !on_page()
                    || !state.open
                    || state.installed
                    || !state.source_confirmed()
                    || !self.market_ready()
                {
                    return false;
                }
                if slot != MarketPluginActions {
                    return instance.is_none();
                }
                instance.is_some_and(|key| self.market_release_current(key))
            }
            MarketReviewItems | MarketDetailsSections => {
                on_page()
                    && page.awaiting_review().is_some()
                    && !self.plugin_install_pending()
                    && (slot != MarketDetailsSections || page.details_open)
                    && instance.is_some_and(|key| key == self.market_review_key(slot))
            }
            _ => true,
        }
    }

    fn market_ready(&self) -> bool {
        let page = &self.resource_settings.plugins;
        !self.plugin_ui.saving
            && page.pending.is_none()
            && page.download.is_none()
            && page.market.picker.is_none()
            && page.market.export.is_none()
            && page.preview.is_none()
    }

    fn toggle_market(&mut self, cx: &mut Context<Self>) {
        if !self.market_ready() {
            return;
        }
        // Local market queries must never be reused by portal requests.
        self.resource_search.clear();
        let state = &mut self.resource_settings.plugins.market;
        if state.open {
            *state = State::default();
        } else {
            state.open = true;
            state.discovery.observe(cx);
            // Other windows can change the device preferences during a transfer.
            state._observer = Some(cx.observe_global::<DevicePreferences>(|shell, cx| {
                let prefs = &cx.global::<DevicePreferences>().0;
                let page = &mut shell.resource_settings.plugins;
                page.market.discovery.preferences_changed(prefs);
                if let Some(snapshot) = &page.market.snapshot
                    && !snapshot.current(prefs)
                {
                    if let Some(position) = snapshot.selected {
                        if let Some(job) = &page.download
                            && job.matches(&snapshot.key(position))
                        {
                            job.cancel.send_replace(true);
                        }
                        if let Some(release) =
                            snapshot.listing().and_then(|l| l.releases.get(position))
                            && page.preview.as_ref().is_some_and(|review| {
                                let m = review.archive.manifest();
                                review.source.as_deref() == Some(release.source().identity())
                                    && m.id == release.metadata().id
                                    && m.version == release.metadata().version.to_string()
                            })
                        {
                            page.preview = None;
                        }
                    }
                    page.market.reset_results();
                    cx.notify();
                }
            }));
        }
        cx.notify();
    }

    fn change_market(&mut self, revision: u64, change: MarketChange, cx: &mut Context<Self>) {
        if !self.market_ready()
            || !self.resource_settings.plugins.market.open
            || revision != self.desktop_plugins.preferences.revision()
        {
            return;
        }
        let failure = self.tr(
            "无法保存市场偏好，请检查来源并刷新后重试。",
            "Could not save market preferences. Check the source and refresh.",
        );
        if matches!(change, MarketChange::Preview(_) | MarketChange::Source(_)) {
            let state = &mut self.resource_settings.plugins.market;
            state.reset_results();
            state.invalid_source = false;
            state.candidate = None;
        }
        self.resource_settings.plugins.market.write_revision = Some(revision);
        self.save_plugin_preference(
            move || {
                Preferences::set_market(revision, change)
                    .ok()
                    .flatten()
                    .ok_or_else(|| failure.to_owned())
            },
            cx,
        );
    }

    fn pick_market_directory(&mut self, cx: &mut Context<Self>) {
        if !self.market_ready() {
            return;
        }
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(self.tr("选择插件目录", "Choose plugin directory").into()),
        });
        let revision = self.desktop_plugins.preferences.revision();
        let state = &mut self.resource_settings.plugins.market;
        state.discovery.stop_checks();
        state.candidate = None;
        state.invalid_source = false;
        state.picker = Some(cx.spawn(async move |this, cx| {
            let result = picker.await;
            let _ = this.update(cx, |shell, cx| {
                let state = &mut shell.resource_settings.plugins.market;
                state.picker = None;
                match result {
                    Ok(Ok(None)) => (),
                    Ok(Ok(Some(mut paths))) if paths.len() == 1 => shell.change_market(
                        revision,
                        MarketChange::Source(MarketSource::Local(paths.remove(0))),
                        cx,
                    ),
                    _ => state.invalid_source = true,
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub(super) fn load_market(
        &mut self,
        source: &MarketSource,
        preview: bool,
        cx: &mut Context<Self>,
    ) {
        let state = &self.resource_settings.plugins.market;
        let prefs = &self.desktop_plugins.preferences;
        if !self.market_ready()
            || !state.open
            || !state.source_confirmed()
            || source != prefs.market_source()
            || preview != prefs.preview()
        {
            return;
        }
        let mut snapshot = Snapshot::new(&self.desktop_plugins.preferences);
        let source = snapshot.source.clone();
        let request = snapshot.request;
        let channel = snapshot.channel;
        let network = self.download_network().clone();
        let worker = cx.background_executor().spawn(async move {
            let source = source.resolve()?;
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|_| Error::Unavailable)?
                .block_on(source.discover(channel, &network))
        });
        snapshot.read = Some(cx.spawn(async move |this, cx| {
            let result = worker.await;
            let _ = this.update(cx, |shell, cx| {
                shell.resource_settings.plugins.market.finish(
                    request,
                    &shell.desktop_plugins.preferences,
                    result,
                );
                cx.notify();
            });
        }));
        let state = &mut self.resource_settings.plugins.market;
        state.reset_results();
        state.installed = false;
        state.snapshot = Some(snapshot);
        cx.notify();
    }

    pub(super) fn market_promotion(
        &self,
        preview: &Preview,
        record: &Record,
    ) -> Option<catalog::market::Promotion> {
        let state = &self.resource_settings.plugins.market;
        let snapshot = state.snapshot.as_ref()?;
        if !state.open
            || !state.source_confirmed()
            || !snapshot.current(&self.desktop_plugins.preferences)
            || snapshot.channel != Channel::IncludePreview
            || preview.source != record.source
        {
            return None;
        }
        snapshot
            .listing()?
            .promotion(snapshot.selected?, record, &preview.archive)
    }

    // Recheck the exact row on every gesture and again after native prompts.
    fn market_selection(&self, request: uuid::Uuid, position: usize) -> Option<&Release> {
        let state = &self.resource_settings.plugins.market;
        let snapshot = state.snapshot.as_ref()?;
        if !state.open
            || state.installed
            || !state.source_confirmed()
            || !self.market_settings_visible()
            || self.resource_tab != Some(ResourceTab::Plugins)
            || self.resource_settings.downloads
            || request != snapshot.request
            || !self.market_release_current(&snapshot.action_key(position))
        {
            return None;
        }
        snapshot.listing()?.releases.get(position)
    }

    fn preview_market_release(
        &mut self,
        request: uuid::Uuid,
        position: usize,
        cx: &mut Context<Self>,
    ) {
        if !self.market_ready() {
            return;
        }
        let Some(release) = self
            .market_selection(request, position)
            .filter(|r| r.can_review(HOST_VERSION))
            .cloned()
        else {
            return;
        };
        let Some(snapshot) = &mut self.resource_settings.plugins.market.snapshot else {
            return;
        };
        snapshot.selected = Some(position);
        let checked = Arc::new(std::sync::OnceLock::new());
        snapshot.checked = Some((position, checked.clone()));
        let key = snapshot.key(position);
        let label = format!("{} v{}", release.metadata().id, release.metadata().version);
        let error = self.tr(
            "无法获取或验证所选版本，请检查来源并重新加载。",
            "Could not retrieve or verify this release. Check the source and reload.",
        );
        #[cfg(target_os = "macos")]
        let previous = self.approved_workspace(&release.metadata().id);
        self.download_plugin_preview(
            key,
            label,
            Some(release.clone()),
            move |network, progress| async move {
                let (archive, bytes) = release
                    .archive_with_progress(&network, HOST_VERSION, &|event| {
                        progress.send_replace(event);
                    })
                    .await
                    .map_err(|_| error.to_owned())?;
                #[cfg(target_os = "macos")]
                let workspace = if Preview::is_workspace(&archive) {
                    use crate::shell::desktop_plugins::WorkspaceZip;
                    let runtime = WorkspaceZip::runtime_digest(&archive)?;
                    let download = release
                        .workspace_download(
                            &network,
                            &archive,
                            &runtime,
                            previous.as_deref().and_then(Preview::download),
                            &|event| {
                                progress.send_replace(event);
                            },
                        )
                        .await
                        .map_err(|_| error.to_owned())?;
                    Some(WorkspaceZip::downloaded(download, &bytes, HOST_VERSION)?)
                } else {
                    None
                };
                #[cfg(not(target_os = "macos"))]
                if Preview::is_workspace(&archive) {
                    return Err("workspace_zip_platform".into());
                }
                let _ = checked.set(catalog::market::archive_risk(&archive));
                Ok(Arc::new(Preview {
                    #[cfg(target_os = "macos")]
                    workspace,
                    archive,
                    bytes,
                    source: Some(release.source().identity().to_owned()),
                }))
            },
            cx,
        );
    }
}
