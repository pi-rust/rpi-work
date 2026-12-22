//! Generic node-owned computer-use sessions and provider adapters.
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    env,
    io::{BufRead, BufReader, Write},
    process::{Command, Stdio},
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};

const PROJECT_FIELD: &str = "__workProject";
const MAX_RESPONSE_BYTES: usize = 64 * 1024;

pub(crate) trait Provider: Send + Sync {
    fn descriptor(&self) -> Value;
    fn create(&self, arguments: &Value) -> Result<Value, String>;
    fn status(&self, arguments: &Value) -> Result<Value, String>;
    fn observe(&self, arguments: &Value) -> Result<Value, String>;
    fn act(&self, arguments: &Value) -> Result<Value, String>;
    fn stop(&self, arguments: &Value) -> Result<Value, String>;
}

struct DeskDiveProvider {
    command: String,
}

impl DeskDiveProvider {
    fn configured() -> Self {
        Self {
            command: env::var("RPI_DESKDIVE_COMMAND").unwrap_or_else(|_| "deskdive".into()),
        }
    }

    fn available(&self) -> bool {
        Command::new(&self.command)
            .arg("--version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    }

    fn mcp(&self, method: &str, arguments: &Value) -> Result<Value, String> {
        let mut child = Command::new(&self.command)
            .arg("mcp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| format!("无法启动 DeskDive MCP：{error}"))?;
        let mut input = child.stdin.take().ok_or("DeskDive MCP 没有 stdin。")?;
        let mut output = BufReader::new(child.stdout.take().ok_or("DeskDive MCP 没有 stdout。")?);
        write_json_line(
            &mut input,
            &json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": {
                    "protocolVersion": "2025-06-18",
                    "capabilities": {},
                    "clientInfo": {"name": "WorkrPi", "version": env!("CARGO_PKG_VERSION")}
                }
            }),
        )?;
        let _ = read_json_response(&mut output, 1)?;
        write_json_line(
            &mut input,
            &json!({"jsonrpc":"2.0","method":"notifications/initialized","params":{}}),
        )?;
        write_json_line(
            &mut input,
            &json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": {"name": method, "arguments": arguments}
            }),
        )?;
        let result = read_json_response(&mut output, 2)?;
        let _ = child.kill();
        let _ = child.wait();
        Ok(result)
    }
}

impl Provider for DeskDiveProvider {
    fn descriptor(&self) -> Value {
        let available = self.available();
        json!({
            "id": "deskdive",
            "name": "DeskDive",
            "version": "external",
            "platforms": ["macos", "windows", "linux"],
            "capabilities": ["screen", "mouse", "keyboard", "voice", "mcp"],
            "available": available,
            "reason": if available { Value::Null } else { json!(format!("未找到可运行的 DeskDive：{}", self.command)) }
        })
    }

    fn create(&self, arguments: &Value) -> Result<Value, String> {
        if !self.available() {
            return Err(self.descriptor()["reason"]
                .as_str()
                .unwrap_or("DeskDive 不可用")
                .into());
        }
        self.mcp("session_resume", arguments)
    }

    fn status(&self, arguments: &Value) -> Result<Value, String> {
        if !self.available() {
            return Ok(self.descriptor());
        }
        self.mcp("session_status", arguments)
    }

    fn observe(&self, arguments: &Value) -> Result<Value, String> {
        if !self.available() {
            return Err(self.descriptor()["reason"]
                .as_str()
                .unwrap_or("DeskDive 不可用")
                .into());
        }
        self.mcp("desktop_observe", arguments)
    }

    fn act(&self, arguments: &Value) -> Result<Value, String> {
        if !self.available() {
            return Err(self.descriptor()["reason"]
                .as_str()
                .unwrap_or("DeskDive 不可用")
                .into());
        }
        self.mcp("desktop_act", arguments)
    }

    fn stop(&self, arguments: &Value) -> Result<Value, String> {
        if !self.available() {
            return Ok(json!({"stopped": true, "providerAvailable": false}));
        }
        self.mcp("session_stop", arguments)
    }
}

#[derive(Clone, Debug)]
struct Session {
    project: String,
    provider: String,
    mode: String,
    provider_handle: String,
}

pub(crate) struct RpiDiveService {
    providers: Vec<Arc<dyn Provider>>,
    sessions: Mutex<HashMap<String, Session>>,
}

impl RpiDiveService {
    pub(crate) fn open() -> Arc<Self> {
        Arc::new(Self {
            providers: vec![Arc::new(DeskDiveProvider::configured())],
            sessions: Mutex::new(HashMap::new()),
        })
    }

