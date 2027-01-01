//! Generic component protocol. No component identity or panel-specific policy.
use crate::{ClientError, WorkClient, WorkspaceClient};
use futures_util::StreamExt;
use serde_json::{Value, json};
use work_component_api::{Bundle, Call, InstallRequest, Installed, MAX_BUNDLE, valid_id};

fn check_id(id: &str) -> Result<(), ClientError> {
    if valid_id(id) {
        Ok(())
    } else {
        Err(ClientError::ProtocolMismatch(
            "Invalid component identity".into(),
        ))
    }
}

use work_component_api::mobile::{Catalog, Item, Reply};

impl WorkClient {
    /// Retrieve owner-authorized declarative contributions from this node only.
    pub async fn mobile_catalog(&self) -> Result<Catalog, ClientError> {
        let catalog: Catalog = self.get("api/v1/components/mobile").await?;
        if !catalog.valid() {
            return Err(ClientError::ProtocolMismatch(
                "mobile_catalog_invalid".into(),
            ));
        }
        Ok(catalog)
    }
    /// Invoke the exact item picked by the owner. No client-side content is accepted.
    pub async fn mobile_invoke(&self, item: Item) -> Result<Reply, ClientError> {
        let reply: Reply = self
            .post("api/v1/components/mobile/invoke", json!(item))
            .await?;
        if !reply.matches(&item) {
            return Err(ClientError::ProtocolMismatch("mobile_reply_invalid".into()));
        }
        Ok(reply)
    }
    pub async fn component_catalog(&self) -> Result<Vec<Installed>, ClientError> {
        self.get("api/v1/components").await
    }
    pub async fn component_panel(&self, id: &str, panel: &str) -> Result<String, ClientError> {
        #[derive(serde::Deserialize)]
        struct Document {
            html: String,
        }
        check_id(id)?;
        check_id(panel)?;
        let document: Document = self
            .get(&format!("api/v1/components/{id}/panels/{panel}"))
            .await?;
        Ok(document.html)
    }
    pub async fn component_call(&self, id: &str, call: Call) -> Result<Value, ClientError> {
        check_id(id)?;
        self.post(&format!("api/v1/components/{id}/call"), json!(call))
            .await
    }
    pub async fn component_install(
        &self,
        request: InstallRequest,
    ) -> Result<Installed, ClientError> {
        self.post("api/v1/components", json!(request)).await
    }
    pub async fn component_remove(&self, id: &str) -> Result<(), ClientError> {
        check_id(id)?;
        self.delete(&format!("api/v1/components/{id}")).await
    }
}

impl WorkspaceClient {
    /// Read authorized items from the selected owner, without local fallback.
    pub async fn mobile_catalog(&self) -> Result<Catalog, ClientError> {
        match self {
            Self::Remote(c) => c.mobile_catalog().await,
            #[cfg(all(not(target_arch = "wasm32"), not(target_os = "android")))]
            Self::Local(c) => c.node_owner().mobile_catalog().map_err(Into::into),
        }
    }
    /// Resolve a user selection against the same node and installation epoch.
    pub async fn mobile_invoke(&self, item: Item) -> Result<Reply, ClientError> {
        match self {
            Self::Remote(c) => c.mobile_invoke(item).await,
            #[cfg(all(not(target_arch = "wasm32"), not(target_os = "android")))]
            Self::Local(c) => c.node_owner().mobile_invoke(item).map_err(Into::into),
        }
    }
    /// Resolve a granted capability through the node's package declarations.
    /// Clients composing node functions need no component ID or presence check.
    pub async fn component_capability(
        &self,
        capability: &str,
        arguments: Value,
    ) -> Result<Value, ClientError> {
        self.resolve_component_capability(capability, arguments, false)
            .await
    }

    /// Pin the selected provider to the catalog entry used for authorization.
    pub async fn component_capability_bound(
        &self,
        capability: &str,
        arguments: Value,
    ) -> Result<Value, ClientError> {
        self.resolve_component_capability(capability, arguments, true)
            .await
    }

