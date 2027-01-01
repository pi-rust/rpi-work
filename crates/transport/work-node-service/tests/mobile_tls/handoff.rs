use super::*;
use work_core::api::{
    HANDOFF_ACTION, HandoffItem, HandoffReply, HandoffRequest as Request, HandoffState,
    NodeErrorKind,
};

async fn enroll(server: &HttpServer, client: &Client, origin: &str, seed: u8) -> (String, String) {
    let key = SigningKey::from_bytes(&[seed; 32]);
    let ticket = server.qr_authorization_issuer_with_relay(true)().unwrap();
    let response=post(client,origin,REDEEM,json!({"ticket":ticket.ticket,"deviceKey":hex(key.verifying_key().as_bytes()),"easyTier":false})).await;
    let cookie = auth_cookie(&response, true).to_owned();
    let body = response.json::<Value>().await.unwrap();
    (cookie, body["deviceId"].as_str().unwrap().to_owned())
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn paired_handoff_crosses_control_and_tls_once_and_expires_with_grants() {
    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("data");
    let (owner, config) = test_node(&root, &data);
    let project = owner.create_project("handoff", None, false).await.unwrap();
    let path = std::path::Path::new(&project.path).join("src.txt");
    fs::write(&path, "original").unwrap();
    let session = legacy_fixture::seed_legacy(&data, &project.id, "handoff-session");
    let identity = MobileTlsIdentity::load_or_create(&data).unwrap();
    let stored: Value =
        serde_json::from_slice(&fs::read(data.join(IDENTITY_FILE)).unwrap()).unwrap();
    let der: Vec<u8> = serde_json::from_value(stored["certificate_der"].clone()).unwrap();
    let client = trusted_client(&der).build().unwrap();
    let sharing = work_node_service::SharingControl::new(true);
    let mut mobile = HttpServer::start_mobile_tls(
        owner.clone(),
        config.clone(),
        None,
        sharing.clone(),
        identity,
    )
    .unwrap();
    let registry = DeviceRegistry::open(&data).unwrap();
    mobile.set_device_registry(registry.clone());
    let token = "a".repeat(64);
    let mut control = HttpServer::start_control(owner.clone(), config, token.clone()).unwrap();
    let desktop =
        work_client::WorkClient::local_control(&format!("http://{}/", control.address()), &token)
            .unwrap();
    let origin = format!("https://{}", mobile.address());
    let mobile_request = |cookie: &str, body: Value| {
        client
            .post(format!("{origin}/api/v1/handoff"))
            .header("cookie", cookie)
            .header("x-rpi-web", "1")
            .json(&body)
            .send()
    };
    let actions = |cookie: &str| {
        client
            .get(format!("{origin}/api/v1/capabilities"))
            .header("cookie", cookie)
            .send()
    };
    let legacy = post(
        &client,
        &origin,
        REDEEM,
        json!({"ticket":mobile.issue_qr_authorization().unwrap().ticket}),
    )
    .await;
    let temporary = auth_cookie(&legacy, true);
    assert_eq!(
        mobile_request(temporary, json!({"op":"inbox"}))
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    assert!(
        !actions(temporary)
            .await
            .unwrap()
            .text()
            .await
            .unwrap()
            .contains(HANDOFF_ACTION)
    );
    let (first, device) = enroll(&mobile, &client, &origin, 51).await;
    assert!(
        actions(&first)
            .await
            .unwrap()
            .text()
            .await
            .unwrap()
            .contains(HANDOFF_ACTION)
    );
    let id = "a".repeat(32);
    let send = Request::Send {
        id: id.clone(),
        item: HandoffItem::Session {
            project_id: project.id.clone(),
            session_id: session.clone(),
            message_id: Some("entry".into()),
        },
    };
    assert!(matches!(
        desktop.handoff(send.clone()).await.unwrap(),
        HandoffReply::Status {
            state: HandoffState::Pending,
            ..
        }
    ));
    assert!(matches!(desktop.handoff(send).await,Err(e) if e.kind==NodeErrorKind::Conflict));
    let (second, _) = enroll(&mobile, &client, &origin, 52).await;
    let accept = json!({"op":"accept","id":id});
    assert_eq!(
        mobile_request(&second, accept.clone())
            .await
            .unwrap()
            .status(),
        StatusCode::NOT_FOUND
    );
    let inbox = mobile_request(&first, json!({"op":"inbox"})).await.unwrap();
    assert_eq!(inbox.headers()["cache-control"], "no-store");
    assert_eq!(
        inbox.json::<Value>().await.unwrap()["items"][0]["sessionId"],
        session
    );
    assert_eq!(
        mobile_request(&first, accept.clone())
            .await
            .unwrap()
            .json::<Value>()
            .await
            .unwrap()["item"]["messageId"],
        "entry"
    );
    assert_eq!(
        mobile_request(&first, accept).await.unwrap().status(),
        StatusCode::CONFLICT
    );
    assert!(matches!(
        desktop.handoff(Request::Status { id }).await.unwrap(),
        HandoffReply::Status {
            state: HandoffState::Accepted,
            ..
        }
    ));
    let file_id = "b".repeat(32);
    let file = |path: &str| json!({"op":"send","id":file_id,"item":{"kind":"file","projectId":project.id,"path":path,"line":3}});
    for name in ["/src.txt", "../src.txt", "C:/src.txt", "a\\b"] {
        assert_eq!(
            mobile_request(&first, file(name)).await.unwrap().status(),
            StatusCode::BAD_REQUEST
        );
    }
    assert_eq!(
        mobile_request(&first, file("src.txt"))
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    fs::remove_file(&path).unwrap();
    assert!(
        matches!(owner.handoff(Request::Accept{id:file_id.clone()}).await,Err(e) if e.kind==NodeErrorKind::NotFound)
    );
    fs::write(&path, "changed").unwrap();
    assert!(matches!(
        desktop
            .handoff(Request::Accept { id: file_id })
            .await
            .unwrap(),
        HandoffReply::Accept {
            item: HandoffItem::File { line: Some(3), .. },
            ..
        }
    ));
    let draft_id = "c".repeat(32);
    let draft = |id: &str, project: &str| json!({"op":"send","id":id,"item":{"kind":"draft","projectId":project,"sessionId":session,"text":"draft only"}});
    assert_eq!(
        mobile_request(&first, draft(&draft_id, "wrong"))
            .await
            .unwrap()
            .status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        mobile_request(&first, draft(&draft_id, &project.id))
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    let inbox = desktop.handoff(Request::Inbox {}).await.unwrap();
    assert!(
        !serde_json::to_string(&inbox)
            .unwrap()
            .contains("draft only")
    );
    assert!(
        matches!(desktop.handoff(Request::Accept{id:draft_id}).await.unwrap(),HandoffReply::Accept{item:HandoffItem::Draft{text,..},..} if text=="draft only")
    );
    // A synthetic one-pixel PNG. Only an explicit accept may reveal the bytes or label.
    let image = json!({"name":"sample.png","data":"iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGNgYGAAAAAEAAH2FzhVAAAAAElFTkSuQmCC"});
    let image_id = "1".repeat(32);
    let mut send_image = draft(&image_id, &project.id);
    send_image["item"]["text"] = json!("");
    send_image["item"]["image"] = image.clone();
    let mut malformed = send_image.clone();
    malformed["item"]["image"]["path"] = json!("src.txt");
    assert_eq!(
        mobile_request(&first, malformed).await.unwrap().status(),
        StatusCode::BAD_REQUEST
    );
    let mut bad = send_image.clone();
    bad["item"]["image"]["data"] = json!("iVBORw0KGgo=");
    assert_eq!(
        mobile_request(&first, bad).await.unwrap().status(),
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        mobile_request(&first, send_image.clone())
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    let inbox = serde_json::to_value(desktop.handoff(Request::Inbox {}).await.unwrap()).unwrap();
    assert_eq!(
        inbox["items"],
        json!([{"id":image_id,"kind":"draft","projectId":project.id,"sessionId":session}])
    );
    let claimed = desktop
        .handoff(Request::Accept { id: image_id })
        .await
        .unwrap();
    assert_eq!(
        serde_json::to_value(claimed).unwrap()["item"],
        send_image["item"]
    );
    let outgoing_id = "2".repeat(32);
    send_image["id"] = json!(outgoing_id);
    send_image["item"]["text"] = json!("caption");
    desktop
        .handoff(serde_json::from_value(send_image.clone()).unwrap())
        .await
        .unwrap();
    let accepted = mobile_request(&second, json!({"op":"accept","id":outgoing_id}))
        .await
        .unwrap();
    assert_eq!(accepted.headers()["cache-control"], "no-store");
    assert_eq!(
        accepted.json::<Value>().await.unwrap()["item"],
        send_image["item"]
    );
    assert_eq!(
        mobile_request(&first, json!({"op":"accept","id":outgoing_id}))
            .await
            .unwrap()
            .status(),
        StatusCode::CONFLICT
    );
    let stale = "d".repeat(32);
    assert_eq!(
        mobile_request(&first, {
            send_image["id"] = json!(stale);
            send_image
        })
        .await
        .unwrap()
        .status(),
        StatusCode::OK
    );
    let prepared = owner
        .prepare_handoff(Request::Accept { id: stale }, None)
        .await
        .unwrap();
    registry.revoke_device(&device).unwrap();
    assert!(matches!(prepared.commit(),Err(e) if e.kind==NodeErrorKind::NotFound));
    let stale = "e".repeat(32);
    assert_eq!(
        mobile_request(&second, draft(&stale, &project.id))
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    sharing.revoke_access();
    assert!(
        matches!(owner.handoff(Request::Accept{id:stale}).await,Err(e) if e.kind==NodeErrorKind::NotFound)
    );
    assert!(
        matches!(desktop.handoff(Request::Inbox{}).await.unwrap(),HandoffReply::Inbox{items} if items.is_empty())
    );
    mobile.drain().await.unwrap();
    control.drain().await.unwrap();
    owner.shutdown().await;
}

type PhoneSocket = tokio_tungstenite::WebSocketStream<tokio_rustls::client::TlsStream<TcpStream>>;

async fn phone_frame(ws: &mut PhoneSocket) -> ServerFrame {
    timeout(Duration::from_secs(5), async {
        while let Some(Ok(message)) = ws.next().await {
            if let Message::Text(text) = message {
                return ServerFrame::decode_text(&text).unwrap();
            }
        }
        panic!("subscription lost")
    })
    .await
    .unwrap()
}

async fn subscribe(ws: &mut PhoneSocket, session: &str, id: &str) {
    use futures_util::SinkExt;
    ws.send(Message::Text(json!({"type":"subscribe", "version":1, "requestId":id, "sessionId":session, "subscriptionId":id, "afterSeq":0}).to_string().into())).await.unwrap();
    assert!(
        matches!(phone_frame(ws).await, ServerFrame::Subscribed {subscription_id, ..} if subscription_id==id)
    );
    assert!(
        matches!(phone_frame(ws).await, ServerFrame::Events {events, ..} if events[0].event_type=="ready")
    );
}

#[tokio::test]
#[allow(clippy::too_many_lines)] // One shared workspace, two actual TLS logins and both desktop transports.
async fn handoff_presence_tracks_live_owner_subscriptions_only() {
    use futures_util::SinkExt;
    use work_core::api::HANDOFF_PRESENCE_ACTION;
    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("data");
    let (owner, config) = test_node(&root, &data);
    let project = owner.create_project("presence", None, false).await.unwrap();
    let session = legacy_fixture::seed_legacy(&data, &project.id, "presence-session");
    let identity = MobileTlsIdentity::load_or_create(&data).unwrap();
    let stored: Value =
        serde_json::from_slice(&fs::read(data.join(IDENTITY_FILE)).unwrap()).unwrap();
    let der: Vec<u8> = serde_json::from_value(stored["certificate_der"].clone()).unwrap();
    let client = trusted_client(&der).build().unwrap();
    let sharing = work_node_service::SharingControl::new(true);
    let mut mobile = HttpServer::start_mobile_tls(
        owner.clone(),
        config.clone(),
        None,
        sharing.clone(),
        identity,
    )
    .unwrap();
    let registry = DeviceRegistry::open(&data).unwrap();
    mobile.set_device_registry(registry.clone());
    let token = "a".repeat(64);
    let mut control = HttpServer::start_control(owner.clone(), config, token.clone()).unwrap();
    let desktop = work_client::WorkspaceClient::Remote(
        work_client::WorkClient::local_control(&format!("http://{}/", control.address()), &token)
            .unwrap(),
    );
    let origin = format!("https://{}", mobile.address());
    let request = |cookie: &str, body: &Value| {
        client
            .post(format!("{origin}/api/v1/handoff"))
            .header("cookie", cookie)
            .header("x-rpi-web", "1")
            .json(body)
            .send()
    };
    let actions = |cookie: &str| {
        client
            .get(format!("{origin}/api/v1/capabilities"))
            .header("cookie", cookie)
            .send()
    };
    let query = json!({"op":"presence", "projectId":project.id, "sessionId":session});
    let expected = |desktop: bool, phones: u16| json!({"op":"presence","desktopConnected":desktop,"otherPhones":phones});
    let (first, _) = enroll(&mobile, &client, &origin, 61).await;
    let (second, device) = enroll(&mobile, &client, &origin, 62).await;
    assert!(
        actions(&first)
            .await
            .unwrap()
            .text()
            .await
            .unwrap()
            .contains(HANDOFF_PRESENCE_ACTION)
    );
    assert_eq!(
        request(&first, &query).await.unwrap().status(),
        StatusCode::NOT_FOUND
    );
    // The rejected query must leave this persisted session unopened.
    assert!(owner.observe_events(&session, None).await.is_err());
    let mut spoof = query.clone();
    spoof["desktopConnected"] = json!(true);
    assert_eq!(
        request(&first, &spoof).await.unwrap().status(),
        StatusCode::BAD_REQUEST
    );
    let mut one = open_ws(&mobile, der.clone(), &first).await;
    subscribe(&mut one, &session, "desktop-view-1").await;
    let mut wrong = query.clone();
    wrong["projectId"] = json!("other");
    assert_eq!(
        request(&first, &wrong).await.unwrap().status(),
        StatusCode::NOT_FOUND
    );
    let read = || async {
        let response = request(&first, &query).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()["cache-control"], "no-store");
        response.json::<Value>().await.unwrap()
    };
    let mut background = desktop.subscribe(&session, 0).await.unwrap();
    assert_eq!(
        background.next().await.unwrap().unwrap().event_type,
        "ready"
    );
    let _observer = owner.observe_events(&session, None).await.unwrap();
    assert_eq!(read().await, expected(false, 0));
    let local = work_client::WorkspaceClient::Local(Arc::new(
        work_client::LocalWorkspace::from_node_owner(owner.clone()),
    ));
    let mut view = local.connect_desktop_session(&session).await.unwrap();
    view.next().await.unwrap().unwrap();
    assert_eq!(read().await, expected(true, 0));
    drop(view);
    assert_eq!(read().await, expected(false, 0));
    let mut view = desktop.connect_desktop_session(&session).await.unwrap();
    view.next().await.unwrap().unwrap();
    let mut two = open_ws(&mobile, der.clone(), &second).await;
    subscribe(&mut two, &session, "a").await;
    let mut duplicate = open_ws(&mobile, der.clone(), &second).await;
    subscribe(&mut duplicate, &session, "b").await;
    assert_eq!(read().await, expected(true, 1));
    let status = || desktop.handoff(serde_json::from_value(query.clone()).unwrap());
    assert!(matches!(
        status().await.unwrap(),
        HandoffReply::Presence {
            desktop_connected: true,
            other_phones: 2
        }
    ));
    two.send(Message::Text(
        json!({"type":"unsubscribe","version":1,"requestId":"remove","subscriptionId":"a"})
            .to_string()
            .into(),
    ))
    .await
    .unwrap();
    assert!(matches!(
        phone_frame(&mut two).await,
        ServerFrame::Unsubscribed { .. }
    ));
    assert_eq!(read().await, expected(true, 1));
    drop(duplicate);
    drop(view);
    timeout(Duration::from_secs(5), async {
        while read().await != expected(false, 0) {
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap();
    subscribe(&mut two, &session, "c").await;
    assert_eq!(read().await, expected(false, 1));
    registry.revoke_device(&device).unwrap();
    assert_eq!(read().await, expected(false, 0));
    assert!(
        !request(&second, &query)
            .await
            .unwrap()
            .status()
            .is_success()
    );
    sharing
        .set_scope(work_node_service::CollaborationScope {
            read_only: true,
            ..Default::default()
        })
        .unwrap();
    assert!(matches!(
        status().await.unwrap(),
        HandoffReply::Presence {
            desktop_connected: false,
            other_phones: 0
        }
    ));
    let (limited, _) = enroll(&mobile, &client, &origin, 63).await;
    assert!(
        !actions(&limited)
            .await
            .unwrap()
            .text()
            .await
            .unwrap()
            .contains(HANDOFF_PRESENCE_ACTION)
    );
    assert_eq!(
        request(&limited, &query).await.unwrap().status(),
        StatusCode::FORBIDDEN
    );
    mobile.drain().await.unwrap();
    control.drain().await.unwrap();
    owner.shutdown().await;
}
