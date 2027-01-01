//! A panel only receives a mount-local ID. The node retains credentials and provider URLs.
use super::{Reply, persistent::Access, project_session::Model, tools};
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::Duration;
use tokio::sync::{oneshot, watch};
use work_client::WorkspaceClient;
use work_core::api::{ModelStreamRequest as Call, ProviderModelRef};

#[derive(Deserialize)]
#[serde(
    tag = "capability",
    content = "arguments",
    deny_unknown_fields,
    rename_all_fields = "camelCase"
)]
pub(crate) enum Op {
    #[serde(rename = "desktop.models.capabilities")]
    Capabilities {},
    #[serde(rename = "desktop.models.list")]
    List {},
    #[serde(rename = "desktop.models.stream")]
    Stream {
        model: Model,
        revision: String,
        prompt: String,
        max_output_tokens: u64,
        max_total_tokens: u64,
        max_cost_micros: Option<u64>,
    },
    #[serde(rename = "desktop.models.read")]
    Read { stream: String, offset: usize },
    #[serde(rename = "desktop.models.cancel")]
    Cancel { stream: String },
}
impl Op {
    pub fn parse(name: &str, args: Value) -> Result<Self, String> {
        let op: Self = serde_json::from_value(json!({"capability":name,"arguments":args}))
            .map_err(|_| "模型服务参数无效。")?;
        let valid = match &op {
            Self::Stream {
                model,
                revision,
                prompt,
                max_output_tokens,
                max_total_tokens,
                max_cost_micros,
            } => {
                model.valid()
                    && work_plugin_api::is_digest(revision)
                    && !prompt.trim().is_empty()
                    && prompt.len() <= 8192
                    && !prompt
                        .chars()
                        .any(|c| c.is_control() && !matches!(c, '\n' | '\t'))
                    && (1..=8192).contains(max_output_tokens)
                    && *max_total_tokens <= 128_000
                    && *max_total_tokens >= *max_output_tokens + prompt.len() as u64 + 256
                    && max_cost_micros.is_none_or(|n| n <= 1_000_000_000)
            }
            Self::Read { stream, .. } | Self::Cancel { stream } => tools::is_id(stream),
            Self::List {} | Self::Capabilities {} => true,
        };
        if !valid {
            return Err("模型、用量预算或流标识无效。".into());
        }
        Ok(op)
    }
    pub fn review(&self) -> Option<String> {
        let Self::Stream {
            model,
            prompt,
            max_output_tokens,
            max_total_tokens,
            max_cost_micros,
            ..
        } = self
        else {
            return None;
        };
        let cost = max_cost_micros.map_or_else(
            || "未设置费用限制".into(),
            |n| format!("按已配置单价估算费用上限 {n} 微美元"),
        );
        Some(format!(
            "将以下内容发送给 {} / {}，仅生成文本，不使用工具。输出上限 {max_output_tokens} Token，总预算 {max_total_tokens} Token。{cost}。实际计费以供应商为准。\n\n{prompt}",
            model.provider, model.id
        ))
    }
    // Only mount-local opaque UUIDs cross the panel boundary. Resolve the
    // matching node stream after strict parsing, never accept a raw node ID.
    pub(crate) fn bind_stream(
        &mut self,
        streams: &std::collections::HashMap<String, Stream>,
        stale: &str,
    ) -> Result<Option<String>, String> {
        let key = self.stream().map(str::to_owned);
        if let Self::Read { stream, .. } | Self::Cancel { stream } = self {
            *stream = streams
                .get(stream)
                .filter(|s| s.live())
                .ok_or(stale)?
                .id
                .clone();
        }
        Ok(key)
    }
    fn stream(&self) -> Option<&str> {
        match self {
            Self::Read { stream, .. } | Self::Cancel { stream } => Some(stream),
            _ => None,
        }
    }
    pub(super) async fn run(
        self,
        client: WorkspaceClient,
        access: Access,
        admit: impl Future<Output = Result<(), String>>,
    ) -> Result<Reply, String> {
        let project = &access.project;
        let err = |_| "模型请求失败，检查模型、配置版本、服务和预算。";
        match self {
            Self::List {} | Self::Capabilities {} => {
                let catalog = client.provider_catalog().await.map_err(err)?;
                Ok(Reply::Value(project_catalog(
                    catalog,
                    access.limits.as_ref(),
                    matches!(self, Self::Capabilities {}),
                )))
            }
            Self::Stream {
                model,
                revision,
                prompt,
                max_output_tokens,
                max_total_tokens,
                max_cost_micros,
            } => {
                let request = Call::Start {
                    model: ProviderModelRef {
                        provider: model.provider,
                        id: model.id,
                    },
                    revision,
                    prompt,
                    max_output_tokens,
                    max_total_tokens,
                    max_cost_micros,
                };
                admit.await?;
                let reply = client.model_stream(project, request).await.map_err(err)?;
                let id = reply["stream"]
                    .as_str()
                    .ok_or("节点未返回模型流标识。")?
                    .to_string();
                Ok(Reply::Model(Stream::new(id, client, access)))
            }
            Self::Read { stream, offset } => client
                .model_stream(project, Call::Read { stream, offset })
                .await
                .map(Reply::Value)
                .map_err(|_| "模型流不可用或游标无效。".into()),
            Self::Cancel { stream } => client
                .model_stream(project, Call::Cancel { stream })
                .await
                .map(Reply::Value)
                .map_err(|_| "模型流已结束。".into()),
        }
    }
}

