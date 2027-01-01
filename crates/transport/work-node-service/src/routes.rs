//! Wire adapter only. Every operation targets the supplied workspace instance.
use crate::{ProjectFileAccess, ServerState, security};
use axum::{
    Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, Extension, Path, Query, State},
    http::{HeaderMap, Method, StatusCode, Uri, header},
    response::{IntoResponse, Response},
    routing::{any, get, post},
};
use serde_json::{Value, json};
use std::{collections::HashMap, sync::Arc};
use work_node_api::api::{
    PROJECT_FILE_MUTATE_ACTION, ProviderCatalog, ProviderProbeAction, ProviderProbeRequest,
    SESSION_SYNC_QUERY,
};
use work_node_runtime::{
    runtime::RuntimeError,
    workspace::{LocalError, WorkspaceError},
};

// An encoded v1 item has seven bounded scalar fields and no nested content.
const MAX_ITEM_BYTES: usize = 4096;
// 64 v1 identities (two 96-byte IDs, digest, boolean and JSON keys) plus pins.
const MAX_VISIBILITY_BYTES: usize = 24 * 1024;
// Below the mobile HTTP response deadline (20s). Only opt-in GETs wait.
const MOBILE_WAIT: std::time::Duration = std::time::Duration::from_secs(12);
const MOBILE_REVISION: &str = "x-work-mobile-revision";

mod browser;
#[path = "desktop_events.rs"]
mod desktop_events;
use work_node_api::api::WebWorkspace;
pub(super) mod handoff;
mod packages;
mod portal;
pub(crate) mod session_operations;
mod timeline;

pub(crate) fn router(
    access: Arc<crate::access::AccessState>,
    policy: ProjectFileAccess,
) -> Router<Arc<ServerState>> {
    let control = access.security.is_control();
    let router = Router::new()
        .route("/.well-known/rpi-work-entry", get(hosted_entry))
        .route("/.well-known/rpi-node", get(node_discovery))
        .merge(crate::access::auth_router(access))
        .route("/api/v1/realtime", get(crate::realtime::upgrade))
        .route("/api/v1/transports", get(crate::realtime::discovery))
        .route("/api/v1/{*path}", any(dispatch))
        .fallback(assets)
        .layer(DefaultBodyLimit::max(8 * 1024 * 1024));
    if let ProjectFileAccess::Browser(grant, prompts, options) = policy {
        return router
            .route("/api/v1/sessions/{id}/events", get(desktop_events::get))
            .route("/api/v1/live/events", get(desktop_events::inventory))
            .route(
                "/api/v1/sessions/{id}/tool-program/events",
                get(desktop_events::children),
            )
            .route(
                "/api/v1/projects/{id}/upload",
                post(browser_upload).layer(DefaultBodyLimit::max(
                    work_node_runtime::workspace::browser::UPLOAD_LIMIT,
                )),
            )
            .layer(axum::middleware::from_fn_with_state(
                (grant, prompts, options),
                browser::restrict,
            ));
    }
    if control {
        router
            .route("/api/v1/sessions/{id}/events", get(desktop_events::get))
            .route(
                "/api/v1/local/plugins",
                post(dispatch_plugin)
                    .layer(DefaultBodyLimit::max(work_plugin_api::MAX_ARCHIVE_BYTES)),
            )
    } else {
        router
    }
}
async fn hosted_entry(State(state): State<Arc<ServerState>>) -> Response {
    if state.assets.is_none() && !state.web_proxy {
        return StatusCode::NOT_FOUND.into_response();
    }
    Json(json!({"version":1,"mode":"hosted","nodeId":state.node_id})).into_response()
}

async fn node_discovery(State(state): State<Arc<ServerState>>, headers: HeaderMap) -> Response {
    let Some(host) = headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
    else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let scheme = headers
        .get("x-forwarded-proto")
        .and_then(|value| value.to_str().ok())
        .filter(|value| matches!(*value, "http" | "https"))
        .unwrap_or("http");
    let origin = format!("{scheme}://{host}");
    let Ok(mut capabilities) = state.workspace.capabilities().await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    capabilities.supported_actions.retain(|action| {
        action != PROJECT_FILE_MUTATE_ACTION && action != work_node_api::api::HANDOFF_ACTION
    });
    let epoch = state.workspace.remote_operations().owner_epoch().to_owned();
    match crate::node_discovery::document(&state.node_id, &epoch, &origin, &capabilities) {
        Ok(document) => Json(document).into_response(),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}
fn langfuse_error(error: work_node_api::api::NodeError) -> ApiError {
    use work_node_api::api::NodeErrorKind as Kind;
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
    ApiError(status, error.message)
}

pub(crate) struct ApiError(StatusCode, String);
impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({"error":self.1}))).into_response()
    }
}
impl From<WorkspaceError> for ApiError {
    fn from(error: WorkspaceError) -> Self {
        // Map service errors without taking a dependency on extcore's private
        // implementation in the HTTP layer. Preserve actionable public input
        // errors but never return process paths/stderr for internal failures.
        match error {
            WorkspaceError::Runtime(RuntimeError::Unsupported {
                operation,
                protocol,
            }) => Self(
                StatusCode::NOT_IMPLEMENTED,
                format!("{operation} unsupported by {protocol}"),
            ),
            WorkspaceError::Local(LocalError::AuthoringIo(error)) => Self(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!(
                    "Authoring filesystem operation failed (OS code {:?}). Keep your unsaved text. Source/metadata candidates and pending/test recovery records are retained under .rpi/work-authoring; inspect before explicit repair, never reset or blindly replay.",
                    error.raw_os_error()
                ),
            ),
            WorkspaceError::Local(LocalError::PortalUnavailable(message)) => {
                Self(StatusCode::BAD_GATEWAY, message.into())
            }
            WorkspaceError::Local(LocalError::ProviderUnavailable(message)) => {
                Self(StatusCode::SERVICE_UNAVAILABLE, message.into())
            }
            WorkspaceError::Local(LocalError::InvalidInput(message)) => {
                Self(StatusCode::BAD_REQUEST, message)
            }
            WorkspaceError::Local(LocalError::NotFound(_)) => {
                Self(StatusCode::NOT_FOUND, "not found".into())
            }
            WorkspaceError::Local(LocalError::DuplicateProject(_)) => {
                Self(StatusCode::CONFLICT, "project already registered".into())
            }
            WorkspaceError::Local(LocalError::Unsupported(message)) => {
                Self(StatusCode::NOT_IMPLEMENTED, message)
            }
            WorkspaceError::Local(LocalError::Shutdown) => Self(
                StatusCode::SERVICE_UNAVAILABLE,
                "workspace is shutting down".into(),
            ),
            WorkspaceError::Local(error) if error.is_host_startup_timeout() => Self(
                StatusCode::GATEWAY_TIMEOUT,
                work_node_runtime::workspace::HOST_STARTUP_TIMEOUT.into(),
            ),
            WorkspaceError::Local(LocalError::Service { kind, message }) => {
                let status = match format!("{kind:?}").as_str() {
                    "InvalidInput" => StatusCode::BAD_REQUEST,
                    "AccessDenied" => StatusCode::FORBIDDEN,
                    "NotFound" => StatusCode::NOT_FOUND,
                    "Conflict" => StatusCode::CONFLICT,
                    "Unavailable" | "HostUnavailable" => StatusCode::SERVICE_UNAVAILABLE,
                    "Unsupported" => StatusCode::NOT_IMPLEMENTED,
                    "LimitExceeded" => StatusCode::PAYLOAD_TOO_LARGE,
                    "UnsupportedContent" => StatusCode::UNSUPPORTED_MEDIA_TYPE,
                    "Timeout" => StatusCode::GATEWAY_TIMEOUT,
                    _ => StatusCode::INTERNAL_SERVER_ERROR,
                };
                Self(
                    status,
                    if status.is_server_error() {
                        "workspace operation failed".into()
                    } else {
                        message
                    },
                )
            }
            _ => Self(
                StatusCode::INTERNAL_SERVER_ERROR,
                "workspace operation failed".into(),
            ),
        }
    }
}
impl ApiError {
    pub(crate) fn into_realtime(self) -> work_node_api::api::realtime::RealtimeError {
        use work_node_api::api::realtime::RealtimeErrorCode as Code;
        // Once an owner call may have started, a timeout/internal/unavailable
        // response does not prove non-execution. Never make it safely retryable.
        crate::executor::error(match self.0.as_u16() {
            400 | 422 => Code::InvalidInput,
            401 | 403 => Code::AccessDenied,
            404 => Code::NotFound,
            501 => Code::Unsupported,
            409 => {
                use work_node_api::api::realtime::SessionConflict;
                let reason = SessionConflict::from_code(&self.1).unwrap_or(SessionConflict::Other);
                return work_node_api::api::realtime::RealtimeError {
                    code: Code::Conflict,
                    message: reason.code().into(),
                };
            }
            413 | 429 => Code::LimitExceeded,
            415 => Code::UnsupportedContent,
            _ => Code::OutcomeUnknown,
        })
    }
}
impl From<work_node_runtime::workspace::operations::OperationError> for ApiError {
    fn from(error: work_node_runtime::workspace::operations::OperationError) -> Self {
        use work_node_runtime::workspace::operations::OperationError as Error;
        let status = match error {
            Error::InvalidInput => StatusCode::BAD_REQUEST,
            Error::AccessDenied => StatusCode::FORBIDDEN,
            Error::Conflict => StatusCode::CONFLICT,
            Error::UnknownOperation => StatusCode::NOT_FOUND,
            Error::LimitExceeded => StatusCode::TOO_MANY_REQUESTS,
            Error::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
        };
        Self(status, error.to_string())
    }
}
fn text<'a>(body: &'a Value, key: &str) -> Result<&'a str, ApiError> {
    body.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| ApiError(StatusCode::BAD_REQUEST, format!("missing {key}")))
}
fn typed_body<T: serde::de::DeserializeOwned>(body: &Value) -> Result<T, ApiError> {
    serde_json::from_value(body.clone()).map_err(|_| {
        ApiError(
            StatusCode::BAD_REQUEST,
            "invalid typed resource request".into(),
        )
    })
}
fn optional<'a>(body: &'a Value, key: &str) -> Option<&'a str> {
    body.get(key).and_then(Value::as_str)
}
// Only the extension bootstrap asks for the private contract. Legacy adapters
// copy unknown JSON fields to the browser, so ordinary reads must omit it.
const WORKSPACE_VERSION: &str = "x-rpi-workspace-version";

