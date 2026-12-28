//! The private browser listener is a scoped backend, never the desktop control API.
use super::{ApiError, StatusCode};
use axum::{
    Json,
    body::Bytes,
    extract::{Request, State},
    http::header,
    middleware::Next,
    response::{IntoResponse, Response},
};
use std::collections::HashMap;
use work_node_api::api::WebWorkspace;
use work_node_runtime::workspace::{
    LocalWorkspace,
    browser::{ProjectContent, ProjectRead},
};

// Browser-managed sessions may run tools, but cannot edit node credentials,
// register client tools, or perform administrative operations.
pub(super) fn command_allowed(name: &str) -> bool {
    matches!(
        name,
        "get_state"
            | "get_messages"
            | "get_history"
            | "get_stats"
            | "get_queue"
            | "get_session_branch"
            | "get_branch_overview"
            | "get_message_summaries"
            | "get_message_window"
            | "get_available_models"
            | "get_available_thinking_levels"
            | "get_available_tools"
            | "set_model"
            | "set_thinking_level"
            | "set_active_tools"
            | "prompt"
            | "abort"
            | "stop_run"
            | "queue_message"
            | "cancel_queued"
            | "clear_queue"
            | "compact"
            | "resume_pending"
            | "ui_dialog_response"
            | "ping"
    )
}

pub(super) async fn restrict(
    State((access, prompts)): State<(WebWorkspace, bool)>,
    request: Request,
    next: Next,
) -> Response {
    let Some(path) = request.uri().path().strip_prefix("/api/v1/") else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let parts = path.split('/').collect::<Vec<_>>();
    let allowed = match (request.method().as_str(), parts.as_slice()) {
        (
            "GET",
            ["capabilities" | "projects" | "sessions" | "health"]
            | ["sessions", _]
            | ["sessions", _, "events"]
            | [
                "sessions",
                _,
                "observer",
                "snapshot" | "message-summaries" | "message-window",
            ],
        )
        | ("POST", ["sessions", _, "run-timings", "query"]) => true,
        ("POST", ["sessions", _, "observer", "prompt"]) => prompts,
        (
            "GET",
            [
                "projects",
                _,
                "files" | "file" | "image" | "document" | "download" | "related-files",
            ]
            | ["projects", _, "git", "status" | "diff"],
        ) => access != WebWorkspace::Off,
        (
            "POST",
            ["sessions" | "tts"]
            | [
                "sessions",
                _,
                "open" | "rename" | "fork" | "clone" | "metadata" | "commands",
            ]
            | ["projects", _, "upload"]
            | ["sessions", _, "tool-program", "snapshot"]
            | [
                "sessions",
                _,
                "tool-program",
                "children" | "phases" | "body",
                "query",
            ],
        )
        | ("DELETE", ["sessions", _]) => access == WebWorkspace::Manage,
        _ => false,
    };
    if !allowed || path.contains('%') || parts.iter().any(|part| matches!(*part, "" | "." | "..")) {
        return StatusCode::FORBIDDEN.into_response();
    }
    next.run(request).await
}

pub(super) async fn project(
    w: &LocalWorkspace,
    id: &str,
    resource: &str,
    query: &HashMap<String, String>,
    bytes: Bytes,
) -> Result<Response, ApiError> {
    let field = |name: &str| query.get(name).map_or("", String::as_str);
    let read = match resource {
        "upload" => {
            return Ok(Json(
                w.stage_project_upload(id, field("name"), bytes.to_vec())
                    .await?,
            )
            .into_response());
        }
        "files" => ProjectRead::Directory,
        "file" => ProjectRead::Text,
        "image" => ProjectRead::Image,
        "download" => ProjectRead::Download,
        "document" => ProjectRead::Document,
        "related-files" => ProjectRead::Related(field("sessionId")),
        _ => {
            return Err(ApiError(
                StatusCode::NOT_FOUND,
                "unknown project operation".into(),
            ));
        }
    };
    Ok(
        match w
            .read_project_content(id, field("root"), field("path"), read)
            .await?
        {
            ProjectContent::Json(value) => Json(value).into_response(),
            ProjectContent::Binary { media_type, bytes } => (
                [
                    (header::CONTENT_TYPE, media_type),
                    (header::CACHE_CONTROL, "no-store"),
                    (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
                ],
                bytes,
            )
                .into_response(),
        },
    )
}
