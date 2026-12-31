//! Best-effort device notifications are separate from registry writes. A stopped
//! supervisor, revocation or a worker error never vetoes removal.
use super::{Context, Record, Shell, Store};
use work_host::plugins::background::{Client, Command, Lifecycle};
use work_plugin_api::{Activation, Background};

pub(super) struct Notice {
    client: Client,
    id: String,
    revision: u64,
    digest: String,
    event: Lifecycle,
}
impl Notice {
    fn new(record: &Record, revision: u64, event: Lifecycle, cx: &Context<Shell>) -> Option<Self> {
        let bg = record.manifest.background.as_ref()?;
        if !record.enabled
            || record.development
            || bg.activation == Activation::Project
            || !record.inspector_grants.contains(Background::LIFECYCLE)
            || !bg.permissions.iter().any(|p| p == Background::LIFECYCLE)
        {
            return None;
        }
        Some(Self {
            client: cx.try_global::<crate::PluginWorkers>()?.0.client.clone(),
            id: record.manifest.id.clone(),
            revision,
            digest: record.sha256.clone(),
            event,
        })
    }
    // Called on the blocking registration executor, never on the UI thread.
    pub(super) fn notify(self) {
        if let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
        {
            let _ = runtime.block_on(self.client.invoke(
                &self.id,
                self.revision,
                &self.digest,
                Command::Lifecycle(self.event),
            ));
        }
    }
}

impl Shell {
    pub(super) fn worker_retirement(
        &self,
        id: &str,
        remove: bool,
        cx: &Context<Self>,
    ) -> Option<Notice> {
        let registry = &self.desktop_plugins.archives;
        let record = registry.records().iter().find(|r| r.manifest.id == id)?;
        Notice::new(
            record,
            registry.revision,
            if remove {
                Lifecycle::BeforeUninstall
            } else {
                Lifecycle::BeforeDisable
            },
            cx,
        )
    }
    pub(super) fn notify_worker_install(&self, store: &Store, cx: &Context<Self>) {
        if self.desktop_plugins.preferences.safe_mode()
            || self.desktop_plugins.archives.revision >= store.revision
        {
            return;
        }
        let Some(record) = store
            .records()
            .iter()
            .find(|r| r.worker_revision == Some(store.revision))
        else {
            return;
        };
        let event = if self.registered_plugin(&record.manifest).is_some() {
            Lifecycle::Updated
        } else {
            Lifecycle::Installed
        };
        if let Some(notice) = Notice::new(record, store.revision, event, cx) {
            cx.background_executor()
                .spawn(async move {
                    notice.notify();
                })
                .detach();
        }
    }
}