pub(crate) struct ApiRequest {
    workspace_v1: bool,
    path: String,
    query: HashMap<String, String>,
    method: Method,
    bytes: Bytes,
    reply: tokio::sync::oneshot::Sender<Response>,
    permit: crate::access::AdmissionPermit,
    auth: Option<security::AuthLease>,
}
#[allow(clippy::too_many_arguments)] // Axum extracts request metadata before authenticated dispatch.
async fn dispatch(
    State(state): State<Arc<ServerState>>,
    auth: Option<Extension<security::AuthLease>>,
    Path(path): Path<String>,
    Query(query): Query<HashMap<String, String>>,
    uri: Uri,
    headers: HeaderMap,
    method: Method,
    bytes: Bytes,
) -> Response {
    if matches!(method, Method::GET)
        && matches!(
            path.split('/').collect::<Vec<_>>().as_slice(),
            ["components", "mobile"]
                | ["sessions", _, "message-summaries" | "message-window"]
                | ["projects", _, "attachment-image"]
                | [
                    "sessions",
                    _,
                    "observer",
                    "message-summaries" | "message-window"
                ]
        )
    {
        if let Err(error) = timeline::reject_duplicates(&uri) {
            return error.into_response();
        }
    }
    let workspace_v1 =
        path == "capabilities" && headers.get(WORKSPACE_VERSION).is_some_and(|v| v == "1");
    submit(&state, path, query, method, bytes, auth, workspace_v1).await
}

async fn browser_upload(
    State(state): State<Arc<ServerState>>,
    auth: Option<Extension<security::AuthLease>>,
    Path(id): Path<String>,
    Query(query): Query<HashMap<String, String>>,
    bytes: Bytes,
) -> Response {
    submit(
        &state,
        format!("projects/{id}/upload"),
        query,
        Method::POST,
        bytes,
        auth,
        false,
    )
    .await
}

async fn dispatch_plugin(
    State(state): State<Arc<ServerState>>,
    auth: Option<Extension<security::AuthLease>>,
    Query(query): Query<HashMap<String, String>>,
    bytes: Bytes,
) -> Response {
    submit(
        &state,
        "local/plugins".into(),
        query,
        Method::POST,
        bytes,
        auth,
        false,
    )
    .await
}