    pub(crate) fn handler(
        self: &Arc<Self>,
        capability: &'static str,
    ) -> work_component_api::host::Handler {
        let service = Arc::clone(self);
        Arc::new(move |args, local| service.call(capability, args, local))
    }

    fn call(&self, capability: &str, mut args: Value, local: bool) -> Result<Value, String> {
        if !local {
            return Err("rpidive 只允许本机节点调用。".into());
        }
        let project = args
            .as_object_mut()
            .and_then(|map| map.remove(PROJECT_FIELD))
            .and_then(|value| value.as_str().map(str::to_owned))
            .ok_or("缺少已绑定的项目上下文。")?;
        match capability {
            "node.rpidive.providers.list" => Ok(self.providers_list()),
            "node.rpidive.status" | "node.rpidive.session.get" => self.status(&project, &args),
            "node.rpidive.session.create" => self.create(&project, &args),
            "node.rpidive.session.stop" => self.stop(&project, &args),
            "node.rpidive.observe" => self.observe(&project, &args),
            "node.rpidive.act" => self.act(&project, &args),
            "node.rpidive.events.subscribe" => {
                Ok(json!({"subscription": format!("rpidive-{}", new_id())}))
            }
            _ => Err("未知的 rpidive 能力。".into()),
        }
    }

    fn providers_list(&self) -> Value {
        json!({"providers": self.providers.iter().map(|provider| provider.descriptor()).collect::<Vec<_>>() })
    }

    fn provider(&self, id: &str) -> Result<&Arc<dyn Provider>, String> {
        self.providers
            .iter()
            .find(|provider| provider.descriptor()["id"] == id)
            .ok_or_else(|| format!("Provider 不存在：{id}"))
    }

