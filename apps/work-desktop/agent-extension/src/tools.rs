use desktop_tools_protocol::{Call, ENV, Request, TIMEOUT};
use rpi_plugin_sdk::{
    StableToolSchema, StbString, StepHandle, StepResult, ToolPartialCb, handles::ToolHandles,
};
use serde_json::{Value, json};
use std::{path::PathBuf, sync::atomic::Ordering, time::Instant};

pub(super) fn schema() -> StableToolSchema {
    StableToolSchema {
        name: StbString::from_string("desktop-tools".into()),
        description: StbString::from_string("Operate the current WorkrPi workbench. Call capabilities first for the action catalog, arguments, command IDs, and settings sections. Use files.open for project files, browser.reload for the embedded tab, resources.install for an installation review, and mcp.add to save a local HTTP MCP server. Report returned status accurately.".into()),
        parameters: StbString::from_string(json!({"type":"object","required":["action"],"properties":{"action":{"type":"string","description":"capabilities, or an action ID returned by capabilities"},"arguments":{"type":"object","description":"Named arguments from the action catalog"}},"additionalProperties":false}).to_string())
    }
}

struct Pending {
    call: Call,
    deadline: Instant,
}
static CALLS: ToolHandles<Result<Pending, String>> = ToolHandles::new();
fn submit(params: &str) -> Result<Pending, String> {
    let params: Value = serde_json::from_str(params).map_err(|_| "Invalid desktop tool input")?;
    let session = params[rpi_plugin_sdk::HOST_CONTEXT_KEY]["sessionId"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or("The runtime did not supply a desktop session ID")?;
    let action = params["action"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or("Missing action")?;
    let args = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| json!({}));
    if !args.is_object() {
        return Err("arguments must be an object".into());
    }
    let root = std::env::var_os(ENV)
        .map(PathBuf::from)
        .ok_or("This session is not connected to a WorkrPi desktop window")?;
    let call = Call::submit(&root, &Request::new(session, action, args))
        .map_err(|_| "WorkrPi desktop is unavailable")?;
    Ok(Pending {
        call,
        deadline: Instant::now() + TIMEOUT,
    })
}
rpi_plugin_sdk::execute_handler! {
    fn execute(_id, params) { CALLS.insert(submit(&params.to_string_lossy())) }
}
pub(super) const EXECUTE: rpi_plugin_sdk::ToolExecuteFn = execute;
pub(super) extern "C" fn poll(
    handle: StepHandle,
    _: Option<ToolPartialCb>,
    _: *mut std::ffi::c_void,
) -> StepResult {
    rpi_plugin_sdk::guard_or(StepResult::err(StbString::empty()), || {
        let result = (|| {
            let entry = CALLS.get(handle).ok_or("Unknown desktop call")?;
            if entry.cancelled.load(Ordering::Acquire) {
                return Err("Desktop call cancelled".to_string());
            }
            let state = entry.lock();
            let pending = state.as_ref().map_err(Clone::clone)?;
            match pending
                .call
                .reply()
                .map_err(|_| "Could not read desktop response")?
            {
                Some(reply) => reply.map(Some),
                None if Instant::now() >= pending.deadline => Err(
                    "No desktop receipt. Check the open session before retrying a change.".into(),
                ),
                None => Ok(None),
            }
        })();
        match result {
            Ok(Some(value)) => StepResult::done(StbString::from_string(
                json!({"content":[{"type":"text","text":value.to_string()}]}).to_string(),
            )),
            Ok(None) => StepResult::pending(StbString::empty()),
            Err(error) => StepResult::err(StbString::from_string(error)),
        }
    })
}
pub(super) extern "C" fn cancel(handle: StepHandle) {
    CALLS.cancel(handle);
    drop(CALLS.remove(handle));
}
pub(super) extern "C" fn destroy(handle: StepHandle) {
    drop(CALLS.remove(handle));
}
