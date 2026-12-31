//! Both WebSocket clients expose only reviewed diagnostics from remote peers.
use crate::ClientError;
use work_core::api::realtime::{RealtimeError, RealtimeErrorCode, SessionConflict};

// Session load failures are still stored as strings. Keep normalized codes
// intact when formatting, without changing the display of unrelated API errors.
pub(super) fn api_detail(status: reqwest::StatusCode, message: &str) -> String {
    if status == reqwest::StatusCode::CONFLICT && SessionConflict::from_code(message).is_some() {
        return message.to_owned();
    }
    format!("API returned HTTP {status}: {message}")
}

impl ClientError {
    /// Compatibility for existing untyped session load diagnostics only.
    #[must_use]
    pub fn session_load_needs_reconnect(detail: &str) -> bool {
        let text = detail.to_ascii_lowercase();
        [
            "connection refused",
            "connection reset",
            "http request failed",
            "websocket transport handshake failed",
            "api returned http 401",
            "remembered session is invalid",
        ]
        .iter()
        .any(|term| text.contains(term))
    }

    /// A confirmed session conflict, normalized at the local or remote boundary.
    /// Call only for session operations, since other APIs also use HTTP 409.
    #[must_use]
    pub fn session_conflict(&self) -> Option<SessionConflict> {
        match self {
            #[cfg(all(not(target_arch = "wasm32"), not(target_os = "android")))]
            Self::Local(error) => error.session_conflict(),
            Self::Api { status, message } if *status == reqwest::StatusCode::CONFLICT => {
                Some(SessionConflict::from_message(message))
            }
            _ => None,
        }
    }
}

pub(super) fn remote_error(error: &RealtimeError) -> ClientError {
    if error.code == RealtimeErrorCode::Conflict {
        return ClientError::Api {
            status: reqwest::StatusCode::CONFLICT,
            message: SessionConflict::from_message(&error.message).code().into(),
        };
    }
    realtime_error(error.code)
}

pub(super) fn realtime_error(code: RealtimeErrorCode) -> ClientError {
    let status = match code {
        RealtimeErrorCode::InvalidInput => reqwest::StatusCode::BAD_REQUEST,
        RealtimeErrorCode::AccessDenied => reqwest::StatusCode::FORBIDDEN,
        RealtimeErrorCode::NotFound => reqwest::StatusCode::NOT_FOUND,
        RealtimeErrorCode::Conflict => reqwest::StatusCode::CONFLICT,
        RealtimeErrorCode::LimitExceeded => reqwest::StatusCode::TOO_MANY_REQUESTS,
        RealtimeErrorCode::Unsupported => reqwest::StatusCode::NOT_IMPLEMENTED,
        RealtimeErrorCode::UnsupportedContent => reqwest::StatusCode::UNSUPPORTED_MEDIA_TYPE,
        RealtimeErrorCode::Unavailable => reqwest::StatusCode::SERVICE_UNAVAILABLE,
        _ => reqwest::StatusCode::INTERNAL_SERVER_ERROR,
    };
    ClientError::Api {
        status,
        message: "remote realtime operation failed".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_diagnostics_keep_conflict_codes_separate_from_transport_errors() {
        assert!(ClientError::session_load_needs_reconnect(
            "API returned HTTP 401: expired"
        ));
        let reason = SessionConflict::SavedSelection;
        let error = ClientError::Api {
            status: reqwest::StatusCode::BAD_REQUEST,
            message: reason.code().into(),
        };
        assert_eq!(error.session_conflict(), None);
        assert_eq!(SessionConflict::from_code(&error.to_string()), None);
    }

    #[test]
    fn conflict_details_must_be_known_and_match_the_code() {
        let mut error = RealtimeError {
            code: RealtimeErrorCode::Conflict,
            message: "The name in SKILL.md does not match the requested skill.".into(),
        };
        assert_eq!(
            remote_error(&error).to_string(),
            SessionConflict::SkillName.code()
        );
        assert_eq!(
            remote_error(&error).session_conflict(),
            Some(SessionConflict::SkillName)
        );
        error.message = SessionConflict::SavedModel.code().into();
        assert_eq!(
            remote_error(&error).session_conflict(),
            Some(SessionConflict::SavedModel)
        );
        error.code = RealtimeErrorCode::Internal;
        assert_eq!(remote_error(&error).session_conflict(), None);
        assert!(!remote_error(&error).to_string().contains("SKILL.md"));
        error.code = RealtimeErrorCode::Conflict;
        error.message = "secret /private/token".into();
        let ClientError::Api { status, message } = remote_error(&error) else {
            panic!()
        };
        assert_eq!(status, reqwest::StatusCode::CONFLICT);
        assert_eq!(message, SessionConflict::Other.code());
    }
}
