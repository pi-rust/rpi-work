#![cfg(all(not(target_arch = "wasm32"), not(target_os = "android")))]

#[path = "../../../../tests/support/legacy_fixture.rs"]
mod legacy_fixture;

use axum::{
    Json, Router,
    body::{Body, Bytes},
    extract::{Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
use work_client::{LangfuseQuery, LocalWorkspace, WorkClient, WorkspaceClient};
use work_node_api::api::NodeApi;
use work_node_service::{HttpServer, ServerConfig};

const SESSION: &str = "01234567-89ab-4cde-8012-3456789abcde";
const ALIAS: &str = "external-session";
const OBSERVATION: &str = "span&with / specials";
const FIELDS: &str = "core,basic,trace_context,time,model,usage";
type Calls = Arc<Mutex<Vec<HashMap<String, String>>>>;

fn row(id: &str, trace: &str, session: &str, root: bool) -> Value {
    json!({
        "id": id,
        "traceId": trace,
        "projectId": "langfuse-fixture",
        "sessionId": session,
        "isRootObservation": root,
        "parentObservationId": if root { "exporter-parent" } else { "root" },
        "type": "SPAN",
        "startTime": "2025-12-05T12:00:00Z",
        "endTime": "2025-12-05T12:00:01Z",
        "traceName": "Fixture run",
        "usageDetails": {"input": 9, "output": 3, "total": 12},
        "totalCost": 0.002,
        "input": "summary must omit payload even if upstream includes it"
    })
}

fn page(rows: Vec<Value>, cursor: Option<&str>) -> Response {
    Json(json!({"data": Value::Array(rows), "meta": {"cursor": cursor}})).into_response()
}

async fn upstream(
    State(calls): State<Calls>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    assert_eq!(headers[header::AUTHORIZATION], "Basic cHVibGljOnNlY3JldA==");
    calls.lock().unwrap().push(query.clone());
    match (
        query.get("sessionId").map(String::as_str),
        query.get("traceId").map(String::as_str),
    ) {
        (Some(SESSION), None) => match query.get("cursor").map(String::as_str) {
            None => page(vec![row("root", "owned", SESSION, true)], Some("one +/=☃")),
            Some("one +/=☃") => page(vec![], Some("empty-page-token")),
            Some("empty-page-token") => page(vec![], None),
            _ => panic!("unexpected list cursor"),
        },
        (Some(ALIAS), None) => page(
            vec![row("external-root", "external-trace", ALIAS, true)],
            None,
        ),
        (Some(SESSION), Some("missing")) => page(vec![], None),
        (Some(SESSION), Some("foreign")) => page(vec![row("root", "foreign", "other", true)], None),
        (Some(SESSION), Some("not-root")) => {
            page(vec![row("child", "not-root", SESSION, false)], None)
        }
        (Some(SESSION), Some("bad-proof")) => {
            page(vec![row("root", "different", SESSION, true)], None)
        }
        (Some(SESSION), Some("unauthorized")) => (
            StatusCode::UNAUTHORIZED,
            "fixture-secret URL https://fixture.invalid/",
        )
            .into_response(),
        (Some(SESSION), Some("slow")) => {
            (StatusCode::GATEWAY_TIMEOUT, "fixture-secret").into_response()
        }
        (Some(SESSION), Some("rate")) => {
            (StatusCode::TOO_MANY_REQUESTS, "fixture-secret").into_response()
        }
        (Some(SESSION), Some("malformed")) => (StatusCode::OK, "fixture-secret").into_response(),
        (Some(SESSION), Some("redirect")) => (
            StatusCode::FOUND,
            [(header::LOCATION, "/unexpected-redirect")],
        )
            .into_response(),
        (Some(SESSION), Some("oversize")) => {
            let chunks = [
                Ok::<_, std::io::Error>(Bytes::from(vec![b' '; 700_000])),
                Ok(Bytes::from(vec![b' '; 700_000])),
            ];
            Body::from_stream(futures_util::stream::iter(chunks)).into_response()
        }
        (Some(SESSION), Some("owned")) if !query.contains_key("cursor") => {
            page(vec![], Some("proof-cursor"))
        }
        (Some(SESSION), Some(trace)) => page(vec![row("root", trace, SESSION, true)], None),
        (None, Some("owned")) => {
            let mut child = row(OBSERVATION, "owned", "exporter-child-session", false);
            if query.contains_key("filter") {
                child["input"] = json!("🦀\u{0}".repeat(1800));
                child["output"] = json!("result");
                child["metadata"] = json!({"nested":true});
            }
            page(vec![child], None)
        }
        (None, Some("bad-project")) => {
            let mut child = row("child", "bad-project", "another-session", false);
            child["projectId"] = json!("different-project");
            page(vec![child], None)
        }
        (None, Some("bad-trace")) => page(vec![row("child", "different", SESSION, false)], None),
        (None, Some("bad-detail")) => {
            page(vec![row("different", "bad-detail", SESSION, false)], None)
        }
        other => panic!("unexpected upstream scope: {other:?}"),
    }
}

#[tokio::test]
async fn langfuse_remote_reads() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let calls = Calls::default();
    let app = Router::new()
        .route("/api/public/v2/observations", get(upstream))
        .with_state(calls.clone());
    let fixture = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let base = format!("http://{address}");
    let result = tokio::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "langfuse_node_fixture",
            "--ignored",
            "--nocapture",
        ])
        .env("WORK_LANGFUSE_FIXTURE_BASE", &base)
        .output()
        .await
        .unwrap();
    fixture.abort();
    assert!(
        result.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );

    let calls = calls.lock().unwrap();
    let list: Vec<_> = calls
        .iter()
        .filter(|query| !query.contains_key("traceId"))
        .collect();
    let alias_query = list.last().unwrap();
    assert_eq!(alias_query["sessionId"], ALIAS);
    assert_eq!(alias_query["fromStartTime"], "1970-01-01T00:00:00Z");
    let list = &list[..list.len() - 1];
    assert_eq!(
        list.len(),
        3,
        "unknown sessions and invalid cursors must never reach Langfuse"
    );
    assert_eq!(list[1]["cursor"], "one +/=☃");
    assert_eq!(list[2]["cursor"], "empty-page-token");
    for query in list {
        assert_eq!(query["sessionId"], SESSION);
        assert_eq!(query["isRootObservation"], "true");
        assert_eq!(query["limit"], "24");
        assert_eq!(query["fields"], FIELDS);
        assert_eq!(query["fromStartTime"], calls[0]["fromStartTime"]);
        assert_eq!(query["toStartTime"], calls[0]["toStartTime"]);
        assert!(query["toStartTime"].ends_with('Z'));
    }
    for trace in ["missing", "foreign", "not-root", "bad-proof"] {
        let attempts: Vec<_> = calls
            .iter()
            .filter(|query| query.get("traceId").is_some_and(|id| id == trace))
            .collect();
        assert_eq!(attempts.len(), 1, "missing proof must stop all trace reads");
        assert_eq!(attempts[0]["sessionId"], SESSION);
        assert_eq!(attempts[0]["isRootObservation"], "true");
    }
    let owned: Vec<_> = calls
        .iter()
        .filter(|query| query.get("traceId").is_some_and(|id| id == "owned"))
        .collect();
    assert_eq!(owned.len(), 6);
    for group in owned.chunks_exact(3) {
        assert_eq!(group[0]["sessionId"], SESSION);
        assert_eq!(group[0]["isRootObservation"], "true");
        assert_eq!(group[0]["limit"], "1");
        assert_eq!(group[1]["cursor"], "proof-cursor");
        assert!(!group[2].contains_key("sessionId"));
        assert!(!group[2].contains_key("isRootObservation"));
    }
    assert_eq!(owned[2]["limit"], "24");
    assert_eq!(owned[2]["fields"], FIELDS);
    assert_eq!(owned[5]["limit"], "1");
    assert_eq!(owned[5]["fields"], format!("{FIELDS},io,metadata"));
    assert_eq!(
        serde_json::from_str::<Value>(&owned[5]["filter"]).unwrap(),
        json!([{"type":"string","column":"id","operator":"=","value":OBSERVATION}])
    );
}