pub(crate) struct Stream {
    pub id: String,
    _stop: oneshot::Sender<()>,
    task: tokio::task::JoinHandle<()>,
}
impl Stream {
    pub fn live(&self) -> bool {
        !self.task.is_finished()
    }
    fn new(id: String, client: WorkspaceClient, access: Access) -> Self {
        let (stop, mut dropped) = oneshot::channel();
        let stream = id.clone();
        let task = tokio::spawn(async move {
            let mut nav: watch::Receiver<()> = access.changed.clone();
            let limit = tokio::time::sleep(Duration::from_secs(150));
            tokio::pin!(limit);
            loop {
                tokio::select! {
                    _=&mut dropped=>break,
                    _=nav.changed()=>break,
                    ()=&mut limit=>break,
                    ()=tokio::time::sleep(Duration::from_millis(500))=>{
                        let check=access.clone();
                        if !matches!(tokio::task::spawn_blocking(move||check.grant().map(drop)).await,Ok(Ok(()))){break;}
                    }
                }
            }
            let _ = client
                .model_stream(&access.project, Call::Cancel { stream })
                .await;
        });
        Self {
            id,
            _stop: stop,
            task,
        }
    }
}

// Leave room in the bounded panel reply for the revision and envelope.
const CATALOG_BYTES: usize = 48_000;
fn project_catalog(
    catalog: work_core::api::ProviderCatalog,
    limits: Option<&work_plugin_api::Limits>,
    details: bool,
) -> Value {
    let mut models = Vec::new();
    let mut size = 0;
    for provider in catalog
        .providers
        .into_iter()
        .filter_map(|entry| entry.definition)
    {
        for item in provider.models {
            let mut model = json!({"provider":provider.id,"id":item.id});
            if limits
                .is_some_and(|l| !l.allows("desktop.models.stream", "", &json!({"model":model})))
            {
                continue;
            }
            if details {
                model["text"] = json!(item.input.map(|modes| modes.iter().any(|s| s == "text")));
                model["reasoning"] = json!(item.reasoning);
                model["contextWindow"] = json!(item.context_window);
                model["maxTokens"] = json!(item.max_tokens);
            }
            size += model.to_string().len() + 1;
            if size > CATALOG_BYTES {
                return json!({"models":models,"revision":catalog.revision,"truncated":true});
            }
            models.push(model);
        }
    }
    json!({"models":models,"revision":catalog.revision,"truncated":false})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn model_metadata_is_explicit_bounded_and_never_exposes_provider_configuration() {
        let name = "desktop.models.capabilities";
        assert!(Op::parse(name, json!({"project":"other"})).is_err());
        assert!(Op::parse(name, json!({})).is_ok());
        let catalog = |rows: Value| {
            serde_json::from_value(json!({"revision":"fixture","providers":[{"id":"p","definition":{"id":"p","api":"openai-completions","baseUrl":"https://example.invalid","models":rows},"configured":true,"configKeyPresent":false,"storedCredential":"none","diagnostic":"omitted"}]})).unwrap()
        };
        let rows = json!([{"id":"a","name":"internal","input":["text","image"],"reasoning":true,"maxTokens":4096,"contextWindow":16384},{"id":"b"}]);
        let allowed =
            serde_json::from_value(json!({"models":[{"provider":"p","id":"a"}]})).unwrap();
        assert_eq!(
            project_catalog(catalog(rows.clone()), Some(&allowed), false)["models"],
            json!([{"provider":"p","id":"a"}])
        );
        assert_eq!(
            project_catalog(catalog(rows.clone()), Some(&allowed), true),
            json!({"models":[{"provider":"p","id":"a","text":true,"reasoning":true,"contextWindow":16384,"maxTokens":4096}],"revision":"fixture","truncated":false})
        );
        assert_eq!(
            project_catalog(catalog(rows), None, true)["models"][1],
            json!({"provider":"p","id":"b","text":null,"reasoning":null,"contextWindow":null,"maxTokens":null})
        );
        let huge = Value::Array((0..1000).map(|i| json!({"id":i.to_string()})).collect());
        let bounded = project_catalog(catalog(huge), None, true);
        assert_eq!(bounded["truncated"], true);
        assert!(bounded["models"].to_string().len() <= CATALOG_BYTES + 1);
    }
}

#[cfg(all(test, feature = "ui-tests"))]
#[path = "models/team_test.rs"]
mod team_test;
