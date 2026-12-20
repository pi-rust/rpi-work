//! A hook can modify only the field selected by the native caller, never routing or policy.
use super::Manager;
use serde_json::{Value, json};

pub const OBSERVE: &str = "background.hooks.observe";
pub const INTERCEPT: &str = "background.hooks.intercept";
pub const TRANSFORM: &str = "background.hooks.transform";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Hook {
    SessionCreated,
    SessionChanged,
    AgentBeforeStart,
    ModelBeforeRequest,
    ModelAfterResponse,
    ToolBeforeExecute,
    ToolAfterExecute,
    ToolResult,
    TurnBeforeFinish,
    ContextBeforeCompact,
    ContextAfterCompact,
    AgentError,
}
impl Hook {
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::SessionCreated => "session.created",
            Self::SessionChanged => "session.changed",
            Self::AgentBeforeStart => "agent.beforeStart",
            Self::ModelBeforeRequest => "model.beforeRequest",
            Self::ModelAfterResponse => "model.afterResponse",
            Self::ToolBeforeExecute => "tool.beforeExecute",
            Self::ToolAfterExecute => "tool.afterExecute",
            Self::ToolResult => "tool.result",
            Self::TurnBeforeFinish => "turn.beforeFinish",
            Self::ContextBeforeCompact => "context.beforeCompact",
            Self::ContextAfterCompact => "context.afterCompact",
            Self::AgentError => "agent.error",
        }
    }
    fn gate(self) -> bool {
        matches!(
            self,
            Self::AgentBeforeStart | Self::ModelBeforeRequest | Self::ToolBeforeExecute
        )
    }
    fn writable(self) -> bool {
        self.gate() || matches!(self, Self::ToolResult | Self::ModelAfterResponse)
    }
}

impl Manager {
    pub(super) async fn hook(
        &mut self,
        id: &str,
        event: Hook,
        input: Value,
        context: Value,
    ) -> Result<Value, String> {
        drop(self.authorize(id, OBSERVE)?);
        let transform = event.writable() && self.permits(id, TRANSFORM);
        let intercept = event.gate() && self.permits(id, INTERCEPT);
        self.activate(id).await?;
        let result=self.dispatch(id,json!({"kind":"hook","name":event.name(),"input":input,"context":context,"transform":transform,"intercept":intercept})).await?;
        if intercept && result["deny"] == true {
            return Err(format!("Plugin denied {}", event.name()));
        }
        if transform && let Some(next) = result.get("value") {
            if next.to_string().len() > 16 * 1024
                || (input.is_string() && !next.is_string())
                || (input.is_object() && !next.is_object())
            {
                return Err("Invalid hook output".into());
            }
            return Ok(next.clone());
        }
        Ok(input)
    }
}
