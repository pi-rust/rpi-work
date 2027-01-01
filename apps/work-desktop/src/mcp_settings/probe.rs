//! One user-requested, stateless check. Never load an adapter, start a
//! process, forward a header, follow a redirect or accept an arbitrary method.
use crate::shell::mcp_config::{http_url, parse_endpoint, review::tool_name};
use reqwest::{Client, Response, StatusCode, Url, header};
use serde_json::{Value, json};
use std::{collections::BTreeSet, time::Duration};

// Limit the complete exchange and each JSON response independently.
const DEADLINE: Duration = Duration::from_secs(4);
const MAX_BODY: usize = 64 * 1024;
const MAX_TOOLS: usize = 64;
const FIRST_UNPRIVILEGED_PORT: u16 = 1024;
// Streamable HTTP version supported by the pinned rpi-mcp-core.
const VERSION: &str = "2025-06-18";

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Target(Url);

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Failure {
    Timeout,
    Connection,
    Unsupported,
    Invalid,
    Limit,
}

pub(super) type Outcome = Result<BTreeSet<String>, Failure>;

impl Target {
    pub(super) fn read(server: &Value) -> Option<Self> {
        if server.get("enabled").is_some_and(|v| v != true)
            || server
                .get("headers")
                .is_some_and(|v| !v.as_object().is_some_and(|fields| fields.is_empty()))
        {
            return None;
        }
        let input = http_url(server)?;
        let url = parse_endpoint(input)?;
        // Exact canonical spelling excludes DNS, userinfo, query parameters,
        // opaque paths, encoded credentials and alternate IP representations.
        if input != url.as_str()
            || url.scheme() != "http"
            || url.port()? < FIRST_UNPRIVILEGED_PORT
            || !matches!(url.host_str()?, "127.0.0.1" | "[::1]")
            || url.path() != "/mcp"
            || url.query().is_some()
        {
            return None;
        }
        Some(Self(url))
    }

    pub(super) async fn check(self) -> Outcome {
        tokio::time::timeout(DEADLINE, self.exchange())
            .await
            .map_err(|_| Failure::Timeout)?
    }

    async fn exchange(self) -> Outcome {
        let client = Client::builder()
            .no_proxy()
            .http1_only()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .no_gzip()
            .no_brotli()
            .no_deflate()
            .no_zstd()
            .build()
            .map_err(|_| Failure::Connection)?;
        let post = || {
            client
                .post(self.0.clone())
                .header(header::ACCEPT, "application/json, text/event-stream")
        };
        let response = post().json(&json!({
            "jsonrpc":"2.0", "id":1, "method":"initialize",
            "params":{"protocolVersion":VERSION,"capabilities":{},"clientInfo":{"name":"WorkrPi","version":env!("CARGO_PKG_VERSION")}}
        })).send().await.map_err(|_| Failure::Connection)?;
        let init = result(response, 1).await?;
        if init["protocolVersion"] != VERSION || !init["capabilities"]["tools"].is_object() {
            return Err(Failure::Unsupported);
        }
        if !["name", "version"].iter().all(|key| {
            init["serverInfo"][*key]
                .as_str()
                .is_some_and(|s| !s.is_empty())
        }) {
            return Err(Failure::Invalid);
        }
        let next = || post().header("MCP-Protocol-Version", VERSION);
        let ack = next()
            .json(&json!({"jsonrpc":"2.0","method":"notifications/initialized"}))
            .send()
            .await
            .map_err(|_| Failure::Connection)?;
        if ack.status() != StatusCode::ACCEPTED
            || ack.headers().contains_key("mcp-session-id")
            || ack.content_length() != Some(0)
        {
            return Err(Failure::Unsupported);
        }
        let response = next()
            .json(&json!({"jsonrpc":"2.0", "id":2, "method":"tools/list", "params":{}}))
            .send()
            .await
            .map_err(|_| Failure::Connection)?;
        names(result(response, 2).await?)
    }
}

async fn result(mut response: Response, id: u64) -> Result<Value, Failure> {
    if response.status() != StatusCode::OK
        || response.headers().contains_key("mcp-session-id")
        || response.headers().contains_key(header::CONTENT_ENCODING)
        || !response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.split(';').next())
            .is_some_and(|v| v.trim().eq_ignore_ascii_case("application/json"))
    {
        return Err(Failure::Unsupported);
    }
    if response
        .content_length()
        .is_some_and(|len| len > MAX_BODY as u64)
    {
        return Err(Failure::Limit);
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| Failure::Connection)? {
        if chunk.len() > MAX_BODY - bytes.len() {
            return Err(Failure::Limit);
        }
        bytes.extend_from_slice(&chunk);
    }
    // A success must be a single response to this request. Reject duplicate
    // envelope fields, mixed errors, notifications and server requests.
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Reply {
        jsonrpc: String,
        id: u64,
        result: Value,
    }
    if bytes.iter().find(|b| !b.is_ascii_whitespace()) != Some(&b'{') {
        return Err(Failure::Invalid);
    }
    let reply: Reply = serde_json::from_slice(&bytes).map_err(|_| Failure::Invalid)?;
    if reply.jsonrpc != "2.0" || reply.id != id || !reply.result.is_object() {
        return Err(Failure::Invalid);
    }
    Ok(reply.result)
}

fn names(result: Value) -> Outcome {
    if result.get("nextCursor").is_some() {
        return Err(Failure::Unsupported);
    }
    let tools = result["tools"].as_array().ok_or(Failure::Invalid)?;
    if tools.len() > MAX_TOOLS {
        return Err(Failure::Limit);
    }
    let mut names = BTreeSet::new();
    for tool in tools {
        let name = tool["name"]
            .as_str()
            .filter(|name| tool_name(name))
            .ok_or(Failure::Invalid)?;
        if tool["inputSchema"]["type"] != "object" || !names.insert(name.to_owned()) {
            return Err(Failure::Invalid);
        }
    }
    Ok(names)
}

#[cfg(test)]
#[path = "probe_tests.rs"]
mod tests;
