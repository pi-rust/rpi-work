//! Reusable registration for a trusted native extension. Include this module in the plugin crate.
use rpi_plugin_sdk::{
    BeforeAgentStartFn, EventHandlerFn, EventTag, PluginApi, StbStringRef, ToolResultFn,
};
use std::ptr::null_mut;

#[derive(Default)]
pub struct Hooks<'a> {
    pub priority: i32,
    pub events: &'a [(EventTag, EventHandlerFn)],
    pub prompt: Option<BeforeAgentStartFn>,
    pub result: Option<ToolResultFn>,
}
impl Hooks<'_> {
    /// Fail registration if a required slot is unavailable. Every callback is stateless
    /// across shared sessions and gets its data from the current native event.
    pub fn register(self, api: &PluginApi) -> i32 {
        let Some(declare) = api.declare else {
            return -1;
        };
        let settings = serde_json::json!({"priority":self.priority}).to_string();
        let rc = declare(StbStringRef::from_str(&settings));
        if rc != 0 {
            return rc;
        }
        for &(tag, callback) in self.events {
            let Some(subscribe) = api.register_event_handler else {
                return -1;
            };
            let rc = subscribe(tag, callback, null_mut());
            if rc != 0 {
                return rc;
            }
        }
        if let Some(callback) = self.prompt {
            let Some(register) = api.register_before_agent_start else {
                return -1;
            };
            let rc = register(callback, rpi_plugin_sdk::callbacks::free_string, null_mut());
            if rc != 0 {
                return rc;
            }
        }
        if let Some(callback) = self.result {
            return rpi_plugin_sdk::register_tool_result(api, callback, null_mut());
        }
        0
    }
}
