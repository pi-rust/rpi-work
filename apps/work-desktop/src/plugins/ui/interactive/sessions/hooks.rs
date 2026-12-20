//! Hooks only see this archive's own approved panel operations and projected events.
use super::{Request, STALE, Scope, models};
use serde_json::{Value, json};
use work_host::plugins::background::{Command, hooks::Hook};

impl Scope {
    pub(super) async fn hook(
        &self,
        event: Hook,
        input: Value,
        context: Value,
    ) -> Result<Value, String> {
        let Some(client) = self.hooks.clone() else {
            return Ok(input);
        };
        if !matches!(self.changed.has_changed(), Ok(false)) {
            return Err(STALE.into());
        }
        let owner = self.owner.clone();
        let mut changed = self.changed.clone();
        let task = self.node.provider_request_runtime().spawn(async move {
            client
                .invoke(
                    &owner.plugin,
                    owner.revision,
                    &owner.digest,
                    Command::Hook {
                        event,
                        input,
                        context,
                    },
                )
                .await
        });
        let _abort = super::AbortOnDrop(task.abort_handle());
        tokio::select! {
            biased;
            _=changed.changed()=>Err(STALE.into()),
            result=task=>result.map_err(|_|"后台钩子中断。")?,
        }
    }

    pub(super) async fn before(
        &self,
        request: &mut Request,
        capability: &str,
        action: &str,
        mut args: Value,
    ) -> Result<(), String> {
        if self.hooks.is_none() {
            return Ok(());
        }
        let (event, field) = match request {
            Request::CallTool(_) => (Hook::ToolBeforeExecute, "arguments"),
            Request::Send { .. } => (Hook::AgentBeforeStart, "text"),
            Request::Model(models::Op::Stream { .. }) => (Hook::ModelBeforeRequest, "prompt"),
            _ => return Ok(()),
        };
        let input = args[field].take();
        args[field] = self
            .hook(
                event,
                input,
                json!({"action":action,"handle":request.handle()}),
            )
            .await?;
        *request = Request::parse(capability, args)?;
        if let Request::CallTool(call) = request {
            call.name = action.to_owned();
        }
        Ok(())
    }
    pub(super) async fn tool_result(&self, mut result: Value) -> Result<Value, String> {
        if self.hooks.is_some() && result["text"].is_string() {
            let metadata = json!({"callId":result["callId"],"isError":result["isError"],"truncated":result["truncated"]});
            self.hook(Hook::ToolAfterExecute, metadata.clone(), json!({}))
                .await?;
            let text = self
                .hook(Hook::ToolResult, result["text"].clone(), metadata)
                .await?;
            if text.as_str().is_none_or(|value| value.len() > 8192) {
                return Err("钩子结果过长。".into());
            }
            result["text"] = text;
        }
        Ok(result)
    }
    pub(super) async fn observe_hook(&self, handle: &str, event: &Value) {
        let topic = match event["kind"].as_str() {
            Some("turn_end") => Hook::TurnBeforeFinish,
            Some("compaction_progress") if event["active"] == true => Hook::ContextBeforeCompact,
            Some("compaction_progress") => Hook::ContextAfterCompact,
            Some("agent_settled") if event["failed"] == true => Hook::AgentError,
            Some("agent_start" | "agent_end" | "agent_settled") => Hook::SessionChanged,
            _ => return,
        };
        let _ = self
            .hook(topic, event.clone(), json!({"handle":handle}))
            .await;
    }
}
