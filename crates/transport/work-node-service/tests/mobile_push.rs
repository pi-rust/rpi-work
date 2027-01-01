//! Isolate push environment overrides in a child test process. Only loopback is used.
#[path = "../../../../tests/support/legacy_fixture.rs"]
mod legacy_fixture;
use reqwest::{Client, StatusCode};
use rustls::pki_types::PrivatePkcs8KeyDer;
use serde_json::{Value, json};
use std::{fs, sync::Arc, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
    time::timeout,
};
use work_node_runtime::workspace::LocalWorkspace;
use work_node_service::{
    CollaborationScope, HttpServer, MobileTlsIdentity, ServerConfig, SharingControl,
};

const CHILD: &str = "WORK_TEST_PUSH_CHILD";
const REGISTER: &str = "/api/v1/push/register";
const RESOLVE: &str = "/api/v1/push/resolve";
const TTL_SECONDS: u64 = 2;
const CASES: [&str; 6] = ["refused", "expire", "replace", "archive", "revoke", "scope"];
const REVOKE: &str = "/api/v1/push/revoke";

#[tokio::test]
async fn mobile_push() {
    if std::env::var_os(CHILD).is_some() {
        exercise().await;
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let ca = root.path().join("relay.der");
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let cert = rcgen::generate_simple_self_signed(vec!["127.0.0.1".into()]).unwrap();
    fs::write(&ca, cert.cert.der()).unwrap();
    let config = rustls::ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_protocol_versions(&[&rustls::version::TLS13])
    .unwrap()
    .with_no_client_auth()
    .with_single_cert(
        vec![cert.cert.der().clone()],
        PrivatePkcs8KeyDer::from(cert.key_pair.serialize_der()).into(),
    )
    .unwrap();
    let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(config));
    let events = root.path().to_owned();
    let child = tokio::task::spawn_blocking(move || {
        std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "mobile_push", "--nocapture"])
            .env(CHILD, events)
            .env("RPI_WORK_PUSH_RESOLVE_TTL_SECONDS", TTL_SECONDS.to_string())
            .env("RPI_WORK_PUSH_ORIGIN", format!("https://{address}"))
            .env("RPI_WORK_PUSH_CA_DER", ca)
            .env("RPI_WORK_PUSH_SECRET", "f".repeat(64))
            .status()
            .unwrap()
    });
    for case in CASES {
        let (stream, _) = timeout(Duration::from_secs(8), listener.accept())
            .await
            .expect("no notification at mock relay")
            .unwrap();
        let mut tls = BufReader::new(acceptor.accept(stream).await.unwrap());
        let mut lines = Vec::new();
        loop {
            let mut line = String::new();
            assert!(tls.read_line(&mut line).await.unwrap() > 0);
            if line == "\r\n" {
                break;
            }
            lines.push(line.trim().to_owned());
        }
        assert_eq!(lines[0], "POST /v1/push HTTP/1.1");
        assert!(lines.contains(&format!("Authorization: Bearer {}", "f".repeat(64))));
        let len = lines
            .iter()
            .find_map(|s| s.strip_prefix("Content-Length: "))
            .unwrap()
            .parse()
            .unwrap();
        let mut body = vec![0; len];
        tls.read_exact(&mut body).await.unwrap();
        let packet: Value = serde_json::from_slice(&body).unwrap();
        let event_id = packet["eventId"].as_str().unwrap();
        assert_eq!(event_id.len(), 64);
        assert!(
            event_id
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        );
        assert_eq!(
            packet,
            json!({"provider":"fcm","token":"a".repeat(64),"kind":"completed","eventId":packet["eventId"],"language":"en","sound":false})
        );
        let status = if case == "refused" {
            "503 Service Unavailable"
        } else {
            "204 No Content"
        };
        tls.write_all(format!("HTTP/1.1 {status}\r\nConnection: close\r\n\r\n").as_bytes())
            .await
            .unwrap();
        fs::write(root.path().join(case), event_id).unwrap();
    }
    assert!(child.await.unwrap().success());
    assert!(
        timeout(Duration::from_millis(100), listener.accept())
            .await
            .is_err()
    );
}

