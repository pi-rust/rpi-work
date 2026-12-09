use crate::{ClientError, LangfusePage, LangfuseQuery, WorkClient, WorkspaceClient};

impl WorkspaceClient {
    /// Read a page of Langfuse observations for a session hosted by this workspace.
    pub async fn langfuse_trace(
        &self,
        session: &str,
        query: LangfuseQuery,
    ) -> Result<LangfusePage, ClientError> {
        match self {
            Self::Remote(client) => client.langfuse_trace(session, query).await,
            #[cfg(all(not(target_arch = "wasm32"), not(target_os = "android")))]
            Self::Local(client) => client
                .node_owner()
                .langfuse_trace(session, query)
                .await
                .map_err(local_error),
        }
    }
}

impl WorkClient {
    pub(crate) async fn langfuse_trace(
        &self,
        session: &str,
        query: LangfuseQuery,
    ) -> Result<LangfusePage, ClientError> {
        self.post_url(
            self.session_url(session, &["langfuse", "query"])?,
            serde_json::to_value(query)?,
        )
        .await
    }
}

#[cfg(all(not(target_arch = "wasm32"), not(target_os = "android")))]
fn local_error(error: work_core::api::NodeError) -> ClientError {
    use reqwest::StatusCode;
    use work_core::api::NodeErrorKind as Kind;

    let status = match error.kind {
        Kind::InvalidInput => StatusCode::BAD_REQUEST,
        Kind::NotFound => StatusCode::NOT_FOUND,
        Kind::Unsupported => StatusCode::NOT_IMPLEMENTED,
        Kind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
        Kind::Timeout => StatusCode::GATEWAY_TIMEOUT,
        Kind::LimitExceeded => StatusCode::TOO_MANY_REQUESTS,
        Kind::AccessDenied => StatusCode::FORBIDDEN,
        Kind::Conflict => StatusCode::CONFLICT,
        Kind::UnsupportedContent => StatusCode::UNSUPPORTED_MEDIA_TYPE,
        Kind::Internal => StatusCode::INTERNAL_SERVER_ERROR,
    };
    ClientError::Api {
        status,
        message: error.message,
    }
}
