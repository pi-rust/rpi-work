//! One bounded owner request. Never retry a send or acceptance.
use crate::{WorkClient, WorkspaceClient, node_api::node_error};
use futures_util::StreamExt;
use work_core::api::{
    HANDOFF_CAPACITY, HANDOFF_REQUEST_BYTES, HandoffReply, HandoffRequest, NodeError, NodeErrorKind,
};

impl WorkspaceClient {
    /// Connect a local desktop conversation view. Tag only this connection's
    /// clone so reconnects inherit its role while sibling observers stay private.
    #[cfg(all(not(target_arch = "wasm32"), not(target_os = "android")))]
    pub async fn connect_desktop_session(
        &self,
        session: &str,
    ) -> Result<crate::SessionConnection, crate::ClientError> {
        let mut view = self.clone();
        match &mut view {
            Self::Remote(client) if client.is_local_control() => client.desktop_view = true,
            Self::Local(client) => std::sync::Arc::make_mut(client).desktop_view = true,
            Self::Remote(_) => return Err(crate::ClientError::InvalidRememberedSession),
        }
        view.connect_session(session).await
    }
    /// Use the selected workspace, including private control over local IPC.
    pub async fn handoff(&self, request: HandoffRequest) -> Result<HandoffReply, NodeError> {
        match self {
            Self::Remote(client) => client.handoff(request).await,
            #[cfg(all(not(target_arch = "wasm32"), not(target_os = "android")))]
            Self::Local(client) => client.node_owner().handoff(request).await,
        }
    }
}
impl WorkClient {
    /// Validate the reply against this exact operation before exposing any payload.
    pub async fn handoff(&self, request: HandoffRequest) -> Result<HandoffReply, NodeError> {
        let invalid = || NodeError::new(NodeErrorKind::InvalidInput, "handoff.reply");
        let url = self.url("api/v1/handoff").map_err(node_error)?;
        let response = crate::authenticated(
            self.http.post(url).header("x-rpi-web", "1").json(&request),
            self.bearer_token.as_deref(),
        )
        .send()
        .await
        .map_err(|e| node_error(e.into()))?;
        let status = response.status();
        if !status.is_success() {
            return Err(node_error(crate::ClientError::Api {
                status,
                message: String::new(),
            }));
        }
        let mut stream = response.bytes_stream();
        let mut bytes = Vec::new();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|e| node_error(e.into()))?;
            if chunk.len() > HANDOFF_REQUEST_BYTES - bytes.len() {
                return Err(invalid());
            }
            bytes.extend_from_slice(&chunk);
        }
        let reply: HandoffReply = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
        let valid = match (&request, &reply) {
            (
                HandoffRequest::Send { id, .. } | HandoffRequest::Status { id },
                HandoffReply::Status { id: returned, .. },
            ) => id == returned,
            (HandoffRequest::Presence { .. }, HandoffReply::Presence { .. }) => true,
            (HandoffRequest::Inbox {}, HandoffReply::Inbox { items }) => {
                items.len() <= HANDOFF_CAPACITY
                    && items.iter().all(work_core::api::HandoffSummary::valid)
            }
            (HandoffRequest::Accept { id }, HandoffReply::Accept { id: returned, item }) => {
                id == returned && item.valid()
            }
            _ => false,
        };
        if !valid {
            return Err(invalid());
        }
        Ok(reply)
    }
}