async fn login(client: &Client, server: &HttpServer, origin: &str) -> String {
    let ticket = server.issue_qr_authorization().unwrap();
    let response = client
        .post(format!("{origin}/api/v1/auth/qr/redeem"))
        .header("x-rpi-web", "1")
        .json(&json!({"ticket":ticket.ticket}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    response.headers()["set-cookie"]
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned()
}

async fn event(case: &str) -> Value {
    let path = std::path::PathBuf::from(std::env::var_os(CHILD).unwrap()).join(case);
    timeout(Duration::from_secs(5), async {
        loop {
            if let Ok(id) = fs::read_to_string(&path) {
                if id.len() == 64 {
                    return json!({"eventId":id});
                }
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("missing relay event")
}

#[expect(
    clippy::too_many_lines,
    reason = "One isolated login, registration, delivery and revocation lifecycle"
)]
async fn exercise() {
    assert!(
        std::env::var("RPI_WORK_PUSH_ORIGIN")
            .unwrap()
            .starts_with("https://127.0.0.1:")
    );
    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("data");
    let workspace = Arc::new(
        LocalWorkspace::with_session_dir(
            env!("CARGO_BIN_EXE_work-server-rpc-fixture").into(),
            data.clone(),
            Some(root.path().join("sessions")),
        )
        .unwrap(),
    );
    let project = workspace.create_project("mock", None, false).await.unwrap();
    // Include the native idle proof required by the archive operation.
    fs::write(
        std::path::Path::new(&project.path).join("test-session-deletion"),
        [],
    )
    .unwrap();
    for case in CASES {
        legacy_fixture::seed_legacy(&data, &project.id, case);
    }
    for case in CASES {
        workspace.open_session(case).await.unwrap();
    }
    let identity = MobileTlsIdentity::load_or_create(&data).unwrap();
    let stored: Value =
        serde_json::from_slice(&fs::read(data.join("mobile-tls-identity.json")).unwrap()).unwrap();
    let der: Vec<u8> = serde_json::from_value(stored["certificate_der"].clone()).unwrap();
    let client = Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(4))
        .tls_built_in_root_certs(false)
        .add_root_certificate(reqwest::Certificate::from_der(&der).unwrap())
        .build()
        .unwrap();
    let config = ServerConfig {
        bind: "127.0.0.1:0".parse().unwrap(),
        password: "isolated-mobile-test".into(),
        allowed_hosts: vec![],
        node_id: "push-test".into(),
        assets: None,
        web_proxy: false,
        allow_sharing: true,
    };
    let sharing = SharingControl::new(true);
    let mut server =
        HttpServer::start_mobile_tls(workspace.clone(), config, None, sharing.clone(), identity)
            .unwrap();
    let origin = format!("https://{}", server.address());
    let first = login(&client, &server, &origin).await;
    let second = login(&client, &server, &origin).await;
    let post = |path: &str, cookie: &str, body: Value| {
        client
            .post(format!("{origin}{path}"))
            .header("x-rpi-web", "1")
            .header("cookie", cookie)
            .json(&body)
            .send()
    };
    let device = json!({"provider":"fcm","token":"a".repeat(64),"kinds":["completed"]});
    assert_eq!(
        post(REGISTER, "", device.clone()).await.unwrap().status(),
        401
    );
    assert_eq!(
        post(REGISTER, &first, device.clone())
            .await
            .unwrap()
            .status(),
        200
    );
    assert_eq!(
        post(REGISTER, &second, device.clone())
            .await
            .unwrap()
            .status(),
        409
    );
    assert_eq!(
        post(REVOKE, &second, json!({})).await.unwrap().status(),
        200
    );
    let muted = json!({"provider":"fcm","token":"b".repeat(64),"kinds":["completed"],"mutedProjectIds":[project.id]});
    assert_eq!(post(REGISTER, &second, muted).await.unwrap().status(), 200);
    for invalid in [
        json!({}),
        json!(["a".repeat(64)]),
        json!({"eventId":"a".repeat(63)}),
        json!({"eventId":"A".repeat(64)}),
        json!({"eventId":"a".repeat(64), "sessionId":"s"}),
    ] {
        assert_eq!(post(RESOLVE, &first, invalid).await.unwrap().status(), 400);
    }
    let notify = async |session: &str| {
        workspace
            .prompt(session, "synthetic message")
            .await
            .unwrap();
        let body = event(session).await;
        let row = workspace.get_session(session).await.unwrap();
        assert_eq!(row.latest_settlement.unwrap()["outcome"], "completed");
        assert_eq!(post(RESOLVE, "", body.clone()).await.unwrap().status(), 401);
        assert_eq!(
            post(RESOLVE, &second, body.clone()).await.unwrap().status(),
            404
        );
        // A lookup must not consume the notification or advance session state.
        for _ in 0..2 {
            let response = post(RESOLVE, &first, body.clone()).await.unwrap();
            assert_eq!(response.status(), 200);
            assert_eq!(
                response.json::<Value>().await.unwrap(),
                json!({"projectId":project.id,"sessionId":session})
            );
        }
        assert_eq!(
            workspace.get_session(session).await.unwrap().last_seq,
            row.last_seq
        );
        body
    };
    let missing = async |body| {
        assert_eq!(post(RESOLVE, &first, body).await.unwrap().status(), 404);
    };
    workspace
        .prompt("refused", "relay unavailable")
        .await
        .unwrap();
    let refused = event("refused").await;
    let expired = notify("expire").await;
    missing(refused).await;
    tokio::time::sleep(Duration::from_secs(TTL_SECONDS)).await;
    missing(expired).await;

    let replaced = notify("replace").await;
    assert_eq!(
        post(REGISTER, &first, device.clone())
            .await
            .unwrap()
            .status(),
        200
    );
    missing(replaced).await;

    let archived = notify("archive").await;
    workspace
        .update_session_preferences(
            "archive",
            serde_json::from_value(json!({"archived":true})).unwrap(),
        )
        .await
        .unwrap();
    missing(archived).await;

    let revoked = notify("revoke").await;
    assert_eq!(post(REVOKE, &first, json!({})).await.unwrap().status(), 200);
    missing(revoked.clone()).await;
    assert_eq!(
        post(REGISTER, &second, device.clone())
            .await
            .unwrap()
            .status(),
        200
    );
    assert_eq!(post(RESOLVE, &second, revoked).await.unwrap().status(), 404);
    assert_eq!(
        post(REVOKE, &second, json!({})).await.unwrap().status(),
        200
    );
    assert_eq!(
        post(REGISTER, &first, device.clone())
            .await
            .unwrap()
            .status(),
        200
    );
    let last = notify("scope").await;
    sharing
        .set_scope(CollaborationScope {
            read_only: true,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(
        post(REGISTER, &second, device.clone())
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        post(RESOLVE, &first, last.clone()).await.unwrap().status(),
        401
    );
    let limited = login(&client, &server, &origin).await;
    assert_eq!(
        post(REGISTER, &limited, device).await.unwrap().status(),
        403
    );
    assert_eq!(post(RESOLVE, &limited, last).await.unwrap().status(), 403);
    workspace
        .prompt("expire", "after revocation")
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(250)).await;
    server.drain().await.unwrap();
    workspace.shutdown().await;
}