    async fn resolve_component_capability(
        &self,
        capability: &str,
        arguments: Value,
        pin_bundle: bool,
    ) -> Result<Value, ClientError> {
        let mut catalog = self.component_catalog().await?;
        catalog.sort_by_key(|component| component.source != "bundled");
        for component in catalog {
            if !component.enabled || !component.grants.contains(capability) {
                continue;
            }
            if let Some((action, _)) = component
                .manifest
                .actions
                .iter()
                .find(|(_, action)| action.capability == capability)
            {
                return self
                    .component_call(
                        &component.manifest.id,
                        Call {
                            action: action.clone(),
                            arguments,
                            expected_sha256: pin_bundle.then_some(component.sha256),
                        },
                    )
                    .await;
            }
        }
        Err(crate::unsupported(capability, "node components"))
    }
    pub async fn component_catalog(&self) -> Result<Vec<Installed>, ClientError> {
        match self {
            Self::Remote(c) => c.component_catalog().await,
            #[cfg(all(not(target_arch = "wasm32"), not(target_os = "android")))]
            Self::Local(c) => c.node_owner().component_catalog().map_err(Into::into),
        }
    }
    pub async fn component_panel(&self, id: &str, panel: &str) -> Result<String, ClientError> {
        check_id(id)?;
        check_id(panel)?;
        match self {
            Self::Remote(c) => c.component_panel(id, panel).await,
            #[cfg(all(not(target_arch = "wasm32"), not(target_os = "android")))]
            Self::Local(c) => c
                .node_owner()
                .component_panel(id, panel)
                .map_err(Into::into),
        }
    }
    pub async fn component_call(&self, id: &str, call: Call) -> Result<Value, ClientError> {
        check_id(id)?;
        match self {
            Self::Remote(c) => c.component_call(id, call).await,
            #[cfg(all(not(target_arch = "wasm32"), not(target_os = "android")))]
            Self::Local(c) => c
                .node_owner()
                .component_call(id, call, true)
                .map_err(Into::into),
        }
    }
    pub async fn component_install(
        &self,
        request: InstallRequest,
    ) -> Result<Installed, ClientError> {
        match self {
            Self::Remote(c) => c.component_install(request).await,
            #[cfg(all(not(target_arch = "wasm32"), not(target_os = "android")))]
            Self::Local(c) => c
                .node_owner()
                .component_install(request)
                .map_err(Into::into),
        }
    }
    pub async fn component_remove(&self, id: &str) -> Result<(), ClientError> {
        check_id(id)?;
        match self {
            Self::Remote(c) => c.component_remove(id).await,
            #[cfg(all(not(target_arch = "wasm32"), not(target_os = "android")))]
            Self::Local(c) => c.node_owner().component_remove(id).map_err(Into::into),
        }
    }
}

/// Fetch without node cookies or credentials, before explicit installation.
/// The caller reviews identity and grants; the digest validates content integrity.
pub async fn download_component(url: &str) -> Result<Bundle, ClientError> {
    let url = reqwest::Url::parse(url)?;
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return Err(ClientError::ProtocolMismatch(
            "Component download requires an HTTPS URL without credentials".into(),
        ));
    }
    let builder = reqwest::Client::builder();
    #[cfg(not(target_arch = "wasm32"))]
    let builder = builder
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            let url = attempt.url();
            if attempt.previous().len() >= 5
                || url.scheme() != "https"
                || !url.username().is_empty()
                || url.password().is_some()
            {
                attempt.error("Unsafe component download redirect")
            } else {
                attempt.follow()
            }
        }))
        .timeout(std::time::Duration::from_secs(30));
    let response = builder.build()?.get(url).send().await?.error_for_status()?;
    if response.url().scheme() != "https"
        || !response.url().username().is_empty()
        || response.url().password().is_some()
    {
        return Err(ClientError::ProtocolMismatch(
            "Invalid final component download address".into(),
        ));
    }
    if response
        .content_length()
        .is_some_and(|n| n > MAX_BUNDLE as u64)
    {
        return Err(ClientError::ProtocolMismatch(
            "Component package too large".into(),
        ));
    }
    let mut bytes = Vec::new();
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        if bytes.len() + chunk.len() > MAX_BUNDLE {
            return Err(ClientError::ProtocolMismatch(
                "Component package too large".into(),
            ));
        }
        bytes.extend_from_slice(&chunk);
    }
    let bundle: Bundle = serde_json::from_slice(&bytes)?;
    bundle.validate().map_err(ClientError::ProtocolMismatch)?;
    Ok(bundle)
}

#[cfg(all(not(target_arch = "wasm32"), not(target_os = "android")))]
use work_component_api::mobile_review::Review;

#[cfg(all(not(target_arch = "wasm32"), not(target_os = "android")))]
impl WorkspaceClient {
    // Loopback and supervised HTTP clients are still remote for this operation.
    fn review_owner(&self) -> Result<&crate::LocalWorkspace, ClientError> {
        match self {
            Self::Local(owner) => Ok(owner),
            Self::Remote(_) => Err(crate::unsupported("mobile_review", "remote")),
        }
    }

    /// Show the local review entry only when the owner has pending requests.
    pub fn has_mobile_reviews(&self) -> bool {
        self.review_owner()
            .is_ok_and(|c| c.node_owner().component_host().has_pending_reviews())
    }

    /// Read pending changes from the in-process owner only.
    pub fn pending_mobile_reviews(&self) -> Result<Vec<Review>, ClientError> {
        self.review_owner()?
            .node_owner()
            .component_host()
            .pending_reviews()
            .map_err(ClientError::ProtocolMismatch)
    }

    /// Apply an explicitly confirmed, locally prepared review exactly once.
    pub fn approve_mobile_review(&self, review: &Review) -> Result<(), ClientError> {
        self.review_owner()?
            .node_owner()
            .component_host()
            .approve_review(review)
            .map_err(ClientError::ProtocolMismatch)
    }

    /// Reject a pending request without changing component permissions.
    pub fn reject_mobile_review(&self, review: &Review) -> Result<(), ClientError> {
        self.review_owner()?
            .node_owner()
            .component_host()
            .reject_review(review)
            .map_err(ClientError::ProtocolMismatch)
    }
}