    fn create(&self, project: &str, args: &Value) -> Result<Value, String> {
        let provider_id = args
            .get("providerId")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
            .map(str::to_owned)
            .or_else(|| {
                self.providers.iter().find_map(|provider| {
                    let descriptor = provider.descriptor();
                    (descriptor["available"] == true)
                        .then(|| descriptor["id"].as_str().map(str::to_owned))
                        .flatten()
                })
            })
            .ok_or("当前节点没有可用的 rpidive Provider。")?;
        let provider = self.provider(&provider_id)?;
        if provider.descriptor()["available"] != true {
            return Err(provider.descriptor()["reason"]
                .as_str()
                .unwrap_or("Provider 不可用")
                .into());
        }
        let provider_result = provider.create(args)?;
        let provider_handle = provider_result
            .get("sessionId")
            .or_else(|| provider_result.get("id"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let session_id = format!("rpidive-{}", new_id());
        let mode = args
            .get("mode")
            .and_then(Value::as_str)
            .unwrap_or("dry-run")
            .to_owned();
        self.sessions
            .lock()
            .map_err(|_| "rpidive 会话服务已失效。")?
            .insert(
                session_id.clone(),
                Session {
                    project: project.into(),
                    provider: provider_id.clone(),
                    mode: mode.clone(),
                    provider_handle: provider_handle.clone(),
                },
            );
        Ok(
            json!({"sessionId":session_id,"providerId":provider_id,"providerSessionId":provider_handle,"mode":mode,"status":"ready","provider":provider_result}),
        )
    }

    fn session(&self, project: &str, args: &Value) -> Result<(String, Session), String> {
        let id = args
            .get("sessionId")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
            .ok_or("缺少 rpidive sessionId。")?;
        let session = self
            .sessions
            .lock()
            .map_err(|_| "rpidive 会话服务已失效。")?
            .get(id)
            .cloned()
            .ok_or("rpidive 会话不存在。")?;
        if session.project != project {
            return Err("rpidive 会话不属于当前项目。".into());
        }
        Ok((id.to_owned(), session))
    }

    fn status(&self, project: &str, args: &Value) -> Result<Value, String> {
        let Some(session_id) = args.get("sessionId").and_then(Value::as_str) else {
            return Ok(
                json!({"project":project,"providers":self.providers.iter().map(|provider| provider.descriptor()).collect::<Vec<_>>() }),
            );
        };
        let (_, session) = self.session(project, args)?;
        Ok(
            json!({"sessionId":session_id,"providerId":session.provider,"mode":session.mode,"status":self.provider(&session.provider)?.status(&json!({"sessionId":session.provider_handle}))?}),
        )
    }

    fn stop(&self, project: &str, args: &Value) -> Result<Value, String> {
        let (id, session) = self.session(project, args)?;
        let result = self
            .provider(&session.provider)?
            .stop(&json!({"sessionId":session.provider_handle}))?;
        self.sessions
            .lock()
            .map_err(|_| "rpidive 会话服务已失效。")?
            .remove(&id);
        Ok(json!({"sessionId":id,"stopped":true,"provider":result}))
    }

    fn observe(&self, project: &str, args: &Value) -> Result<Value, String> {
        let (_, session) = self.session(project, args)?;
        let mut arguments = args.clone();
        if let Some(object) = arguments.as_object_mut() {
            object.remove(PROJECT_FIELD);
        }
        if let Some(object) = arguments.as_object_mut() {
            object.insert("sessionId".into(), json!(session.provider_handle));
        }
        Ok(
            json!({"providerId":session.provider,"sessionId":args["sessionId"],"result":self.provider(&session.provider)?.observe(&arguments)?}),
        )
    }

    fn act(&self, project: &str, args: &Value) -> Result<Value, String> {
        if args.get("dryRun") != Some(&Value::Bool(true)) {
            return Err("rpidive 操作必须显式使用 dryRun=true。".into());
        }
        let (_, session) = self.session(project, args)?;
        let mut arguments = args.clone();
        if let Some(object) = arguments.as_object_mut() {
            object.remove(PROJECT_FIELD);
        }
        if let Some(object) = arguments.as_object_mut() {
            object.insert("sessionId".into(), json!(session.provider_handle));
        }
        Ok(
            json!({"providerId":session.provider,"sessionId":args["sessionId"],"dryRun":true,"result":self.provider(&session.provider)?.act(&arguments)?}),
        )
    }
}

fn write_json_line(input: &mut impl Write, value: &Value) -> Result<(), String> {
    serde_json::to_writer(&mut *input, value).map_err(|error| error.to_string())?;
    input.write_all(b"\n").map_err(|error| error.to_string())?;
    input.flush().map_err(|error| error.to_string())
}

fn read_json_response(reader: &mut impl BufRead, id: u64) -> Result<Value, String> {
    let mut line = String::new();
    loop {
        line.clear();
        if reader
            .read_line(&mut line)
            .map_err(|error| error.to_string())?
            == 0
        {
            return Err("DeskDive MCP 提前结束。".into());
        }
        if line.len() > MAX_RESPONSE_BYTES {
            return Err("DeskDive MCP 响应过大。".into());
        }
        let value: Value = match serde_json::from_str(&line) {
            Ok(value) => value,
            Err(_) => continue,
        };
        if value["id"] == id {
            if let Some(error) = value.get("error") {
                return Err(format!("DeskDive MCP 错误：{error}"));
            }
            return Ok(value.get("result").cloned().unwrap_or(Value::Null));
        }
    }
}

fn new_id() -> String {
    format!(
        "{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeProvider;
    impl Provider for FakeProvider {
        fn descriptor(&self) -> Value {
            json!({"id":"fake","available":true,"capabilities":["screen"]})
        }
        fn create(&self, _: &Value) -> Result<Value, String> {
            Ok(json!({"sessionId":"fake-session"}))
        }
        fn status(&self, _: &Value) -> Result<Value, String> {
            Ok(json!({"ready":true}))
        }
        fn observe(&self, arguments: &Value) -> Result<Value, String> {
            Ok(json!({"arguments":arguments}))
        }
        fn act(&self, arguments: &Value) -> Result<Value, String> {
            Ok(json!({"arguments":arguments}))
        }
        fn stop(&self, _: &Value) -> Result<Value, String> {
            Ok(json!({"stopped":true}))
        }
    }

    fn service() -> RpiDiveService {
        RpiDiveService {
            providers: vec![Arc::new(FakeProvider)],
            sessions: Mutex::new(HashMap::new()),
        }
    }

    #[test]
    fn sessions_are_project_bound_and_actions_require_dry_run() {
        let service = service();
        let created = service
            .call(
                "node.rpidive.session.create",
                json!({"__workProject":"a","providerId":"fake"}),
                true,
            )
            .unwrap();
        let session = created["sessionId"].as_str().unwrap();
        assert!(
            service
                .call(
                    "node.rpidive.observe",
                    json!({"__workProject":"b","sessionId":session}),
                    true
                )
                .is_err()
        );
        assert!(
            service
                .call(
                    "node.rpidive.act",
                    json!({"__workProject":"a","sessionId":session}),
                    true
                )
                .is_err()
        );
        let result = service
            .call(
                "node.rpidive.act",
                json!({"__workProject":"a","sessionId":session,"dryRun":true,"operation":"click"}),
                true,
            )
            .unwrap();
        assert_eq!(result["dryRun"], true);
        service
            .call(
                "node.rpidive.session.stop",
                json!({"__workProject":"a","sessionId":session}),
                true,
            )
            .unwrap();
        assert!(
            service
                .call(
                    "node.rpidive.status",
                    json!({"__workProject":"a","sessionId":session}),
                    true
                )
                .is_err()
        );
    }
}
