//! Read-only SSE on the private control router.
use crate::{ServerState, executor, security};
use axum::{
    extract::{Extension, Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{
        IntoResponse, Response, Sse,
        sse::{Event, KeepAlive},
    },
};
use futures_util::StreamExt;
use serde::Deserialize;
use std::{convert::Infallible, sync::Arc};
use work_node_api::api::realtime::RealtimeErrorCode;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct EventQuery {
    event_epoch: Option<String>,
    after: Option<u64>,
}

pub(super) async fn get(
    State(state): State<Arc<ServerState>>,
    Extension(auth): Extension<security::AuthLease>,
    Path(session_id): Path<String>,
    Query(query): Query<EventQuery>,
    headers: HeaderMap,
) -> Response {
    // A reconnect cursor takes precedence over the original URL. An unusable
    // header falls back to the URL cursor, as in the native SSE adapter.
    let after = headers
        .get("last-event-id")
        .and_then(|header| header.to_str().ok())
        .and_then(|id| id.parse::<u64>().ok())
        .or(query.after);
    let action = executor::RealtimeAction::Observe {
        session_id,
        after,
        epoch: query.event_epoch,
    };
    let events = match executor::request(state.clone(), auth.clone(), action).await {
        Ok(executor::RealtimeReply::Subscribed(events)) => events,
        Ok(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
        Err(error) => {
            return match error.code {
                RealtimeErrorCode::AccessDenied => security::lease_failure(&state, &auth),
                RealtimeErrorCode::InvalidInput => StatusCode::BAD_REQUEST.into_response(),
                RealtimeErrorCode::NotFound => StatusCode::NOT_FOUND.into_response(),
                RealtimeErrorCode::LimitExceeded => StatusCode::TOO_MANY_REQUESTS.into_response(),
                _ => StatusCode::SERVICE_UNAVAILABLE.into_response(),
            };
        }
    };
    let events = events
        .take_until(async move { auth.invalidated(&state.sharing, &state.shutdown).await })
        .scan((), |(), item| {
            futures_util::future::ready(item.ok().map(|event| {
                // Arbitrary native payloads stay intact, including when their type
                // cannot be used as a single SSE field.
                let event_type = if event.event_type.contains(['\r', '\n', '\0']) {
                    "unknown"
                } else {
                    &event.event_type
                };
                let mut frame = Event::default()
                    .event(event_type)
                    .data(event.data.to_string());
                if let Some(seq) = event.seq {
                    frame = frame.id(seq.to_string());
                }
                Ok::<_, Infallible>(frame)
            }))
        });
    Sse::new(events)
        .keep_alive(KeepAlive::default())
        .into_response()
}
