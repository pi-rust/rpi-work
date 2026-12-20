//! Only the private desktop control route may use this API. No arbitrary
//! session command or plugin-selected transport is forwarded.
use super::{LocalError, LocalWorkspace, WorkspaceError, local, unsupported};
use serde_json::{Value, json};
use work_node_api::api::SessionToolRequest;

// Receipt lookup is additive. Version 1 hosts can expose the original
// three operations without implementing recovery.
fn supports_session_tools(host: &super::HostSession) -> bool {
    host.ready()["sessionToolsVersion"] == 1
        && [
            "list_session_tools",
            "call_session_tool",
            "cancel_session_tool",
        ]
        .iter()
        .all(|name| host.supports_command(name))
}

impl LocalWorkspace {
    pub async fn session_tool(
        &self,
        project: &str,
        id: &str,
        request: SessionToolRequest,
    ) -> Result<Value, WorkspaceError> {
        let lease = self.inner.lifecycle.read().await;
        let _read = self.native_read(id).await?;
        let service = self.project_service(project)?;
        let host = service
            .live_session(id)
            .await
            .ok_or_else(|| LocalError::NotFound("live session".into()))?;
        let generation = host.event_epoch().to_string();
        let invalid =
            || LocalError::InvalidInput("inactive session or invalid tool request".into());
        if !matches!(&request, SessionToolRequest::Cancel { .. }) {
            let session = self.get_session(id).await?;
            if session.archived
                || session.pending_resume
                || session.project_id.as_deref() != Some(project)
                || session.session_id != id
            {
                return Err(invalid().into());
            }
        }
        let supported = supports_session_tools(&host);
        let listing = matches!(&request, SessionToolRequest::List { .. });
        let (command, payload) = match request {
            SessionToolRequest::List { names } => {
                if names.is_empty()
                    || names.len() > 32
                    || names.iter().any(|n| !work_component_api::valid_id(n))
                {
                    return Err(invalid().into());
                }
                if !supported {
                    return Ok(json!({"supported":false,"tools":[],"truncated":false}));
                }
                ("list_session_tools", json!({"names": names}))
            }
            _ if !supported => return Err(unsupported("session tools", "native runtime")),
            SessionToolRequest::Call {
                generation: expected,
                call_id,
                name,
                schema_id,
                arguments,
            } => {
                if generation != expected
                    || !work_component_api::valid_id(&name)
                    || !arguments.is_object()
                    || arguments.to_string().len() > 16 * 1024
                {
                    return Err(invalid().into());
                }
                self.prepare_live_prompt(&service, &host, id).await?;
                (
                    "call_session_tool",
                    json!({"callId":call_id,"name":name,"schemaId":schema_id,"arguments":arguments}),
                )
            }
            SessionToolRequest::Status {
                generation: expected,
                call_id,
            } => {
                if generation != expected || !host.supports_command("get_session_tool_call") {
                    return Err(invalid().into());
                }
                ("get_session_tool_call", json!({"callId":call_id}))
            }
            SessionToolRequest::Cancel {
                generation: expected,
                call_id,
            } => {
                if generation != expected {
                    return Err(invalid().into());
                }
                ("cancel_session_tool", json!({"callId":call_id}))
            }
        };
        let _command = self.track_native_command(&service.config.project)?;
        drop(lease);
        let _control = if command == "call_session_tool" {
            self.inner.controls.admit(id)?
        } else {
            None
        };
        let response = host
            .send(work_node_api::api::payload_with_type(command, payload))
            .await
            .map_err(|_| LocalError::Initialization("session tool outcome unknown".into()))?;
        let mut result: Value = Self::command_result(
            command,
            local(serde_json::from_value(response).map_err(LocalError::from))?,
        )?;
        if !result.is_object() || result.to_string().len() > 60 * 1024 {
            return Err(invalid().into());
        }
        if listing {
            result["generation"] = json!(generation);
            result["supported"] = json!(true);
        }
        Ok(result)
    }
}

#[test]
fn panel_tools_are_never_public_session_commands() {
    for name in [
        "call_session_tool",
        "cancel_session_tool",
        "list_session_tools",
        "get_session_tool_call",
    ] {
        assert!(!super::command_allowlist::allowed_commands().any(|cmd| cmd == name));
    }
}
