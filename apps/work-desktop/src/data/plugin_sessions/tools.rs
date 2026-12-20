//! Only action IDs declared with desktop.tools.call are tool names.
use super::{Target, summary};
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::Duration;
use tokio::sync::oneshot;
use work_client::WorkspaceClient;
use work_core::api::SessionToolRequest as Op;

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct Call {
    #[serde(skip)]
    pub name: String,
    #[serde(default, deserialize_with = "request_id")]
    pub request_id: Option<String>,
    pub handle: String,
    pub arguments: serde_json::Map<String, Value>,
    pub schema_id: String,
    pub generation: String,
}

// A present but invalid key (including null) must never silently disable deduplication.
fn request_id<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    let value = String::deserialize(d)?;
    if !is_id(&value) {
        return Err(serde::de::Error::custom("expected a canonical UUID"));
    }
    Ok(Some(value))
}

pub(super) fn is_id(value: &str) -> bool {
    uuid::Uuid::parse_str(value).is_ok_and(|id| id.to_string() == value && !id.is_nil())
}

pub(crate) struct Pending {
    pub generation: String,
    pub id: String,
    pub cancel: oneshot::Sender<()>,
    pub result: oneshot::Receiver<Value>,
}

pub(super) async fn list(
    client: &WorkspaceClient,
    project: &str,
    target: &Target,
    names: Vec<String>,
) -> Result<Value, String> {
    if names.is_empty() {
        return Err("面板未声明可调用的工具。".into());
    }
    let mut result = client
        .session_tool(
            project,
            &target.id,
            Op::List {
                names: names.clone(),
            },
        )
        .await
        .map_err(|_| "工具目录不可用。")?;
    let items = result["tools"].as_array_mut().ok_or("工具目录无效。")?;
    items.retain(|item| names.iter().any(|name| item["name"] == *name));
    Ok(result)
}

pub(super) async fn start(
    client: &WorkspaceClient,
    project: &str,
    target: Target,
    call: Call,
    admit: impl Future<Output = Result<(), String>>,
) -> Result<Pending, String> {
    let name = call.name;
    let catalog = list(client, project, &target, vec![name.clone()]).await?;
    if catalog["supported"] != true {
        return Err("当前 rpi 不支持单次工具调用。".into());
    }
    if catalog["generation"] != call.generation
        || catalog["tools"][0]["name"] != name
        || catalog["tools"][0]["schemaId"] != call.schema_id
    {
        return Err("工具或会话已改变，请重新获取工具列表。".into());
    }
    let call_id = uuid::Uuid::new_v4().to_string();
    let (cancel, mut cancelled) = oneshot::channel();
    let (mut send, result) = oneshot::channel();
    let id = call_id.clone();
    let client = client.clone();
    let project = project.to_owned();
    let session = target.id.clone();
    let generation = call.generation.clone();
    let stop = Op::Cancel {
        generation: call.generation.clone(),
        call_id: call_id.clone(),
    };
    let operation = Op::Call {
        generation: call.generation,
        call_id: call_id.clone(),
        name,
        schema_id: call.schema_id,
        arguments: Value::Object(call.arguments),
    };
    admit.await?;
    // The panel owns the sender. Closing it requests cancellation too.
    tokio::spawn(async move {
        if send.is_closed()
            || !matches!(
                cancelled.try_recv(),
                Err(oneshot::error::TryRecvError::Empty)
            )
        {
            let _ = send.send(json!({"callId":call_id,"cancelled":true}));
            return;
        }
        let request = target.write::<Value>(
            &client,
            &project,
            work_core::api::SessionWrite::Tool { request: operation },
        );
        tokio::pin!(request);
        // Dropping the delivery task (including after revocation) must
        // request cancellation even while the handle map is idle.
        let interrupted = async {
            tokio::select! {
                _ = &mut cancelled => (),
                _ = send.closed() => (),
                _ = tokio::time::sleep(Duration::from_secs(180)) => (),
            }
        };
        let reply = tokio::select! {
            biased;
            response = &mut request => Some(response),
            _ = interrupted => {
                // Cancel may reach the node first. Poll the original request
                // throughout the cancellation attempt, never resubmit a write.
                let stop_request = async {
                    for _ in 0..6 {
                        let reply = client.session_tool(&project, &session, stop.clone()).await;
                        if reply.is_ok_and(|value| value["requested"] == true) {
                            break;
                        }
                        tokio::time::sleep(Duration::from_millis(100)).await;
                    }
                };
                tokio::select! {
                    response = &mut request => Some(response),
                    _ = tokio::time::timeout(Duration::from_secs(3), stop_request) => {
                        tokio::time::timeout(Duration::from_secs(7), &mut request).await.ok()
                    }
                }
            }
        };
        let value = match reply {
            Some(Ok(value))
                if value["callId"] == call_id
                    && summary(&client, &project, &session).await.is_ok() =>
            {
                value
            }
            _ => json!({"callId":call_id,"unknown":true}),
        };
        let _ = send.send(value);
    });
    Ok(Pending {
        id,
        generation,
        cancel,
        result,
    })
}

// The selector is populated by the owning mount only. Never retry the operation.
pub(super) async fn recover(
    client: &WorkspaceClient,
    project: &str,
    id: &str,
    lookup: Option<(String, String)>,
) -> Option<Value> {
    let (call_id, generation) = lookup?;
    let op = Op::Status {
        generation,
        call_id: call_id.clone(),
    };
    let reply = tokio::time::timeout(Duration::from_secs(5), client.session_tool(project, id, op))
        .await
        .ok()?
        .ok()?;
    if reply["state"] != "settled" || reply["result"]["callId"] != call_id {
        return None;
    }
    summary(client, project, id).await.ok()?;
    let result = &reply["result"];
    if result["cancelled"] == true {
        return Some(json!({"callId":call_id,"cancelled":true}));
    }
    Some(
        json!({"callId":call_id,"isError":result["isError"].as_bool()?,
        "text":result["text"].as_str().filter(|s|s.len()<=8192)?,"truncated":result["truncated"].as_bool()?}),
    )
}
