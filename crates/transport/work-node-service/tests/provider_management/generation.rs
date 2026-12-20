use super::{Arc, HttpServer, LocalWorkspace, WorkClient, WorkspaceClient, config, json};
use std::{path::Path, time::Duration};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use work_core::api::{ModelStreamRequest as Request, ProviderModelRef};

async fn serve(listener: tokio::net::TcpListener) {
    for _ in 0..2 {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut data = Vec::new();
        while !data.ends_with(b"\r\n\r\n") {
            data.push(socket.read_u8().await.unwrap());
        }
        let header = String::from_utf8(data).unwrap().to_ascii_lowercase();
        assert!(header.contains("authorization: bearer example-test-key"));
        let size = header
            .lines()
            .find_map(|line| line.strip_prefix("content-length: "))
            .unwrap()
            .parse()
            .unwrap();
        let mut bytes = vec![0u8; size];
        socket.read_exact(&mut bytes).await.unwrap();
        let request: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(request["max_completion_tokens"], 48);
        assert!(request.get("tools").is_none());
        socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\ndata: {\"choices\":[{\"delta\":{\"content\":\"hello\",\"reasoning_content\":\"private\"}}]}\n\n").await.unwrap();
        tokio::time::sleep(Duration::from_millis(150)).await;
        socket.write_all(b"data: {\"choices\":[{\"delta\":{\"content\":\" world\"}}],\"usage\":{\"prompt_tokens\":12,\"completion_tokens\":2}}\n\ndata: [DONE]\n\n").await.unwrap();
    }
}

pub(super) async fn verify(root: &Path) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let models = json!({"providers":{"demo":{"api":"openai-completions","baseUrl":format!("http://{}/v1",listener.local_addr().unwrap()),"apiKey":"example-test-key","models":[{"id":"text","cost":{"input":1.0,"output":2.0}}]}}});
    std::fs::write(root.join("agent/models.json"), models.to_string()).unwrap();
    let serving = tokio::spawn(serve(listener));
    let owner = Arc::new(
        LocalWorkspace::with_session_dir(
            root.join("no-runtime"),
            root.join("stream-node"),
            Some(root.join("stream-history")),
        )
        .unwrap(),
    );
    let key = &"stream-test-".repeat(4);
    let mut service =
        HttpServer::start_control(owner.node_owner().clone(), config(), key.clone()).unwrap();
    let client = WorkClient::local_control(&format!("http://{}/", service.address()), key).unwrap();
    let local = WorkspaceClient::Local(owner.clone());
    let ipc = WorkspaceClient::Remote(client);
    let project = root.join("stream-project");
    std::fs::create_dir(&project).unwrap();
    let project = local
        .create_project("fixture", project.to_str(), false)
        .await
        .unwrap()
        .id;
    let revision = local.provider_catalog().await.unwrap().revision;
    let start = |revision: &str, cost| Request::Start {
        model: ProviderModelRef {
            provider: "demo".into(),
            id: "text".into(),
        },
        revision: revision.to_owned(),
        prompt: "hello".into(),
        max_total_tokens: 512,
        max_output_tokens: 48,
        max_cost_micros: Some(cost),
    };
    assert!(
        ipc.model_stream(&project, start(&revision, 1))
            .await
            .is_err()
    );
    assert!(
        ipc.model_stream(&project, start("stale", 1024))
            .await
            .is_err()
    );
    for client in [&local, &ipc] {
        let result = client
            .model_stream(&project, start(&revision, 1024))
            .await
            .unwrap();
        let stream = result["stream"].as_str().unwrap();
        let read = |offset| Request::Read {
            stream: stream.into(),
            offset,
        };
        assert!(client.model_stream("other", read(0)).await.is_err());
        let mut offset = 0;
        let mut text = String::new();
        let mut incremental = false;
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let page = client.model_stream(&project, read(offset)).await.unwrap();
                assert!(page["error"].is_null(), "{page}");
                text.push_str(page["delta"].as_str().unwrap());
                offset = text.len();
                assert_eq!(page["offset"], offset);
                if page["done"] == true {
                    assert_eq!(page["usage"]["costMicros"], 16);
                    break;
                }
                incremental |= text == "hello";
                tokio::time::sleep(Duration::from_millis(15)).await;
            }
        })
        .await
        .unwrap();
        assert!(incremental);
        assert_eq!(text, "hello world");
        client
            .model_stream(
                &project,
                Request::Cancel {
                    stream: stream.into(),
                },
            )
            .await
            .unwrap();
        assert!(client.model_stream(&project, read(0)).await.is_err());
    }
    serving.await.unwrap();
    service.drain().await.unwrap();
    owner.shutdown().await;
}
