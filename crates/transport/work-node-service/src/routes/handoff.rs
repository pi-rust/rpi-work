//! Only private desktop control and registered App TLS owner devices participate.
use super::{ApiError, ProjectFileAccess, ServerState, langfuse_error};
use axum::{
    Json,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use std::sync::Arc;
use work_http_runtime::AuthLease;
use work_node_api::api::HANDOFF_REQUEST_BYTES;
use work_node_runtime::workspace::handoff::HandoffPeer;

pub(super) fn allowed(state: &ServerState, auth: Option<&AuthLease>) -> bool {
    !crate::scope::Policy::new(state, auth).limited()
        && auth.is_some_and(|lease| {
            (state.security.is_control()
                && matches!(state.project_file_access, ProjectFileAccess::Local))
                || (state.mobile_project_creation.is_some() && lease.paired_owner())
        })
}
fn peer(state: &Arc<crate::access::AccessState>, lease: AuthLease) -> HandoffPeer {
    let weak = Arc::downgrade(state);
    HandoffPeer::new(lease.principal().to_owned(), move || {
        weak.upgrade()
            .is_some_and(|state| !*state.shutdown.borrow() && lease.is_valid(&state.sharing))
    })
}
/// Only full realtime subscriptions enter here. SSE, push and child observers
/// never register. Neither device identity nor access comes from the wire ID.
pub(crate) fn subscription(
    state: &ServerState,
    auth: &AuthLease,
    session: &str,
    id: &str,
    slot: std::sync::Weak<()>,
    source: work_node_runtime::workspace::WorkspaceEventStream,
) -> work_node_runtime::workspace::WorkspaceEventStream {
    if !allowed(state, Some(auth)) {
        return source;
    }
    let phone = if state.mobile_project_creation.is_some() {
        Some(auth.principal().to_owned())
    } else if id
        .strip_prefix(work_node_api::api::DESKTOP_VIEW_SUBSCRIPTION)
        .is_some_and(|suffix| suffix.starts_with('-'))
    {
        None
    } else {
        return source;
    };
    let valid = auth.subscription_validity(&state.sharing);
    let shutdown = state.shutdown.clone();
    state.workspace.handoff_stream(
        session.to_owned(),
        phone,
        move || slot.strong_count() > 0 && !*shutdown.borrow() && valid(),
        source,
    )
}

pub(crate) fn install(state: &ServerState) {
    let weak = Arc::downgrade(&state.access);
    state.workspace.set_handoff_owners(move || {
        let Some(access) = weak.upgrade() else {
            return Vec::new();
        };
        if *access.shutdown.borrow()
            || access.sharing.scope() != crate::CollaborationScope::default()
        {
            return Vec::new();
        }
        access
            .security
            .paired_owners(&access.sharing)
            .into_iter()
            .map(|lease| peer(&access, lease))
            .collect()
    });
}
pub(super) async fn exchange(
    state: &ServerState,
    auth: Option<&AuthLease>,
    bytes: &[u8],
) -> Result<Response, ApiError> {
    let denied = || ApiError(StatusCode::FORBIDDEN, "handoff.denied".into());
    let lease = auth.filter(|_| allowed(state, auth)).ok_or_else(denied)?;
    if bytes.len() > HANDOFF_REQUEST_BYTES {
        return Err(ApiError(
            StatusCode::PAYLOAD_TOO_LARGE,
            "handoff.limit".into(),
        ));
    }
    let request = serde_json::from_slice(bytes)
        .map_err(|_| ApiError(StatusCode::BAD_REQUEST, "handoff.invalid".into()))?;
    let mobile = state
        .mobile_project_creation
        .is_some()
        .then(|| peer(&state.access, lease.clone()));
    let checked = state
        .workspace
        .prepare_handoff(request, mobile)
        .await
        .map_err(langfuse_error)?;
    let result = state
        .security
        .while_authorized(lease, &state.sharing, || {
            if *state.shutdown.borrow() {
                return Err(work_node_api::api::NodeError::new(
                    work_node_api::api::NodeErrorKind::AccessDenied,
                    "handoff.denied",
                ));
            }
            checked.commit()
        })
        .await
        .ok_or_else(denied)?
        .map_err(langfuse_error)?;
    Ok(([(header::CACHE_CONTROL, "no-store")], Json(result)).into_response())
}