#[tokio::test]
#[ignore = "run by langfuse_remote_reads in its isolated environment"]
#[expect(
    clippy::too_many_lines,
    reason = "The trace and observation assertions share a single isolated node and upstream"
)]
async fn langfuse_node_fixture() {
    tokio::task::LocalSet::new()
        .run_until(async {
            let root = tempfile::tempdir().unwrap();
            let data = root.path().join("data");
            let local = Arc::new(
                LocalWorkspace::with_session_dir(
                    root.path().join("must-not-start"),
                    data.clone(),
                    None,
                )
                .unwrap(),
            );
            let owner = local.node_owner();
            let project = owner
                .create_project("Langfuse fixture", None, false)
                .await
                .unwrap();
            legacy_fixture::seed_legacy(&data, &project.id, SESSION);
            let mut server = HttpServer::start(
                owner.clone(),
                ServerConfig {
                    bind: "127.0.0.1:0".parse().unwrap(),
                    password: "fixture-password".into(),
                    allowed_hosts: vec![],
                    node_id: "langfuse-isolated".into(),
                    assets: None,
                    web_proxy: false,
                    allow_sharing: true,
                },
            )
            .unwrap();
            let base = format!("http://{}/", server.address());
            let http = WorkClient::new(&base).unwrap();
            let remote = WorkspaceClient::from(http);
            let unauthorized = remote
                .langfuse_trace(SESSION, LangfuseQuery::Traces { cursor: None })
                .await
                .unwrap_err();
            assert!(matches!(
                unauthorized,
                work_client::ClientError::Api {
                    status: StatusCode::UNAUTHORIZED,
                    ..
                }
            ));
            let raw = reqwest::Client::builder()
                .cookie_store(true)
                .build()
                .unwrap();
            raw.post(format!("{base}api/v1/auth"))
                .header("x-rpi-web", "1")
                .json(&json!({"password":"fixture-password"}))
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap();
            let post = |session: &str, query: Value| {
                raw.post(format!("{base}api/v1/sessions/{session}/langfuse/query"))
                    .header("x-rpi-web", "1")
                    .json(&query)
            };
            assert_eq!(
                post("unknown", json!({"type":"traces"}))
                    .send()
                    .await
                    .unwrap()
                    .status(),
                StatusCode::NOT_FOUND
            );
            assert_eq!(
                post(SESSION, json!({"type":"traces"}))
                    .send()
                    .await
                    .unwrap()
                    .status(),
                StatusCode::NOT_IMPLEMENTED
            );
            let mut config = json!({
                "baseUrl": std::env::var("WORK_LANGFUSE_FIXTURE_BASE").unwrap(),
                "publicKey": "public",
                "secretKey": "secret",
            });
            let config_path = data.join("langfuse-read.json");
            std::fs::write(&config_path, config.to_string()).unwrap();
            assert_eq!(
                post(
                    SESSION,
                    json!({"type":"traces","cursor":{"token":"x","beforeMs":u64::MAX}})
                )
                .send()
                .await
                .unwrap()
                .status(),
                StatusCode::BAD_REQUEST
            );
            assert_eq!(
                post(SESSION, json!({"type":"traces","sessionId":"foreign"}))
                    .send()
                    .await
                    .unwrap()
                    .status(),
                StatusCode::BAD_REQUEST
            );

            let first = NodeApi::langfuse_trace(
                owner.as_ref(),
                SESSION,
                LangfuseQuery::Traces { cursor: None },
            )
            .await
            .unwrap();
            assert_eq!(
                first.rows[0].parent_observation_id.as_deref(),
                Some("exporter-parent")
            );
            assert!(first.rows[0].input.is_none());
            assert_eq!(first.rows[0].total_usage, Some(12));
            let cursor = first.next_cursor.unwrap();
            let response = post(SESSION, json!({"type":"traces","cursor":cursor}))
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap();
            assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
            let empty: work_client::LangfusePage = response.json().await.unwrap();
            assert_eq!(empty.rows, []);
            let next = empty.next_cursor.unwrap();
            assert_eq!(next.before_ms, cursor.before_ms);
            let response = post(SESSION, json!({"type":"traces","cursor":next}))
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap();
            assert_eq!(
                response.json::<Value>().await.unwrap(),
                json!({"rows":[],"nextCursor":null})
            );

            let http = WorkClient::new(&base).unwrap();
            http.login("fixture-password").await.unwrap();
            let remote = WorkspaceClient::from(http);
            let spans = remote
                .langfuse_trace(
                    SESSION,
                    LangfuseQuery::Observations {
                        trace_id: "owned".into(),
                        cursor: None,
                    },
                )
                .await
                .unwrap();
            assert_eq!(spans.rows[0].id, OBSERVATION);
            assert!(spans.rows[0].input.is_none());
            let detail = remote
                .langfuse_trace(
                    SESSION,
                    LangfuseQuery::Detail {
                        trace_id: "owned".into(),
                        observation_id: OBSERVATION.into(),
                    },
                )
                .await
                .unwrap();
            assert!(detail.next_cursor.is_none());
            let preview = detail.rows[0].input.as_ref().unwrap();
            assert!(preview.truncated);
            assert!(serde_json::to_vec(&preview.text).unwrap().len() <= 8194);
            assert_eq!(detail.rows[0].output.as_ref().unwrap().text, "result");
            assert_eq!(
                detail.rows[0].metadata.as_ref().unwrap().text,
                "{\"nested\":true}"
            );

            for (trace, status) in [
                ("missing", StatusCode::NOT_FOUND),
                ("foreign", StatusCode::SERVICE_UNAVAILABLE),
                ("not-root", StatusCode::SERVICE_UNAVAILABLE),
                ("bad-proof", StatusCode::SERVICE_UNAVAILABLE),
                ("bad-project", StatusCode::SERVICE_UNAVAILABLE),
                ("bad-trace", StatusCode::SERVICE_UNAVAILABLE),
                ("bad-detail", StatusCode::SERVICE_UNAVAILABLE),
                ("unauthorized", StatusCode::SERVICE_UNAVAILABLE),
                ("malformed", StatusCode::SERVICE_UNAVAILABLE),
                ("oversize", StatusCode::SERVICE_UNAVAILABLE),
                ("redirect", StatusCode::SERVICE_UNAVAILABLE),
                ("rate", StatusCode::TOO_MANY_REQUESTS),
                ("slow", StatusCode::GATEWAY_TIMEOUT),
            ] {
                let query = if trace == "bad-detail" {
                    json!({"type":"detail", "traceId":trace, "observationId":OBSERVATION})
                } else {
                    json!({"type":"observations", "traceId":trace})
                };
                let response = post(SESSION, query).send().await.unwrap();
                assert_eq!(response.status(), status);
                assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
                let body: Value = response.json().await.unwrap();
                let message = body["error"].as_str().unwrap();
                assert!(message.starts_with("Langfuse "));
                for private in [
                    "fixture-secret",
                    "https://",
                    "127.0.0.1",
                    "different-project",
                ] {
                    assert!(!message.contains(private));
                }
            }
            config["sessionIds"] = json!({(SESSION): ALIAS});
            std::fs::write(&config_path, config.to_string()).unwrap();
            let aliased = remote
                .langfuse_trace(SESSION, LangfuseQuery::Traces { cursor: None })
                .await
                .unwrap();
            assert_eq!(aliased.rows[0].trace_id, "external-trace");
            server.drain().await.unwrap();
            owner.shutdown().await;
        })
        .await;
}