async fn submit(
    state: &Arc<ServerState>,
    path: String,
    query: HashMap<String, String>,
    method: Method,
    bytes: Bytes,
    auth: Option<Extension<security::AuthLease>>,
    workspace_v1: bool,
) -> Response {
    let auth = auth.map(|Extension(lease)| lease);
    if path != "health" && auth.is_none() {
        return security::authentication_required();
    }
    let Ok(permit) = state.admission.try_admit().await else {
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    };
    let (reply, result) = tokio::sync::oneshot::channel();
    let request = ApiRequest {
        workspace_v1,
        path,
        query,
        method,
        bytes,
        reply,
        permit,
        auth: auth.clone(),
    };
    let message = crate::executor::ExecutorRequest::Http(request);
    if let Some(auth) = &auth {
        if let Err(error) = crate::executor::publish_authenticated(state, auth, message).await {
            return if error.code == work_node_api::api::realtime::RealtimeErrorCode::AccessDenied {
                security::lease_failure(state, auth)
            } else {
                StatusCode::SERVICE_UNAVAILABLE.into_response()
            };
        }
    } else if state.requests.send(message).await.is_err() {
        // Only health reaches the public execution path.
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    result
        .await
        .unwrap_or_else(|_| StatusCode::SERVICE_UNAVAILABLE.into_response())
}
pub(crate) async fn execute(state: Arc<ServerState>, request: ApiRequest) {
    let ApiRequest {
        workspace_v1,
        path,
        query,
        method,
        bytes,
        mut reply,
        permit: _permit,
        auth,
    } = request;
    if *state.shutdown.borrow() {
        let _ = reply.send(StatusCode::SERVICE_UNAVAILABLE.into_response());
        return;
    }
    if path != "health" {
        let Some(auth) = &auth else {
            let _ = reply.send(security::authentication_required());
            return;
        };
        if !crate::scope::Policy::new(&state, Some(auth))
            .http(&state, method.as_str(), &path, &bytes)
            .await
        {
            let _ = reply.send(StatusCode::FORBIDDEN.into_response());
            return;
        }
        // Grant execution before creating the owner future. Revocation after
        // this point does not roll back or cancel already-started work.
        if state
            .security
            .while_authorized(auth, &state.sharing, || ())
            .await
            .is_none()
        {
            let _ = reply.send(security::lease_failure(&state, auth));
            return;
        }
    }
    let waiting =
        (path == "components/mobile" && method == Method::GET && query.contains_key("after"))
            || (path == "components/mobile/tasks/status" && method == Method::POST);
    let operation = perform(
        state.clone(),
        path,
        query,
        method,
        bytes,
        auth.clone(),
        workspace_v1,
    );
    // Only a read may be abandoned when its HTTP caller disconnects.
    let response = tokio::select! {
        () = reply.closed(), if waiting => return,
        response = operation => response,
    }
    .unwrap_or_else(IntoResponse::into_response);
    if let Some(auth) = &auth {
        let mut outgoing = Some((reply, response));
        state
            .security
            .while_authorized(auth, &state.sharing, || {
                if let Some((reply, response)) = outgoing.take() {
                    let _ = reply.send(response);
                }
            })
            .await;
        if let Some((reply, _)) = outgoing.take() {
            let _ = reply.send(security::lease_failure(&state, auth));
        }
    } else {
        let _ = reply.send(response);
    }
}
fn require_project_file_access(prefix: &[&str], access: ProjectFileAccess) -> Result<(), ApiError> {
    if matches!(
        (prefix, access),
        (["local"], ProjectFileAccess::Local) | ([], ProjectFileAccess::Collaboration)
    ) {
        Ok(())
    } else {
        Err(ApiError(
            StatusCode::FORBIDDEN,
            "project file writes are disabled".into(),
        ))
    }
}

// Older WorkrPi clients reject unknown fields inside each model and expect
// the historical boolean even when reasoning is unspecified in models.json.
fn project_catalog(catalog: &mut ProviderCatalog, extended: bool) {
    if !extended {
        catalog.model_capabilities = false;
        for definition in catalog
            .providers
            .iter_mut()
            .filter_map(|entry| entry.definition.as_mut())
        {
            for model in &mut definition.models {
                model.reasoning.get_or_insert(false);
                model.input = None;
                model.supported_thinking_levels = None;
            }
        }
    }
}

#[allow(clippy::too_many_lines)] // Explicit protocol mapping; no backend ownership here.
async fn perform(
    state: Arc<ServerState>,
    path: String,
    query: HashMap<String, String>,
    method: Method,
    bytes: Bytes,
    auth: Option<security::AuthLease>,
    workspace_v1: bool,
) -> Result<Response, ApiError> {
    if method == Method::POST && path == "local/plugins" {
        if !state.security.is_control() {
            return Err(ApiError(StatusCode::NOT_FOUND, "not found".into()));
        }
        let version = query
            .get("workVersion")
            .filter(|version| version.len() <= 64)
            .ok_or_else(|| ApiError(StatusCode::BAD_REQUEST, "missing Work version".into()))?
            .clone();
        let changes = query
            .get("extensionChanges")
            .map(|value| serde_json::from_str::<work_plugin_api::ExtensionChanges>(value))
            .transpose()
            .map_err(|_| ApiError(StatusCode::BAD_REQUEST, "invalid extension changes".into()))?
            .unwrap_or_default();
        let archive =
            tokio::task::spawn_blocking(move || work_plugin_api::Archive::parse(&bytes, &version))
                .await
                .map_err(|_| {
                    ApiError(
                        StatusCode::SERVICE_UNAVAILABLE,
                        "plugin archive worker failed".into(),
                    )
                })?
                .map_err(|error| ApiError(StatusCode::BAD_REQUEST, error))?;
        return Ok(Json(
            state
                .workspace
                .install_local_plugin_with_changes(Arc::new(archive), changes)
                .await?,
        )
        .into_response());
    }
    let parts: Vec<_> = path.split('/').collect();
    let w = &state.workspace;
    let policy = crate::scope::Policy::new(&state, auth.as_ref());
    if method == Method::POST && path == "handoff" {
        if !query.is_empty() {
            return Err(ApiError(StatusCode::BAD_REQUEST, "handoff.invalid".into()));
        }
        return handoff::exchange(&state, auth.as_ref(), &bytes).await;
    }
    if let (ProjectFileAccess::Browser(..), ["projects", id, resource]) =
        (state.project_file_access, parts.as_slice())
    {
        if !matches!(*resource, "rename" | "metadata") {
            return browser::project(w, id, resource, &query, bytes).await;
        }
    }
    let extended = query.get("modelCapabilities").is_some_and(|v| v == "1");
    if let ("POST", ["sessions", id, "open"]) = (method.as_str(), parts.as_slice())
        && query
            .get(SESSION_SYNC_QUERY.0)
            .is_some_and(|v| v == SESSION_SYNC_QUERY.1)
    {
        let cursor = if bytes.is_empty() {
            None
        } else {
            serde_json::from_slice(&bytes)
                .map_err(|_| ApiError(StatusCode::BAD_REQUEST, "invalid_resume_cursor".into()))?
        };
        let mut opening = w.open_session_sync(id, cursor).await?;
        if let Some(sync) = &mut opening.sync {
            policy.filter_access(&mut sync.access);
        }
        return Ok(([(header::CACHE_CONTROL, "no-store")], Json(opening)).into_response());
    }
    if let ("POST", ["sessions", id, "run-timings", "query"]) = (method.as_str(), parts.as_slice())
    {
        let request: work_node_api::api::RunTimingsQuery = serde_json::from_slice(&bytes)
            .map_err(|_| ApiError(StatusCode::BAD_REQUEST, "invalid run timings query".into()))?;
        let page = w.run_timings_page(id, request).await?;
        return Ok(([(header::CACHE_CONTROL, "no-store")], Json(page)).into_response());
    }
    if let ("POST", ["sessions", id, "langfuse", "query"]) = (method.as_str(), parts.as_slice()) {
        let result = match serde_json::from_slice(&bytes) {
            Ok(query) => w
                .langfuse_trace(id, query)
                .await
                .map(Json)
                .map_err(langfuse_error),
            Err(_) => Err(ApiError(
                StatusCode::BAD_REQUEST,
                "invalid Langfuse query".into(),
            )),
        };
        return Ok(([(header::CACHE_CONTROL, "no-store")], result).into_response());
    }
    if let ("POST", ["providers", "probe"]) = (method.as_str(), parts.as_slice()) {
        let result = match serde_json::from_slice::<ProviderProbeRequest>(&bytes) {
            Ok(mut request) => {
                if extended && request.action == ProviderProbeAction::Models {
                    request.action = ProviderProbeAction::ModelsWithCapabilities;
                }
                w.provider_probe(request).await.map(Json).map_err(|error| {
                    ApiError(ApiError::from(error).0, "provider operation failed".into())
                })
            }
            Err(_) => Err(ApiError(
                StatusCode::BAD_REQUEST,
                "invalid typed resource request".into(),
            )),
        };
        return Ok(([(header::CACHE_CONTROL, "no-store")], result).into_response());
    }
    match (method.as_str(), parts.as_slice()) {
        (
            "POST",
            [
                prefix @ ..,
                "projects",
                id,
                operation @ ("file" | "upload" | "file-mutations"),
            ],
        ) => {
            require_project_file_access(prefix, state.project_file_access)?;
            match *operation {
                "file" => {
                    let request = serde_json::from_slice(&bytes).map_err(|_| {
                        ApiError(StatusCode::BAD_REQUEST, "invalid project file save".into())
                    })?;
                    w.save_project_file(id, request).await?;
                }
                "file-mutations" => {
                    let request = serde_json::from_slice(&bytes).map_err(|_| {
                        ApiError(
                            StatusCode::BAD_REQUEST,
                            "invalid project file mutation".into(),
                        )
                    })?;
                    w.mutate_project_file(id, request).await?;
                }
                _ => {
                    let path = query
                        .get("path")
                        .filter(|_| query.len() == 1)
                        .ok_or_else(|| {
                            ApiError(StatusCode::BAD_REQUEST, "expected an upload path".into())
                        })?;
                    if bytes.len() > work_node_api::api::PROJECT_FILE_UPLOAD_MAX_BYTES {
                        return Err(ApiError(
                            StatusCode::PAYLOAD_TOO_LARGE,
                            "project upload exceeds 4 MiB".into(),
                        ));
                    }
                    w.upload_project_file(
                        id,
                        work_node_api::api::ProjectFileUpload {
                            path: path.clone(),
                            bytes: bytes.to_vec(),
                        },
                    )
                    .await?;
                }
            }
            return Ok(StatusCode::NO_CONTENT.into_response());
        }
        ("GET", [prefix @ .., "projects", id, "file-revision"]) => {
            require_project_file_access(prefix, state.project_file_access)?;
            let path = query
                .get("path")
                .filter(|_| query.len() == 1)
                .ok_or_else(|| {
                    ApiError(StatusCode::BAD_REQUEST, "expected a revision path".into())
                })?;
            let revision = w.project_file_revision(id, path).await?;
            return Ok(([(header::CACHE_CONTROL, "no-store")], Json(revision)).into_response());
        }
        _ => {}
    }
    // Keep mobile invocation out of the generic JSON decoder so duplicate keys
    // are rejected. A scoped grant cannot opt into an owner surface.
    if matches!(
        (method.as_str(), parts.as_slice()),
        (
            "GET",
            ["components", "mobile"] | ["components", "mobile", "reviews", _]
        ) | (
            "POST",
            ["components", "mobile", "invoke" | "reviews"]
                | ["components", "mobile", "visibility", "read" | "publish"]
                | [
                    "components",
                    "mobile",
                    "tasks",
                    "status" | "start" | "cancel"
                ]
        )
    ) {
        let lease = auth
            .as_ref()
            .filter(|lease| !lease.invited() && !policy.limited())
            .filter(|_| {
                !matches!(state.project_file_access, ProjectFileAccess::Browser(..))
                    && !state.security.is_control()
            })
            .ok_or_else(|| ApiError(StatusCode::FORBIDDEN, "mobile_owner_required".into()))?;
        let invalid = || ApiError(StatusCode::BAD_REQUEST, "mobile_item_invalid".into());
        if let [_, _, "visibility", action] = parts.as_slice() {
            if !query.is_empty() || bytes.len() > MAX_VISIBILITY_BYTES {
                return Err(invalid());
            }
            let host = w.component_host();
            let expired = || ApiError(StatusCode::FORBIDDEN, "mobile_access_expired".into());
            let conflict = || ApiError(StatusCode::CONFLICT, "mobile_visibility_changed".into());
            let snapshot = match *action {
                "read" => {
                    let request = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
                    let pending = state
                        .security
                        .while_authorized(lease, &state.sharing, || {
                            host.read_mobile_visibility(request)
                        })
                        .await
                        .ok_or_else(expired)?
                        .ok_or_else(conflict)?;
                    // The publisher may use the same listener. Never recursively
                    // acquire sharing's read lease while a writer is pending.
                    host.finish_mobile_visibility(pending)
                }
                "publish" => {
                    let request = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
                    let request = host
                        .prepare_mobile_visibility(request)
                        .ok_or_else(conflict)?;
                    let access = Arc::downgrade(&state.access);
                    let owner = lease.clone();
                    state
                        .security
                        .while_authorized(lease, &state.sharing, || {
                            host.publish_mobile_visibility(
                                request,
                                Arc::new(move || {
                                    access.upgrade().is_some_and(|state| {
                                        !*state.shutdown.borrow() && owner.is_valid(&state.sharing)
                                    })
                                }),
                            )
                        })
                        .await
                        .ok_or_else(expired)?
                }
                _ => return Err(invalid()),
            }
            .ok_or_else(conflict)?;
            return Ok(([(header::CACHE_CONTROL, "no-store")], Json(snapshot)).into_response());
        }
        if let [_, _, "reviews", rest @ ..] = parts.as_slice() {
            // Reviews are requests only. No HTTP endpoint may approve one. The
            // host checks this login again under the owner registration lock.
            if !query.is_empty() || bytes.len() > MAX_ITEM_BYTES {
                return Err(invalid());
            }
            let host = w.component_host();
            let receipt = match rest {
                [] => {
                    let request = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
                    let access = Arc::downgrade(&state.access);
                    let owner = lease.clone();
                    host.request_review(
                        lease.principal(),
                        request,
                        Arc::new(move || {
                            access.upgrade().is_some_and(|state| {
                                !*state.shutdown.borrow() && owner.is_valid(&state.sharing)
                            })
                        }),
                    )
                }
                [id] if bytes.is_empty()
                    && id.len() == 32
                    && id
                        .bytes()
                        .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()) =>
                {
                    host.review_receipt(lease.principal(), id)
                }
                _ => return Err(invalid()),
            }
            .map_err(|_| ApiError(StatusCode::BAD_REQUEST, "mobile_review_unavailable".into()))?;
            return Ok(([(header::CACHE_CONTROL, "no-store")], Json(receipt)).into_response());
        }
        // The revision is the same lowercase 64-hex generation pinned by v1 items.
        let after = query.get("after").filter(|v| {
            method == Method::GET
                && v.len() == 64
                && v.bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        });
        if query.len() != usize::from(after.is_some()) || bytes.len() > MAX_ITEM_BYTES {
            return Err(invalid());
        }
        if let [_, _, "tasks", action] = parts.as_slice() {
            let expired = || ApiError(StatusCode::FORBIDDEN, "mobile_access_expired".into());
            let principal = lease.principal();
            let data = match *action {
                "status" => {
                    let read = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
                    let poll = || w.mobile_task_read(principal, &read);
                    let (data, next) = state
                        .security
                        .while_authorized(lease, &state.sharing, poll)
                        .await
                        .ok_or_else(expired)??;
                    if let Some(mut next) = next {
                        tokio::select! {
                            () = lease.invalidated(&state.sharing, &state.shutdown) => return Ok(security::lease_failure(&state, lease)),
                            changed = w.mobile_changed(&data.generation) => changed?,
                            _ = next.changed() => (),
                            () = tokio::time::sleep(MOBILE_WAIT) => (),
                        }
                        state
                            .security
                            .while_authorized(lease, &state.sharing, poll)
                            .await
                            .ok_or_else(expired)??
                            .0
                    } else {
                        data
                    }
                }
                "start" => {
                    let item = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
                    let owner = lease.clone();
                    let access = state.access.clone();
                    let revoked =
                        async move { owner.invalidated(&access.sharing, &access.shutdown).await };
                    state
                        .security
                        .while_authorized(lease, &state.sharing, || {
                            w.mobile_task_start(principal, item, revoked)
                        })
                        .await
                        .ok_or_else(expired)??
                }
                "cancel" => {
                    let cancel = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
                    state
                        .security
                        .while_authorized(lease, &state.sharing, || {
                            w.mobile_task_cancel(principal, &cancel)
                        })
                        .await
                        .ok_or_else(expired)??
                }
                _ => return Err(invalid()),
            };
            return Ok(([(header::CACHE_CONTROL, "no-store")], Json(data)).into_response());
        }
        let item = if method == Method::POST {
            Some(serde_json::from_slice(&bytes).map_err(|_| invalid())?)
        } else if bytes.is_empty() {
            None
        } else {
            return Err(invalid());
        };
        if let Some(revision) = after {
            tokio::select! {
                () = lease.invalidated(&state.sharing, &state.shutdown) => return Ok(security::lease_failure(&state, lease)),
                changed = w.mobile_changed(revision) => changed?,
                () = tokio::time::sleep(MOBILE_WAIT) => (),
            }
        }
        let result = state
            .security
            .while_authorized(lease, &state.sharing, || match item {
                Some(item) => w.mobile_invoke(item).map(|v| Json(v).into_response()),
                None => w.mobile_snapshot().map(|(revision, catalog)| {
                    let body = if after == Some(&revision) {
                        Json(json!({"unchanged":true})).into_response()
                    } else {
                        Json(catalog).into_response()
                    };
                    ([(MOBILE_REVISION, revision)], body).into_response()
                }),
            })
            .await
            .ok_or_else(|| ApiError(StatusCode::FORBIDDEN, "mobile_access_expired".into()))??;
        return Ok(([(header::CACHE_CONTROL, "no-store")], result).into_response());
    }
    let body: Value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes)
            .map_err(|_| ApiError(StatusCode::BAD_REQUEST, "invalid JSON".into()))?
    };
    match portal::dispatch(
        w.as_ref(),
        method.as_str(),
        &parts,
        &query,
        &body,
        auth.as_ref().map(security::AuthLease::principal),
    )
    .await
    {
        Ok(Some(value)) => return Ok(Json(value).into_response()),
        Ok(None) => {}
        // Only the Portal owner's pre-install acquisition failures map to 502 here.
        Err(ApiError(StatusCode::BAD_GATEWAY, message)) => {
            return Ok((
                StatusCode::BAD_GATEWAY,
                Json(json!({
                    "error": message,
                    "code": work_node_api::api::PORTAL_ACQUISITION_FAILED,
                })),
            )
                .into_response());
        }
        Err(error) => return Err(error),
    }
    if let Some(value) = packages::dispatch(w.as_ref(), method.as_str(), &parts, &body).await? {
        return Ok(Json(value).into_response());
    }
    let path_query = query.get("path").map_or("", String::as_str);
    // Local history can include CLI-only conversations outside the shared registry.
    // The browser observer also uses a control token, but lacks desktop authority.
    let desktop = state.security.is_control()
        && matches!(state.project_file_access, ProjectFileAccess::Local);
    let value = match (method.as_str(), parts.as_slice()) {
        ("POST", ["local", "saved-conversations"]) if desktop => {
            json!(w.saved_conversations(text(&body, "project")?).await?)
        }
        ("POST", ["local", "saved-conversations", "preview"]) if desktop => {
            json!(
                w.preview_saved_conversation(text(&body, "project")?, text(&body, "id")?)
                    .await?
            )
        }
        ("POST", ["local", "saved-conversations", "open"]) if desktop => {
            json!(
                w.continue_saved_conversation(text(&body, "project")?, text(&body, "id")?)
                    .await?
            )
        }
        ("POST", ["local", "close-agent"]) if desktop => {
            w.close_idle_session(text(&body, "id")?).await?;
            Value::Null
        }
        ("POST", ["local", "model-stream"]) if desktop => {
            #[derive(serde::Deserialize)]
            #[serde(deny_unknown_fields)]
            struct ModelCall {
                project: String,
                request: work_node_api::api::ModelStreamRequest,
            }
            let call: ModelCall = typed_body(&body)?;
            w.model_stream(&call.project, call.request).await?
        }
        ("POST", ["local", "session-control"]) if desktop => {
            #[derive(serde::Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Control {
                project: String,
                session: String,
                request: work_node_api::api::SessionControlRequest,
            }
            let call: Control = typed_body(&body)?;
            Box::pin(w.plugin_control(&call.project, &call.session, call.request)).await?
        }
        ("POST", ["local", "live-tool-access"]) if desktop => {
            json!(w.live_tool_access(typed_body(&body)?).await?)
        }
        ("POST", ["local", "session-tool"]) if desktop => {
            #[derive(serde::Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Tool {
                project: String,
                session: String,
                request: work_node_api::api::SessionToolRequest,
            }
            let tool: Tool = typed_body(&body)?;
            w.session_tool(&tool.project, &tool.session, tool.request)
                .await?
        }
        ("POST", ["local", "restricted-session"]) if state.security.is_control() => {
            #[derive(serde::Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Restricted {
                project: String,
                tools: Vec<String>,
            }
            let request: Restricted = typed_body(&body)?;
            let tools: Vec<_> = request.tools.iter().map(String::as_str).collect();
            json!({"sessionId":w.create_restricted_session(&request.project, &tools).await?})
        }
        ("POST", ["local", "control-session"]) if state.security.is_control() => {
            json!({"sessionId":w.control_session().await?})
        }
        ("POST", ["local", "project-directory"]) if state.security.is_control() => {
            json!({"project":w.create_project_directory(text(&body,"name")?, std::path::Path::new(text(&body,"path")?), body["initGit"].as_bool().unwrap_or(false)).await?})
        }
        ("GET", ["local", "projects", id, "git"]) if state.security.is_control() => {
            json!(w.project_git(id).await?)
        }
        ("POST", ["local", "projects", id, "git", "action"]) if state.security.is_control() => {
            json!(w.project_git_action(id, typed_body(&body)?).await?)
        }
        ("POST", ["local", "projects", id, "git", "draft"]) if state.security.is_control() => {
            #[derive(serde::Deserialize)]
            struct DraftRequest {
                model: Option<(String, String)>,
                instructions: Option<String>,
            }
            let request: DraftRequest = typed_body(&body)?;
            json!(
                w.project_git_draft_with_instructions(id, request.model, request.instructions)
                    .await?
            )
        }
        ("GET", ["health"]) => {
            let enabled = state.sharing.enabled();
            let mut health = json!({"ok":true,"service":"rpi-work-desktop","version":env!("CARGO_PKG_VERSION"),"protocol":"rpi","nodeId":state.node_id,"sharingEnabled":enabled});
            if enabled && let Some(name) = state.discovery_name.get() {
                health["deviceName"] = name.into();
            }
            health
        }
        ("POST", ["tts"]) => {
            let text = text(&body, "text")?.trim();
            let voice = optional(&body, "voice").unwrap_or("zh-CN-XiaoxiaoNeural");
            if text.is_empty() || text.chars().count() > 12_000 {
                return Err(ApiError(StatusCode::BAD_REQUEST, "invalid TTS text".into()));
            }
            if voice.is_empty()
                || voice.len() > 96
                || !voice
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
            {
                return Err(ApiError(
                    StatusCode::BAD_REQUEST,
                    "invalid TTS voice".into(),
                ));
            }
            let (text, voice) = (text.to_owned(), voice.to_owned());
            return match tokio::task::spawn_blocking(move || rpi_tts::synthesize(&text, &voice))
                .await
            {
                Ok(Ok(audio)) => Ok((
                    [
                        (header::CONTENT_TYPE, "audio/mpeg"),
                        (header::CACHE_CONTROL, "no-store"),
                    ],
                    audio,
                )
                    .into_response()),
                Ok(Err(error)) => {
                    eprintln!("rpi-work: TTS synthesis failed: {error}");
                    Err(ApiError(
                        StatusCode::BAD_GATEWAY,
                        "TTS synthesis failed".into(),
                    ))
                }
                Err(_) => Err(ApiError(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "TTS worker failed".into(),
                )),
            };
        }
        ("GET", ["capabilities"]) => {
            use work_node_api::api::{PROJECT_FILE_SAVE_ACTION, PROJECT_FILE_UPLOAD_ACTION};
            let mut capabilities = w.capabilities().await?;
            let actions = &mut capabilities.supported_actions;
            if handoff::allowed(&state, auth.as_ref()) {
                actions.push(work_node_api::api::HANDOFF_PRESENCE_ACTION.into());
            } else {
                actions.retain(|action| action != work_node_api::api::HANDOFF_ACTION);
            }
            actions.retain(|action| {
                action != PROJECT_FILE_SAVE_ACTION
                    && action != PROJECT_FILE_UPLOAD_ACTION
                    && action != PROJECT_FILE_MUTATE_ACTION
            });
            if matches!(
                state.project_file_access,
                ProjectFileAccess::Local | ProjectFileAccess::Collaboration
            ) {
                actions.extend([
                    PROJECT_FILE_SAVE_ACTION.into(),
                    PROJECT_FILE_UPLOAD_ACTION.into(),
                    PROJECT_FILE_MUTATE_ACTION.into(),
                ]);
            }
            if matches!(state.project_file_access, ProjectFileAccess::Browser(..)) {
                capabilities
                    .supported_commands
                    .retain(|cmd| browser::command_allowed(cmd));
            }
            if policy.limited() {
                capabilities.supported_actions.clear();
                capabilities
                    .supported_commands
                    .retain(|name| policy.command(name));
            }
            let mut response = json!(capabilities);
            if workspace_v1
                && let ProjectFileAccess::Browser(access, _, options) = state.project_file_access
            {
                response["workspaceAccessV1"] = json!(access);
                if access == WebWorkspace::Manage {
                    response["workspaceFeaturesV1"] =
                        json!(browser::WorkspaceFeatures::from(options));
                }
            }
            if state.security.is_control() {
                response["desktopLivePrompt"] = Value::Bool(true);
            }
            response
        }
        ("GET", ["realtime", "operations", epoch, id]) => {
            let lease = auth.as_ref().ok_or_else(|| {
                ApiError(StatusCode::UNAUTHORIZED, "authentication required".into())
            })?;
            let reference = work_node_api::api::realtime::OperationRef {
                owner_epoch: (*epoch).into(),
                operation_id: (*id).into(),
            };
            reference.validate().map_err(|_| {
                ApiError(
                    StatusCode::BAD_REQUEST,
                    "invalid operation reference".into(),
                )
            })?;
            json!(
                w.remote_operations()
                    .status(lease.principal(), &reference)?
            )
        }
        ("GET", ["components"]) => json!(w.component_catalog()?),
        ("POST", ["components"]) => {
            let request = typed_body(&body)?;
            json!(if desktop {
                w.component_install(request)?
            } else {
                w.component_install_remote(request)?
            })
        }
        ("GET", ["components", id, "panels", panel]) => {
            json!({"html":w.component_panel(id, panel)?})
        }
        ("POST", ["components", id, "call"]) => {
            json!(w.component_call(id, typed_body(&body)?, state.security.is_control())?)
        }
        ("DELETE", ["components", id]) => {
            if desktop {
                w.component_remove(id)?;
            } else {
                w.component_remove_remote(id)?;
            }
            json!({"ok":true})
        }
        ("GET", ["providers"]) => {
            let (key, version) = work_node_api::api::PROVIDER_SAVED_QUERY;
            let mut catalog = if query.get(key).is_some_and(|value| value == version) {
                w.saved_provider_catalog().await?
            } else {
                w.provider_catalog().await?
            };
            project_catalog(&mut catalog, extended);
            json!(catalog)
        }
        ("GET", ["providers", "available"]) => {
            let (key, version) = work_node_api::api::PROVIDER_AUTH_QUERY;
            if query.get(key).is_some_and(|value| value == version) {
                json!(w.provider_directory().await?)
            } else {
                json!(w.provider_available().await?)
            }
        }
        ("POST", ["providers", "subscription", "oauth"]) => {
            json!(w.provider_login(typed_body(&body)?).await?)
        }
        ("POST", ["providers"]) => {
            let request: work_node_api::api::ProviderMutation = typed_body(&body)?;
            let mut receipt = w.provider_mutate_with_format(request, extended).await?;
            project_catalog(&mut receipt.catalog, extended);
            json!(receipt)
        }
        ("GET", ["providers", "install-extension"]) => {
            json!({"installed":w.provider_extension_installed().await?})
        }
        ("POST", ["providers", "install-extension"]) => {
            json!(w.provider_extension_install(typed_body(&body)?).await?)
        }
        ("POST", ["providers", "subscription", "start"]) => {
            json!(w.provider_subscription_start(typed_body(&body)?).await?)
        }
        ("POST", ["providers", "subscription", "exchange"]) => {
            let mut receipt = w.provider_subscription_exchange(typed_body(&body)?).await?;
            project_catalog(&mut receipt.catalog, extended);
            json!(receipt)
        }
        ("POST", ["providers", "subscription", "cancel"]) => {
            w.provider_subscription_cancel(typed_body(&body)?).await;
            json!({"ok":true})
        }
        ("POST", ["providers", "release-idle-hosts"]) => {
            // Explicit empty object only; no session/project/path selectors.
            if !body.as_object().is_some_and(serde_json::Map::is_empty) {
                return Err(ApiError(
                    StatusCode::BAD_REQUEST,
                    "expected empty object".into(),
                ));
            }
            json!(w.provider_release_hosts().await?)
        }
        ("GET", ["projects"])
            if matches!(
                state.project_file_access,
                ProjectFileAccess::Browser(
                    WebWorkspace::Manage,
                    _,
                    crate::BrowserOptions {
                        project_management: true,
                        ..
                    }
                )
            ) =>
        {
            let scope = state.sharing.scope();
            json!({"projectsRoot": w.projects_root(),"projects":w.browser_projects().await?.into_iter().filter(|entry| scope.allows_project(&entry.project.id)).collect::<Vec<_>>()})
        }
        ("POST", ["projects"])
            if matches!(state.project_file_access, ProjectFileAccess::Browser(..)) =>
        {
            #[derive(serde::Deserialize)]
            #[serde(deny_unknown_fields, rename_all = "camelCase")]
            struct CreateProject {
                name: String,
                #[serde(default)]
                init_git: bool,
            }
            let input: CreateProject = typed_body(&body)?;
            // Never accept a browser-selected absolute path or register an existing directory.
            json!({"project":w.create_project(&input.name,None,input.init_git).await?})
        }
        ("POST", ["projects", id, "metadata"])
            if matches!(state.project_file_access, ProjectFileAccess::Browser(..)) =>
        {
            #[derive(serde::Deserialize)]
            #[serde(deny_unknown_fields)]
            struct ProjectMetadata {
                archived: bool,
            }
            let input: ProjectMetadata = typed_body(&body)?;
            json!({"project":w.set_browser_archive(id,input.archived)?})
        }
        ("GET", ["projects"]) => {
            let parents = if policy.sessions_only() {
                Some(
                    w.sessions()
                        .await?
                        .into_iter()
                        .filter(|row| policy.session(row))
                        .filter_map(|row| row.project_id)
                        .collect::<std::collections::HashSet<_>>(),
                )
            } else {
                None
            };
            let mut projects = w.projects().await?;
            projects.retain(|p| {
                policy.project(&p.id) && parents.as_ref().is_none_or(|ids| ids.contains(&p.id))
            });
            if policy.sessions_only() {
                for project in &mut projects {
                    project.path.clear();
                }
            }
            json!({"projects": projects})
        }
        ("POST", ["projects"]) => {
            json!({"project":w.create_project(text(&body,"name")?,optional(&body,"path"),body["initGit"].as_bool().unwrap_or(false)).await?})
        }
        ("GET", ["project-folders"])
            if query.get("picker").is_some_and(|v| v == "1")
                && state.mobile_project_creation.is_some() =>
        {
            let root = state
                .mobile_project_creation
                .as_ref()
                .and_then(|policy| policy.root.as_deref());
            let path = if path_query.is_empty() {
                root.and_then(std::path::Path::to_str).unwrap_or("")
            } else {
                path_query
            };
            let listing = w.project_folders(path).await?;
            let allowed = w.can_create_project_in(root, std::path::Path::new(&listing.path));
            let mut value = json!(listing);
            value["canCreate"] = json!(allowed);
            value
        }
        ("GET", ["project-folders"]) => json!(w.project_folders(path_query).await?),
        ("POST", ["project-folders", "create"]) => {
            #[derive(serde::Deserialize)]
            #[serde(deny_unknown_fields)]
            struct CreateInFolder {
                parent: std::path::PathBuf,
                name: String,
            }
            let policy = state.mobile_project_creation.as_ref().ok_or_else(|| {
                ApiError(
                    StatusCode::NOT_IMPLEMENTED,
                    "mobile project creation is disabled".into(),
                )
            })?;
            let request: CreateInFolder = typed_body(&body)?;
            let project = w
                .create_project_in(policy.root.as_deref(), &request.parent, &request.name)
                .await?;
            json!({"project":project})
        }
        ("DELETE", ["projects", id]) => {
            w.remove_project(id).await?;
            json!({"ok":true})
        }
        ("POST", ["projects", id, "rename"]) => {
            json!({"project":w.rename_project(id,text(&body,"name")?).await?})
        }
        ("GET", ["projects", id, "files"])
            if query.contains_key("page") || query.contains_key("cursor") =>
        {
            if query.get("page").map(String::as_str) != Some("1") {
                return Err(ApiError(StatusCode::BAD_REQUEST, "expected page=1".into()));
            }
            json!(
                w.files_page(id, path_query, query.get("cursor").map(String::as_str))
                    .await?
            )
        }
        ("GET", ["projects", id, "files"]) => json!(w.files(id, path_query).await?),
        ("GET", ["projects", id, "file"]) => json!(w.file(id, path_query).await?),
        ("GET", ["projects", id, "download"]) => {
            use work_node_runtime::workspace::browser::{ProjectContent, ProjectRead};
            let ProjectContent::Binary { media_type, bytes } = w
                .read_project_content(id, "", path_query, ProjectRead::Download)
                .await?
            else {
                return Err(ApiError(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "invalid download".into(),
                ));
            };
            return Ok((
                [
                    (header::CONTENT_TYPE, media_type),
                    (header::CONTENT_DISPOSITION, "attachment"),
                    (header::CACHE_CONTROL, "no-store"),
                    (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
                ],
                bytes,
            )
                .into_response());
        }
        ("GET", ["projects", id, "file-location"]) => json!(w.file_location(id, path_query).await?),
        ("GET", ["projects", id, "checkout-file"]) => json!(w.checkout_file(id, path_query).await?),
        (
            "GET",
            [
                "projects",
                id,
                operation @ ("image" | "checkout-image" | "attachment-image"),
            ],
        ) => {
            let image = match *operation {
                "attachment-image" => {
                    if query.len() != 3 {
                        return Err(ApiError(
                            StatusCode::BAD_REQUEST,
                            "invalid attachment query".into(),
                        ));
                    }
                    let field = |key: &str| {
                        query.get(key).map(String::as_str).ok_or_else(|| {
                            ApiError(StatusCode::BAD_REQUEST, "invalid attachment query".into())
                        })
                    };
                    w.session_attachment_image(
                        id,
                        field("sessionId")?,
                        field("sha256")?,
                        field("name")?,
                    )
                    .await?
                }
                "image" => w.image(id, path_query).await?,
                _ => w.checkout_image(id, path_query).await?,
            };
            return Ok((
                [
                    (header::CONTENT_TYPE, image.media_type.as_str()),
                    (header::CACHE_CONTROL, "no-store"),
                    (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
                ],
                image.bytes,
            )
                .into_response());
        }
        ("GET", ["projects", id, "search"]) => {
            use work_node_api::api::{ProjectSearchMode, ProjectSearchQuery};
            let mode = match query.get("mode").map(String::as_str) {
                Some("fileName") => ProjectSearchMode::FileName,
                Some("text") => ProjectSearchMode::Text,
                _ => {
                    return Err(ApiError(
                        StatusCode::BAD_REQUEST,
                        "expected project search mode".into(),
                    ));
                }
            };
            let query = query.get("query").ok_or_else(|| {
                ApiError(
                    StatusCode::BAD_REQUEST,
                    "expected project search query".into(),
                )
            })?;
            json!(
                w.project_search(
                    id,
                    ProjectSearchQuery {
                        mode,
                        directory: path_query.into(),
                        query: query.clone()
                    }
                )
                .await?
            )
        }
        ("GET", ["projects", id, "git", "file-history"]) => {
            json!(w.git_file_history(id, path_query).await?)
        }
        ("GET", ["projects", id, "git", "file-diff"]) => json!(
            w.git_file_diff(id, path_query, query.get("revision").map(String::as_str))
                .await?
        ),
        ("GET", ["projects", id, "git", "status"]) => json!(w.git_status(id).await?),
        ("GET", ["projects", id, "git", "diff"]) => json!(
            w.diff(
                id,
                path_query,
                query.get("staged").is_some_and(|s| s == "true")
            )
            .await?
        ),
        ("GET", ["native-resources"]) => json!(w.native_global_catalog().await?),
        ("GET", ["native-resources", reference, "references"]) => {
            json!(w.native_global_resource_references(reference).await?)
        }
        ("POST", ["native-resources"]) => {
            json!(w.native_manage_global(typed_body(&body)?).await?)
        }
        ("GET", ["projects", id, "native-resources"]) => json!(w.native_catalog(id).await?),
        ("GET", ["projects", id, "native-resources", reference, "references"]) => {
            json!(w.native_resource_references(id, reference).await?)
        }
        ("GET", ["projects", id, "native-resource-config"]) => {
            json!(w.native_project_resources(id).await?)
        }
        ("POST", ["projects", id, "native-resource-config"]) => {
            json!(w.native_apply_project(id, typed_body(&body)?).await?)
        }
        ("POST", ["projects", id, "native-resources"]) => {
            json!(w.native_manage(id, typed_body(&body)?).await?)
        }
        ("POST", ["projects", id, "resource-sessions"]) => {
            json!({"sessionId":w.native_create(id, typed_body(&body)?).await?})
        }
        ("POST", ["projects", id, "release-idle-resource-hosts"]) => {
            #[derive(serde::Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Release {
                scope: work_node_api::api::NativeScope,
            }
            let request: Release = typed_body(&body)?;
            json!(w.native_release(id, request.scope).await?)
        }
        ("POST", ["projects", id, "authoring"]) => {
            json!(w.authoring(id, typed_body(&body)?).await?)
        }
        ("GET", ["sessions", id, "resources"]) => json!(w.native_session_resources(id).await?),
        ("POST", ["sessions", id, "resources"]) => {
            json!(w.native_apply(id, typed_body(&body)?).await?)
        }
        ("POST", ["sessions", id, "saved-resource-history"]) => {
            #[derive(serde::Deserialize)]
            #[serde(deny_unknown_fields)]
            struct History {
                cursor: Option<String>,
            }
            let request: History = typed_body(&body)?;
            json!(w.native_saved_history(id, request.cursor).await?)
        }
        ("GET", ["agent-backends"]) => json!({"backends":w.agent_backends().await?}),
        ("GET", ["sessions", id, "agent-binding"]) => json!(w.session_agent_binding(id).await?),
        ("GET", ["sessions", id, "access"]) => {
            let mut access = w.session_access(id).await?;
            policy.filter_access(&mut access);
            json!(access)
        }
        ("GET", ["sessions", id, "slash-commands"]) => json!(w.session_slash_commands(id).await?),
        (
            "GET",
            [
                "sessions",
                id,
                "observer",
                resource @ ("message-summaries" | "message-window"),
            ],
        ) if state.security.is_control() => {
            let window = *resource == "message-window";
            w.observer_message_query(id, window, timeline::parameters(&query, window)?)
                .await?
        }
        ("GET", ["sessions", id, "message-summaries"]) => {
            w.command_data::<Value>(
                id,
                "get_message_summaries",
                timeline::parameters(&query, false)?,
            )
            .await?
        }
        ("GET", ["sessions", id, "message-window"]) => {
            w.command_data::<Value>(
                id,
                "get_message_window",
                timeline::parameters(&query, true)?,
            )
            .await?
        }
        ("POST", ["sessions", id, "tool-program", "children", "query"]) => {
            w.tool_program_children(id, body).await?
        }
        ("POST", ["sessions", id, "tool-program", "phases", "query"]) => {
            w.tool_program_phases(id, body).await?
        }
        ("POST", ["sessions", id, "tool-program", "body", "query"]) => {
            w.tool_program_body(id, body).await?
        }
        ("POST", ["sessions", id, "tool-program", "snapshot"]) => {
            w.tool_program_snapshot(id, body).await?
        }
        ("POST", ["sessions", id, "dialogs"]) => {
            use work_node_api::api::realtime::RealtimeOperationKind as Kind;
            let kind = if body.get("cancelled") == Some(&Value::Bool(true)) {
                Kind::CancelDialog
            } else {
                Kind::DialogResponse
            };
            session_operations::perform(w, id, kind, &body).await?
        }
        ("GET", ["sessions", id, "configuration"]) => {
            let mut config = w.session_configuration(id).await?;
            if policy.limited() {
                config
                    .supported_commands
                    .retain(|name| policy.command(name));
                config.config_options.clear();
            }
            json!(config)
        }
        ("POST", ["sessions", id, "configuration"]) => {
            session_operations::perform(
                w,
                id,
                work_node_api::api::realtime::RealtimeOperationKind::SetConfiguration,
                &body,
            )
            .await?
        }
        ("POST", ["usage", "query"]) => json!(w.usage_batch(typed_body(&body)?).await?),
        ("POST", ["usage", "entries"]) => json!(w.usage_entries(typed_body(&body)?).await?),
        ("GET", ["sessions"])
            if matches!(
                state.project_file_access,
                ProjectFileAccess::Browser(WebWorkspace::Manage, ..)
            ) =>
        {
            let scope = state.sharing.scope();
            json!({"sessions":w.browser_sessions().await?.into_iter().filter(|entry| {
                scope.allows_session(&entry.summary.session_id) && entry.summary.project_id.as_deref().is_none_or(|id|scope.allows_project(id))
            }).collect::<Vec<_>>()})
        }
        ("GET", ["sessions"]) => {
            json!({"sessions":w.sessions().await?.into_iter().filter(|session| policy.session(session)).collect::<Vec<_>>()})
        }
        ("POST", ["sessions"]) => {
            if matches!(state.project_file_access, ProjectFileAccess::Browser(..))
                && (body.get("backend").is_some() || body.get("resources").is_some())
            {
                return Err(ApiError(
                    StatusCode::BAD_REQUEST,
                    "unsupported workspace options".into(),
                ));
            }
            let backend = optional(&body, "backend").unwrap_or("rpi");
            let id = w
                .create_session_with_backend(optional(&body, "projectId"), backend)
                .await
                .map_err(|error| match error {
                    WorkspaceError::Runtime(ref cause)
                        if backend != "rpi" && cause.acp_auth_required() =>
                    {
                        ApiError(StatusCode::UNPROCESSABLE_ENTITY, "ACP authentication required".into())
                    }
                    // The workspace has rolled back the provisional session before returning.
                    WorkspaceError::Runtime(
                        RuntimeError::Acp(_)
                        | RuntimeError::Process(_)
                        | RuntimeError::ChildExited(_)
                        | RuntimeError::ProtocolMismatch(_),
                    ) if backend != "rpi" => ApiError(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "ACP session could not start. Check the agent installation and sign-in on this node.".into(),
                    ),
                    error => error.into(),
                })?;
            json!({"sessionId":id})
        }
        ("GET", ["sessions", id]) => json!(w.get_session(id).await?),
        ("DELETE", ["sessions", id]) => {
            w.delete_session(id).await?;
            json!({"ok":true})
        }
        ("POST", ["sessions", id, "open"]) => json!(w.open_session(id).await?),
        ("POST", ["sessions", id, "rename"]) => {
            json!(w.rename_session(id, text(&body, "title")?).await?)
        }
        ("GET", ["sessions", id, "preview"])
            if matches!(
                state.project_file_access,
                ProjectFileAccess::Browser(WebWorkspace::Manage, ..)
            ) =>
        {
            let Some(snapshot) = w.saved_preview(id).await? else {
                return Ok(StatusCode::NO_CONTENT.into_response());
            };
            snapshot
        }
        ("POST", ["sessions", id, "metadata"])
            if matches!(
                state.project_file_access,
                ProjectFileAccess::Browser(WebWorkspace::Manage, ..)
            ) =>
        {
            if body.as_object().is_none_or(|fields| {
                fields
                    .keys()
                    .any(|key| !matches!(key.as_str(), "archived" | "pinned" | "tags"))
            }) {
                return Err(ApiError(
                    StatusCode::BAD_REQUEST,
                    "invalid_session_metadata".into(),
                ));
            }
            json!(w.update_session_preferences(id, typed_body(&body)?).await?)
        }
        ("POST", ["sessions", id, "metadata"]) => json!(
            w.session_preferences(id, body["archived"].as_bool(), body["pinned"].as_bool())
                .await?
        ),
        ("POST", ["sessions", id, "fork"]) => json!(
            w.fork_session(id, optional(&body, "entryId"), optional(&body, "title"))
                .await?
        ),
        ("POST", ["sessions", id, "clone"]) => {
            json!(w.clone_session(id, optional(&body, "title")).await?)
        }
        ("GET", ["sessions", id, "observer", "snapshot"] | ["sessions", id, "snapshot"])
            if state.security.is_control()
                && (parts.len() == 4
                    || query
                        .get("includeLive")
                        .is_some_and(|value| value == "true")) =>
        {
            let limit = query
                .get("limit")
                .map(|limit| limit.parse::<usize>())
                .transpose()
                .map_err(|_| ApiError(StatusCode::BAD_REQUEST, "invalid limit".into()))?;
            let snapshot = w.observer_snapshot(id, limit).await?;
            let mut value = json!(snapshot);
            if matches!(
                state.project_file_access,
                ProjectFileAccess::Browser(WebWorkspace::Manage, ..)
            ) {
                let mut commands = w.live_commands(id, snapshot.event_epoch.as_deref()).await?;
                commands.retain(|cmd| browser::command_allowed(cmd));
                value["supportedCommands"] = json!(commands);
            }
            value
        }
        ("GET", ["sessions", id, "snapshot"]) => json!(if let Some(limit) = query.get("limit") {
            w.snapshot_with_limit(
                id,
                limit
                    .parse()
                    .map_err(|_| ApiError(StatusCode::BAD_REQUEST, "invalid limit".into()))?,
            )
            .await?
        } else {
            w.snapshot(id).await?
        }),
        ("POST", ["sessions", id, "observer", "prompt"]) if state.security.is_control() => {
            #[derive(serde::Deserialize)]
            #[serde(deny_unknown_fields)]
            struct DesktopPrompt {
                message: String,
            }
            let request: DesktopPrompt = typed_body(&body)?;
            json!(w.prompt_live_session(id, &request.message).await?)
        }
        ("POST", ["sessions", id, "commands"]) => {
            if matches!(state.project_file_access, ProjectFileAccess::Browser(..))
                && (!browser::command_allowed(text(&body, "type")?)
                    || ["clientProfile", "clientProfileToken", "rememberDefault"]
                        .iter()
                        .any(|key| body.get(*key).is_some()))
            {
                return Err(ApiError(
                    StatusCode::FORBIDDEN,
                    "unsupported workspace command".into(),
                ));
            }
            session_operations::perform(
                w,
                id,
                work_node_api::api::realtime::RealtimeOperationKind::SessionCommand,
                &body,
            )
            .await?
        }
        ("POST", ["auth", "refresh"]) => w.refresh_auth(text(&body, "provider")?).await?,
        _ => {
            return Err(ApiError(
                StatusCode::NOT_FOUND,
                "unknown API endpoint".into(),
            ));
        }
    };
    let mut response = Json(value).into_response();
    if matches!(
        (method.as_str(), parts.as_slice()),
        (
            "GET",
            ["sessions"]
                | ["projects", _, "files" | "search"]
                | [
                    "projects",
                    _,
                    "git",
                    "diff" | "status" | "file-history" | "file-diff"
                ]
                | ["providers", "available" | "install-extension"]
        ) | (_, ["sessions", _, "configuration" | "access" | "dialogs"])
            | (
                "POST",
                ["providers", "subscription", _] | ["usage", "query" | "entries"]
            )
    ) {
        response
            .headers_mut()
            .insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
    }
    Ok(response)
}
async fn assets(State(state): State<Arc<ServerState>>, method: Method, uri: Uri) -> Response {
    if method != Method::GET && method != Method::HEAD {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    let Some(root) = &state.assets else {
        return StatusCode::NOT_FOUND.into_response();
    };

    let path = uri.path().trim_start_matches('/');
    if path
        .split('/')
        .any(|p| p == ".." || p.contains([char::from(92), ':', '%']))
    {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let selected = if path.is_empty() {
        root.join("index.html")
    } else {
        root.join(path)
    };
    let selected = if selected.is_file() {
        selected
    } else if !path.contains('.') {
        root.join("index.html")
    } else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Ok(file) = selected.canonicalize() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !file.starts_with(root) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let mime = match file.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript",
        "css" => "text/css",
        "wasm" => "application/wasm",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        _ => "application/octet-stream",
    };
    let is_entry = file
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name == "index.html");
    let cache_control = if is_entry || path == "build.json" {
        "no-cache, must-revalidate"
    } else if path.starts_with("releases/") {
        // Release assets are content-addressed by the Web build and can remain
        // cached across restarts and deployments.
        "public, max-age=31536000, immutable"
    } else {
        // Compatibility copies at the bundle root retain a short TTL because
        // their names are stable and may be replaced by an older deployment.
        "public, max-age=300, must-revalidate"
    };
    match tokio::fs::read(file).await {
        Ok(bytes) => (
            [
                (header::CACHE_CONTROL, cache_control),
                (header::CONTENT_TYPE, mime),
                (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            ],
            if method == Method::HEAD {
                vec![]
            } else {
                bytes
            },
        )
            .into_response(),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}
