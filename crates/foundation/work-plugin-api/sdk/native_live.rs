//! A single live tool owned by one registration. Include only with a native SDK
//! exposing register_tool_live, update_tool_live and unregister_tool_live.
use rpi_plugin_sdk::{
    register_tool_live, unregister_tool_live, update_tool_live, LiveToolSchema, PluginApi,
    ToolCancelFn, ToolDestroyFn, ToolExecuteFn, ToolPollFn, REGISTER_TOOL_LIVE_UNKNOWN_TOKEN,
    REGISTER_TOOL_LIVE_UNSUPPORTED,
};

#[derive(Clone, Copy)]
pub struct Callbacks {
    pub execute: ToolExecuteFn,
    pub poll: ToolPollFn,
    pub cancel: ToolCancelFn,
    pub destroy: ToolDestroyFn,
}

/// Keep the slot in a registration's state. Never share it between sessions.
pub struct LiveTool {
    api: PluginApi,
    token: Option<i32>,
    callbacks: Callbacks,
}
impl LiveTool {
    pub fn new(api: &PluginApi, callbacks: Callbacks) -> Result<Self, i32> {
        if api.register_tool_live.is_none()
            || api.unregister_tool_live.is_none()
            || api.user_data.is_null()
        {
            return Err(REGISTER_TOOL_LIVE_UNSUPPORTED);
        }
        Ok(Self {
            api: *api,
            token: None,
            callbacks,
        })
    }
    /// Replace the same name in one operation. Keep the last receipt if the
    /// host rejects the update or lacks its optional ABI slot.
    pub fn publish(&mut self, schema: LiveToolSchema<'_>) -> Result<(), i32> {
        if let Some(previous) = self.token {
            let next = update_tool_live(&self.api, previous, schema);
            if next > 0 {
                self.token = Some(next);
                return Ok(());
            }
            if next != REGISTER_TOOL_LIVE_UNKNOWN_TOKEN {
                return Err(next);
            }
            // A host revocation invalidates the old receipt. A fresh publication
            // goes through the current grant policy, including any new denial.
            self.token = None;
        }
        let c = self.callbacks;
        let token = register_tool_live(&self.api, schema, c.execute, c.poll, c.cancel, c.destroy);
        if token <= 0 {
            return Err(token);
        }
        self.token = Some(token);
        Ok(())
    }
    pub fn withdraw(&mut self) -> Result<bool, i32> {
        let Some(token) = self.token else {
            return Ok(false);
        };
        let code = unregister_tool_live(&self.api, token);
        if code != 0 && code != REGISTER_TOOL_LIVE_UNKNOWN_TOKEN {
            return Err(code);
        }
        self.token = None;
        Ok(code == 0)
    }
}
// Deliberately no host callback from Drop. Session teardown seals the owner,
// and lifecycle cleanup must never call back into a locked host.
