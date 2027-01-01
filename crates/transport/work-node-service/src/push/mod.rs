//! Opt-in App TLS notifications. Each registration belongs to exactly one login lease.
mod events;
mod relay;

use crate::{ServerState, access::AuthLease, scope::Policy};
use axum::{
    Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, Extension, State},
    http::StatusCode,
    routing::post,
};
use futures_util::StreamExt;
pub(super) use relay::Relay;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::oneshot;

// One observer per App login. Bound aggregate inventory and outbound TLS work.
const MAX_DEVICES: usize = 16;
const MAX_BODY: usize = 32 * 1024;
const MAX_MUTED: usize = 256;
const MAX_PROJECT_ID: usize = 256;
const BASELINE_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Provider {
    Apns,
    Fcm,
}

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Completed,
    Failed,
    Approval,
    Question,
}

#[derive(Clone, Copy, Deserialize, Serialize, Default)]
enum Language {
    #[default]
    #[serde(rename = "en")]
    English,
    #[serde(rename = "zh-CN")]
    Chinese,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Registration {
    provider: Provider,
    token: String,
    kinds: Vec<Kind>,
    #[serde(default)]
    muted_project_ids: Vec<String>,
    #[serde(default)]
    language: Language,
    #[serde(default)]
    sound: bool,
}

impl Registration {
    fn valid(&self) -> bool {
        // Bound opaque vendor formats without assuming a fixed APNs token length.
        let token = &self.token;
        let valid_token = match self.provider {
            Provider::Apns => {
                (32..=512).contains(&token.len())
                    && token.len() % 2 == 0
                    && token
                        .bytes()
                        .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            }
            Provider::Fcm => {
                (32..=4096).contains(&token.len())
                    && token
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"-_:.".contains(&b))
            }
        };
        valid_token
            && (1..=4).contains(&self.kinds.len())
            && self
                .kinds
                .iter()
                .enumerate()
                .all(|(i, k)| !self.kinds[..i].contains(k))
            && self.muted_project_ids.len() <= MAX_MUTED
            && self.muted_project_ids.iter().all(|id| {
                !id.trim().is_empty()
                    && id.len() <= MAX_PROJECT_ID
                    && !id.chars().any(char::is_control)
            })
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Resolve {
    event_id: String,
}

struct Slot {
    // Each observer only writes its own generation, even if a relay response arrives late.
    targets: Arc<Mutex<events::Targets>>,
    digest: [u8; 32],
    // Dropping this sender cancels only this generation, including pending TLS work.
    cancel: oneshot::Sender<()>,
}

struct Registry {
    relay: Arc<Relay>,
    slots: Mutex<HashMap<String, Slot>>,
}

type Reply = Result<Json<Value>, StatusCode>;

pub(super) fn router(relay: Option<Relay>) -> Router<Arc<ServerState>> {
    let Some(relay) = relay else {
        return Router::new();
    };
    Router::new()
        .route("/api/v1/push/register", post(register))
        .route("/api/v1/push/revoke", post(revoke))
        .route("/api/v1/push/resolve", post(resolve))
        .layer(DefaultBodyLimit::max(MAX_BODY))
        .layer(Extension(Arc::new(Registry {
            relay: Arc::new(relay),
            slots: Mutex::default(),
        })))
}

fn owner(state: &ServerState, auth: &AuthLease) -> bool {
    !auth.invited()
        && !Policy::new(state, Some(auth)).limited()
        && auth.is_valid(&state.sharing)
        && !*state.shutdown.borrow()
}

impl Registry {
    fn lookup(&self, auth: &AuthLease, event_id: &str) -> Result<Arc<events::Target>, StatusCode> {
        let slots = self
            .slots
            .lock()
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        let slot = slots
            .get(auth.principal())
            .filter(|s| !s.cancel.is_closed())
            .ok_or(StatusCode::NOT_FOUND)?;
        slot.targets
            .lock()
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
            .lookup(event_id)
            .ok_or(StatusCode::NOT_FOUND)
    }
}

async fn resolve(
    State(state): State<Arc<ServerState>>,
    Extension(auth): Extension<AuthLease>,
    Extension(registry): Extension<Arc<Registry>>,
    body: Bytes,
) -> Reply {
    if !owner(&state, &auth) {
        return Err(StatusCode::FORBIDDEN);
    }
    // Serde also accepts a positional array for a struct. Require a JSON object.
    if !body.trim_ascii_start().starts_with(b"{") {
        return Err(StatusCode::BAD_REQUEST);
    }
    let Resolve { event_id } =
        serde_json::from_slice(&body).map_err(|_| StatusCode::BAD_REQUEST)?;
    // random_secret encodes 32 random bytes in lowercase hexadecimal.
    if event_id.len() != 64
        || !event_id
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    let target = registry.lookup(&auth, &event_id)?;
    let row = state
        .workspace
        .get_session(&target.session_id)
        .await
        .map_err(|_| StatusCode::NOT_FOUND)?;
    if row.archived
        || row.session_id != target.session_id
        || row.project_id.as_ref() != Some(&target.project_id)
        || !Policy::new(&state, Some(&auth)).session(&row)
    {
        return Err(StatusCode::NOT_FOUND);
    }
    // Recheck the exact delivery, registration and lease after the asynchronous read.
    state
        .security
        .while_authorized(&auth, &state.sharing, || {
            if *state.shutdown.borrow()
                || !Arc::ptr_eq(&registry.lookup(&auth, &event_id)?, &target)
            {
                return Err(StatusCode::NOT_FOUND);
            }
            Ok(Json(
                json!({"projectId":target.project_id,"sessionId":target.session_id}),
            ))
        })
        .await
        .ok_or(StatusCode::NOT_FOUND)?
}

async fn revoke(
    State(state): State<Arc<ServerState>>,
    Extension(auth): Extension<AuthLease>,
    Extension(registry): Extension<Arc<Registry>>,
    body: Bytes,
) -> Reply {
    if !owner(&state, &auth) {
        return Err(StatusCode::FORBIDDEN);
    }
    if !serde_json::from_slice::<Value>(&body).is_ok_and(|value| value == json!({})) {
        return Err(StatusCode::BAD_REQUEST);
    }
    state
        .security
        .while_authorized(&auth, &state.sharing, || {
            registry
                .slots
                .lock()
                .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
                .remove(auth.principal());
            Ok(Json(json!({"ok":true})))
        })
        .await
        .ok_or(StatusCode::FORBIDDEN)?
}

async fn register(
    State(state): State<Arc<ServerState>>,
    Extension(auth): Extension<AuthLease>,
    Extension(registry): Extension<Arc<Registry>>,
    body: Bytes,
) -> Reply {
    if !owner(&state, &auth) {
        return Err(StatusCode::FORBIDDEN);
    }
    let device: Registration =
        serde_json::from_slice(&body).map_err(|_| StatusCode::BAD_REQUEST)?;
    if !device.valid() {
        return Err(StatusCode::BAD_REQUEST);
    }
    let digest = Sha256::digest(device.token.as_bytes()).into();
    let targets = Arc::new(Mutex::new(events::Targets::default()));
    let (cancel, cancelled) = oneshot::channel();
    state
        .security
        .while_authorized(&auth, &state.sharing, || {
            let mut slots = registry
                .slots
                .lock()
                .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
            slots.retain(|_, slot| !slot.cancel.is_closed());
            let key = auth.principal();
            if slots
                .iter()
                .any(|(other, slot)| other != key && slot.digest == digest)
            {
                return Err(StatusCode::CONFLICT);
            }
            if !slots.contains_key(key) && slots.len() >= MAX_DEVICES {
                return Err(StatusCode::TOO_MANY_REQUESTS);
            }
            slots.insert(
                key.to_owned(),
                Slot {
                    digest,
                    cancel,
                    targets: targets.clone(),
                },
            );
            Ok(())
        })
        .await
        .ok_or(StatusCode::FORBIDDEN)??;
    let (ready, started) = oneshot::channel();
    let relay = registry.relay.clone();
    tokio::spawn(async move {
        tokio::select! {
            biased;
            _ = cancelled => {},
            () = auth.invalidated(&state.sharing,&state.shutdown) => {},
            () = observe(&state, &auth, &device, &relay, &targets, ready) => {},
        }
        // Keep only live leases. A replacement owns a different cancellation channel.
        if let Ok(mut slots) = registry.slots.lock() {
            slots.retain(|_, slot| !slot.cancel.is_closed());
        }
    });
    started.await.map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    Ok(Json(json!({"ok":true})))
}

async fn observe(
    state: &ServerState,
    auth: &AuthLease,
    device: &Registration,
    relay: &Relay,
    targets: &Mutex<events::Targets>,
    ready: oneshot::Sender<()>,
) {
    let mut inventory = state.workspace.inventory_events();
    let mut tracker = events::Tracker::default();
    let initial = async {
        inventory.next().await?.ok()?;
        tracker.refresh(state, auth, device, true).await
    };
    if !matches!(
        tokio::time::timeout(BASELINE_TIMEOUT, initial).await,
        Ok(Some(_))
    ) || ready.send(()).is_err()
    {
        return;
    }
    loop {
        let changes = match tokio::time::timeout(relay.resolve_ttl, inventory.next()).await {
            Ok(Some(Ok(_))) => tracker
                .refresh(state, auth, device, false)
                .await
                .unwrap_or_default(),
            Ok(_) => return,
            // Retire stale entries even when the workspace is idle.
            Err(_) => Vec::new(),
        };
        {
            let Ok(mut cache) = targets.lock() else {
                return;
            };
            cache.retain_current(&tracker);
        }
        for (kind, target) in changes {
            if !owner(state, auth) {
                return;
            }
            let Ok(event_id) = crate::random_secret() else {
                continue;
            };
            match relay.deliver(device, kind, &event_id).await {
                StatusCode::GONE => return,
                StatusCode::NO_CONTENT => {
                    let Ok(mut cache) = targets.lock() else {
                        return;
                    };
                    cache.record(event_id, target, relay.resolve_ttl);
                }
                _ => {}
            }
        }
    }
}
