//! Only the private desktop control route may use this API. No arbitrary
//! session command or plugin-selected transport is forwarded.
use super::{LocalError, LocalWorkspace, WorkspaceError, local, unsupported};
use serde_json::{Value, json};
use work_node_api::api::{LiveAccessRequest, LiveAccessState, SessionToolRequest};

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

impl LocalWorkspace {
    /// Private desktop authority only. Never open a session to answer this request.
    pub async fn live_tool_access(
        &self,
        request: LiveAccessRequest,
    ) -> Result<LiveAccessState, WorkspaceError> {
        let id = &request.session;
        let invalid = || LocalError::InvalidInput("unverified or stale live tool access".into());
        let lease = self.inner.lifecycle.read().await;
        let _read = self.native_read(id).await?;
        let service = self.project_service(&request.project)?;
        let row = self.get_session(id).await?;
        if row.session_id != *id
            || row.project_id.as_deref() != Some(request.project.as_str())
            || row.archived
            || row.pending_resume
            || self.contains_agent_session(id)?
        {
            return Err(invalid().into());
        }
        let host = service.live_session(id).await.ok_or_else(invalid)?;
        let command = if request.change.is_some() {
            "set_live_tool_access"
        } else {
            "get_live_tool_access"
        };
        if !host.supports_command(command) {
            return Err(unsupported(command, "native runtime"));
        }
        let saved = service
            .resource_configuration(id)
            .await
            .map_err(super::resources::resource_error)?
            .ok_or_else(invalid)?;
        let observed = host
            .resource_state()
            .await
            .map_err(super::resources::resource_error)?;
        observed
            .verify(id, &saved.selection)
            .map_err(super::resources::resource_error)?;
        if observed.generation != request.host_id
            || !matches!(
                saved.selection.tools,
                rpi_extcore::resources::ResourceTools::Default {}
            )
            || !saved.observation.as_ref().is_some_and(|o| {
                o.generation == observed.generation
                    && o.binding == observed.binding
                    && o.session_id == *id
            })
            || service
                .resource_operations(id)
                .await
                .map_err(super::resources::resource_error)?
                .last()
                .is_some_and(|o| {
                    matches!(
                        o.status,
                        rpi_extcore::resources::ResourceOperationStatus::Blocked
                            | rpi_extcore::resources::ResourceOperationStatus::Pending
                    )
                })
        {
            return Err(invalid().into());
        }
        let _command = self.track_native_command(&service.config.project)?;
        let mut payload = json!({"type":command,"hostId":request.host_id,"sessionId":id});
        let _control = if let Some(change) = request.change {
            if change.names.is_empty()
                || change.names.len() > 128
                || change.names.iter().any(|n| n.is_empty() || n.len() > 128)
            {
                return Err(invalid().into());
            }
            payload["change"] = json!(change);
            self.inner.controls.admit(id)?
        } else {
            None
        };
        drop(lease);
        let response = host.send(payload).await.map_err(|_| {
            LocalError::Initialization(
                "live access outcome unknown, refresh before retrying".into(),
            )
        })?;
        let result: LiveAccessState = Self::command_result(
            command,
            local(serde_json::from_value(response).map_err(LocalError::from))?,
        )?;
        if result.host_id != request.host_id
            || result.session_id != *id
            || result.requests.len() > 128
        {
            return Err(invalid().into());
        }
        Ok(result)
    }
}

#[test]
fn panel_tools_are_never_public_session_commands() {
    for name in [
        "get_live_tool_access",
        "set_live_tool_access",
        "call_session_tool",
        "cancel_session_tool",
        "list_session_tools",
        "get_session_tool_call",
    ] {
        assert!(!super::command_allowlist::allowed_commands().any(|cmd| cmd == name));
    }
}
