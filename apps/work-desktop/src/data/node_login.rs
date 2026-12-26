//! Credentials passed only between the remote transport and the OS vault.
use super::{InvitationBridge, NodeAuthorization, NodeOpenError};
use ring::{
    rand::SystemRandom,
    signature::{Ed25519KeyPair, KeyPair},
};
use serde::{Deserialize, Serialize};
use work_client::{AuthState, PinnedSession, WorkClient};
use work_host::node_client::{self, Connection};
use work_viewmodel::connection::sync_read;
use zeroize::Zeroizing;

pub(crate) enum Login {
    Plain,
    Code(NodeAuthorization),
    Resume(Grant),
}

#[derive(Serialize, Deserialize)]
pub(crate) enum Grant {
    // Passwords already have their own address- and identity-scoped keyring entry.
    SavedPassword,
    Session(PinnedSession),
    Device {
        pin: String,
        bridge: Option<InvitationBridge>,
        key: Vec<u8>,
    },
}

impl Drop for Grant {
    fn drop(&mut self) {
        use zeroize::Zeroize;
        if let Self::Device { key, .. } = self {
            key.zeroize();
        }
    }
}

pub(super) struct Authorized {
    pub client: WorkClient,
    pub connection: Connection,
    pub auth: AuthState,
    pub pin: Option<String>,
    pub grant: Option<Grant>,
}

async fn route(
    origin: &str,
    pin: Option<&str>,
    bridge: Option<&InvitationBridge>,
) -> Result<(WorkClient, Connection), NodeOpenError> {
    if let Some(bridge) = bridge {
        let client =
            WorkClient::new_with_certificate_pin(origin, pin.ok_or(NodeOpenError::ResumeFailed)?)
                .map_err(|_| NodeOpenError::ResumeFailed)?;
        Ok(node_client::connect_invitation(client, origin, bridge).await?)
    } else {
        Ok(node_client::connect(origin, pin).await?)
    }
}

fn device_key(bytes: &[u8]) -> Result<(Ed25519KeyPair, [u8; 32]), NodeOpenError> {
    let key = Ed25519KeyPair::from_pkcs8(bytes).map_err(|_| NodeOpenError::ResumeFailed)?;
    let public = key
        .public_key()
        .as_ref()
        .try_into()
        .map_err(|_| NodeOpenError::ResumeFailed)?;
    Ok((key, public))
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

pub(super) async fn authorize(
    origin: &str,
    code: NodeAuthorization,
) -> Result<Authorized, NodeOpenError> {
    let denied = || NodeOpenError::AuthorizationFailed;
    if code.expired() {
        return Err(denied());
    }
    let pin = code.certificate_pin.clone();
    let (mut client, mut connection) =
        route(origin, pin.as_deref(), code.invitation.as_ref()).await?;
    if sync_read(|| client.qr_authorization_node())
        .await
        .ok()
        .flatten()
        .as_deref()
        != Some(&code.node_id)
        || code.expired()
    {
        return Err(denied());
    }
    let (auth, grant) = if code.invitation.is_some() || (code.pairing && code.remember) {
        let document =
            Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).map_err(|_| denied())?;
        let bytes = Zeroizing::new(document.as_ref().to_vec());
        let (_, public) = device_key(&bytes)?;
        let (auth, bridge) = if let Some(temporary) = &code.invitation {
            let stable = client
                .redeem_device_invitation(&code.ticket, &public)
                .await
                .map_err(|_| denied())?;
            if stable.channel == temporary.channel {
                return Err(denied());
            }
            (client, connection) = node_client::connect_invitation(client, origin, &stable).await?;
            let auth = client.auth().await.map_err(|_| denied())?;
            (auth, Some(stable))
        } else {
            let auth = client
                .pair_desktop(&code.ticket, &public)
                .await
                .map_err(|_| denied())?;
            (auth, code.bridge)
        };
        let pin = pin.clone().ok_or_else(denied)?;
        (
            auth,
            code.remember.then(|| Grant::Device {
                pin,
                bridge,
                key: bytes.to_vec(),
            }),
        )
    } else {
        let auth = client
            .redeem_qr_authorization(&code.ticket)
            .await
            .map_err(|_| denied())?;
        let grant = if code.remember {
            client.pinned_session(now()).map(Grant::Session)
        } else {
            None
        };
        (auth, grant)
    };
    if !auth.authenticated {
        return Err(denied());
    }
    Ok(Authorized {
        client,
        connection,
        auth,
        pin,
        grant,
    })
}

pub(super) async fn resume(
    origin: &str,
    node: &str,
    grant: &Grant,
) -> Result<Authorized, NodeOpenError> {
    let (pin, bridge) = match grant {
        Grant::Session(session) => (session.pin(), None),
        Grant::Device { pin, bridge, .. } => (pin.as_str(), bridge.as_ref()),
        Grant::SavedPassword => return Err(NodeOpenError::ResumeFailed),
    };
    let (client, connection) = route(origin, Some(pin), bridge).await?;
    let auth = match grant {
        Grant::Session(saved) => client.resume_pinned_session(saved, node, now()).await,
        Grant::Device { key, .. } => {
            let (key, public) = device_key(key)?;
            client
                .renew_desktop(node, &public, |message| key.sign(message).as_ref().to_vec())
                .await
        }
        Grant::SavedPassword => return Err(NodeOpenError::ResumeFailed),
    }
    .map_err(|_| NodeOpenError::ResumeFailed)?;
    Ok(Authorized {
        client,
        connection,
        auth,
        pin: Some(pin.to_owned()),
        grant: None,
    })
}
