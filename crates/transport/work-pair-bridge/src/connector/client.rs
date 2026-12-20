use super::{Endpoint, Outcome, SETUP, STREAMS, forward_stream, valid_key};
use std::{
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
    sync::Arc,
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    task::{JoinHandle, JoinSet},
    time::timeout,
};
use tokio_tungstenite::tungstenite::Message;

struct Route {
    host: String,
    port: u16,
    endpoint: Endpoint,
    channel: String,
    token: String,
}

/// An authenticated loopback SOCKS listener for one pinned node destination.
/// Forwarding preserves the original TLS connection and never sees App traffic in plaintext.
pub struct ClientTunnel {
    port: u16,
    token: String,
    worker: JoinHandle<()>,
}

impl ClientTunnel {
    pub async fn start(host: &str, port: u16, url: &str, channel: &str) -> Result<Self, String> {
        if !valid_key(channel) || port == 0 {
            return Err("invalid client bridge route".into());
        }
        let mut endpoint = Endpoint::new(url)?;
        endpoint.authorization = crate::access::bridge_authorization(url);
        let token = format!(
            "{:032x}{:032x}",
            rand::random::<u128>(),
            rand::random::<u128>()
        );
        let route = Arc::new(Route {
            host: host.to_owned(),
            port,
            endpoint,
            channel: channel.to_owned(),
            token: token.clone(),
        });
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .map_err(|_| "cannot bind client bridge")?;
        let port = listener
            .local_addr()
            .map_err(|_| "cannot read client bridge address")?
            .port();
        let worker = tokio::spawn(accept(listener, route));
        Ok(Self {
            port,
            token,
            worker,
        })
    }

    pub fn proxy(&self) -> (u16, &str) {
        (self.port, &self.token)
    }
}

impl Drop for ClientTunnel {
    fn drop(&mut self) {
        self.worker.abort();
    }
}

async fn accept(listener: TcpListener, route: Arc<Route>) {
    let mut streams = JoinSet::new();
    loop {
        tokio::select! {
            result = listener.accept(), if streams.len() < STREAMS => {
                let Ok((socket, _)) = result else { return };
                streams.spawn(connect(socket, route.clone()));
            }
            _ = streams.join_next(), if !streams.is_empty() => {}
        }
    }
}

async fn connect(mut socket: TcpStream, route: Arc<Route>) -> Outcome {
    timeout(SETUP, authenticate(&mut socket, &route))
        .await
        .map_err(|_| ())??;
    if let Ok(Ok(mut direct)) = timeout(
        Duration::from_secs(2),
        TcpStream::connect((route.host.as_str(), route.port)),
    )
    .await
    {
        reply(&mut socket, 0).await?;
        return tokio::io::copy_bidirectional(&mut socket, &mut direct)
            .await
            .map(|_| ())
            .map_err(|_| ());
    }
    let peer = timeout(SETUP, async {
        let mut peer = route.endpoint.connect().await?;
        peer.send(Message::text(format!("join {}", route.channel)))
            .await?;
        if peer.receive().await? != Message::text("ready") {
            return Err(());
        }
        Ok(peer)
    })
    .await;
    let Ok(Ok(mut peer)) = peer else {
        return reply(&mut socket, 4).await;
    };
    reply(&mut socket, 0).await?;
    forward_stream(&mut peer, &mut socket).await
}

async fn reply(socket: &mut TcpStream, status: u8) -> Outcome {
    socket
        .write_all(&[5, status, 0, 1, 0, 0, 0, 0, 0, 0])
        .await
        .map_err(|_| ())
}

async fn authenticate(socket: &mut TcpStream, route: &Route) -> Outcome {
    if socket.read_u8().await.map_err(|_| ())? != 5 || !read_bytes(socket).await?.contains(&2) {
        return Err(());
    }
    socket.write_all(&[5, 2]).await.map_err(|_| ())?;
    if socket.read_u8().await.map_err(|_| ())? != 1
        || read_bytes(socket).await? != b"work"
        || read_bytes(socket).await? != route.token.as_bytes()
    {
        return Err(());
    }
    socket.write_all(&[1, 0]).await.map_err(|_| ())?;
    let mut header = [0; 4];
    socket.read_exact(&mut header).await.map_err(|_| ())?;
    let host = match header {
        [5, 1, 0, 1] => {
            IpAddr::V4(Ipv4Addr::from(socket.read_u32().await.map_err(|_| ())?)).to_string()
        }
        [5, 1, 0, 4] => {
            IpAddr::V6(Ipv6Addr::from(socket.read_u128().await.map_err(|_| ())?)).to_string()
        }
        [5, 1, 0, 3] => String::from_utf8(read_bytes(socket).await?).map_err(|_| ())?,
        _ => return Err(()),
    };
    let port = socket.read_u16().await.map_err(|_| ())?;
    if !host.eq_ignore_ascii_case(&route.host) || port != route.port {
        reply(socket, 2).await?;
        return Err(());
    }
    Ok(())
}

async fn read_bytes(socket: &mut TcpStream) -> Outcome<Vec<u8>> {
    let mut bytes = vec![0; usize::from(socket.read_u8().await.map_err(|_| ())?)];
    socket.read_exact(&mut bytes).await.map_err(|_| ())?;
    Ok(bytes)
}
