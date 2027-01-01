//! Component calls use the same owner as native and HTTP workspace access.
use super::{LocalError, LocalWorkspace, WorkspaceError};
use work_component_api::{
    Action, Bundle, Call, InstallRequest, Installed, Manifest, Panel, UI_PROTOCOL, jobs,
};

#[path = "mobile_tasks/mod.rs"]
mod mobile_tasks;

impl LocalWorkspace {
    pub(crate) fn register_job_capabilities(&self) -> Result<(), LocalError> {
        // The client resolves actions through the component catalog before calling a handler.
        let host = &self.inner.components;
        let mut actions = std::collections::BTreeMap::new();
        for &(name, operation) in jobs::OPERATIONS {
            host.register_capability(name, true, self.inner.jobs.handler(operation))
                .map_err(LocalError::Initialization)?;
            actions.insert(
                name.to_owned(),
                Action {
                    capability: name.to_owned(),
                    local_only: true,
                },
            );
        }
        let entry = "index.html";
        let manifest = Manifest {
            schema_version: 1,
            id: jobs::COMPONENT_ID.into(),
            version: env!("CARGO_PKG_VERSION").into(),
            title: jobs::COMPONENT_ID.into(),
            description: String::new(),
            runtime: None,
            rpidive_providers: vec![],
            panels: vec![Panel {
                id: "jobs".into(),
                title: jobs::COMPONENT_ID.into(),
                slot: "settings".into(),
                entry: entry.into(),
                protocol: UI_PROTOCOL,
            }],
            actions,
        };
        // Component schema 1 requires a document. Only the desktop plugin owns the task editor.
        let files = [(entry.to_owned(), format!("<h1>{}</h1>", jobs::COMPONENT_ID))].into();
        let bundle = Bundle::new(manifest, files).map_err(LocalError::Initialization)?;
        host.register_builtin(bundle)
            .map_err(LocalError::Initialization)
    }

    pub(crate) fn register_rpidive_capabilities(&self) -> Result<(), LocalError> {
        for capability in [
            "node.rpidive.providers.list",
            "node.rpidive.status",
            "node.rpidive.session.create",
            "node.rpidive.session.get",
            "node.rpidive.session.stop",
            "node.rpidive.observe",
            "node.rpidive.act",
            "node.rpidive.events.subscribe",
            "node.rpidive.events.poll",
        ] {
            self.inner
                .components
                .register_capability(capability, true, self.inner.rpidive.handler(capability))
                .map_err(LocalError::Initialization)?;
        }
        Ok(())
    }

    #[must_use]
    pub fn component_host(&self) -> &work_component_api::host::Host {
        &self.inner.components
    }

    /// List explicitly authorized, declarative items for an authenticated owner.
    pub fn mobile_catalog(&self) -> Result<work_component_api::mobile::Catalog, WorkspaceError> {
        self.mobile_snapshot().map(|(_, catalog)| catalog)
    }
    /// Read the catalog and its opaque revision under one registry lock.
    pub fn mobile_snapshot(
        &self,
    ) -> Result<(String, work_component_api::mobile::Catalog), WorkspaceError> {
        drop(self.lock()?);
        let (revision, mut catalog) = self
            .inner
            .components
            .mobile_snapshot()
            .map_err(LocalError::InvalidInput)?;
        for item in &mut catalog.items {
            item.project_v1();
        }
        Ok((revision, catalog))
    }

    /// Wait without holding workspace locks. The transport owns lease and timeout checks.
    pub async fn mobile_changed(&self, after: &str) -> Result<(), WorkspaceError> {
        drop(self.lock()?);
        self.inner
            .components
            .mobile_changed(after)
            .await
            .map_err(|e| LocalError::InvalidInput(e).into())
    }

    /// Revalidate one exact item inside the node registration lock. Never runs plugin code.
    pub fn mobile_invoke(
        &self,
        item: work_component_api::mobile::Item,
    ) -> Result<work_component_api::mobile::Reply, WorkspaceError> {
        drop(self.lock()?);
        let host = &self.inner.components;
        let mut selected = item;
        // Legacy clients see a read-only marker. An explicit `board` invocation
        // below must instead match the original typed grant under the host lock.
        let board = selected.id == work_component_api::mobile::TASK_BOARD;
        if selected.operation == "show" && (board || selected.id.starts_with("audit.")) {
            let mut original = selected.clone();
            original.operation = if board { "board" } else { "audit" }.into();
            if host
                .mobile_catalog()
                .map_err(LocalError::InvalidInput)?
                .items
                .contains(&original)
            {
                selected = original;
            }
        } else if selected.operation == "audit" {
            return Err(LocalError::InvalidInput("mobile_item_invalid".into()).into());
        }
        let mut reply = host
            .mobile_invoke(selected)
            .map_err(LocalError::InvalidInput)?;
        reply.item.project_v1();
        Ok(reply)
    }
    pub fn component_catalog(&self) -> Result<Vec<Installed>, WorkspaceError> {
        drop(self.lock()?);
        self.inner
            .components
            .catalog()
            .map_err(|e| LocalError::InvalidInput(e).into())
    }
    pub fn component_panel(&self, id: &str, panel: &str) -> Result<String, WorkspaceError> {
        drop(self.lock()?);
        self.inner
            .components
            .panel(id, panel)
            .map_err(|e| LocalError::InvalidInput(e).into())
    }
    pub fn component_call(
        &self,
        id: &str,
        call: Call,
        local: bool,
    ) -> Result<serde_json::Value, WorkspaceError> {
        drop(self.lock()?);
        self.inner
            .components
            .call(id, call, local)
            .map_err(|e| LocalError::InvalidInput(e).into())
    }
    /// Network clients cannot create their own mobile grants on this node.
    pub fn component_install_remote(
        &self,
        request: InstallRequest,
    ) -> Result<Installed, WorkspaceError> {
        if request.bundle.requests_mobile() {
            return Err(LocalError::InvalidInput("mobile_local_install_required".into()).into());
        }
        self.component_install(request)
    }
    pub fn component_install(&self, request: InstallRequest) -> Result<Installed, WorkspaceError> {
        drop(self.lock()?);
        let installed = self
            .inner
            .components
            .install(request)
            .map_err(LocalError::InvalidInput)?;
        self.reload_component_providers()?;
        Ok(installed)
    }

    /// Network callers may only remove components that support remote management.
    pub fn component_remove_remote(&self, id: &str) -> Result<(), WorkspaceError> {
        drop(self.lock()?);
        self.inner
            .components
            .remove_remote(id)
            .map_err(LocalError::InvalidInput)?;
        self.reload_component_providers()
    }

    pub fn component_remove(&self, id: &str) -> Result<(), WorkspaceError> {
        drop(self.lock()?);
        self.inner
            .components
            .remove(id)
            .map_err(LocalError::InvalidInput)?;
        self.reload_component_providers()
    }

    fn reload_component_providers(&self) -> Result<(), WorkspaceError> {
        let descriptors = self
            .inner
            .components
            .rpidive_providers()
            .map_err(LocalError::Initialization)?;
        self.inner
            .rpidive
            .reload(&descriptors)
            .map_err(LocalError::Initialization)
            .map_err(Into::into)
    }
}
