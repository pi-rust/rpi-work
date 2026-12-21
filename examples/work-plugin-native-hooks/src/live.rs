//! Optional live-tool example using the matching native SDK, built separately.
#[path = "../../../crates/foundation/work-plugin-api/sdk/native_agent.rs"]
mod native_agent;
#[path = "../../../crates/foundation/work-plugin-api/sdk/native_live.rs"]
mod native_live;
use native_agent::{Agent, Event};
use native_live::{Callbacks, LiveTool};
use rpi_plugin_sdk::{
    handles::ToolHandles, LiveToolSchema, StbString, StepHandle, StepResult, ToolPartialCb,
};
use serde_json::{json, Value};
use std::sync::{atomic::Ordering, Mutex};

// Per-call state contains only a character count. Neither user input nor the
// host context is retained after execute returns.
static CALLS: ToolHandles<Option<usize>> = ToolHandles::new();
rpi_plugin_sdk::execute_handler! {
    fn execute(_id, params) {
        let length = serde_json::from_str::<Value>(&params.to_string_lossy()).ok()
            .and_then(|args| args["text"].as_str().map(|s|s.chars().count()));
        CALLS.insert(length)
    }
}
extern "C" fn poll(handle: StepHandle, _: Option<ToolPartialCb>, _: StepHandle) -> StepResult {
    rpi_plugin_sdk::guard_or(StepResult::err(StbString::empty()), || {
        let count = CALLS
            .get(handle)
            .filter(|call| !call.cancelled.load(Ordering::Acquire))
            .and_then(|call| *call.lock());
        match count {
            Some(n) => StepResult::done(StbString::from_string(
                json!({"content":[{"type":"text","text":n.to_string()}]}).to_string(),
            )),
            None => StepResult::err(StbString::from_string("Invalid or cancelled count".into())),
        }
    })
}
extern "C" fn cancel(handle: StepHandle) {
    CALLS.cancel(handle);
}
extern "C" fn destroy(handle: StepHandle) {
    drop(CALLS.remove(handle));
}

// A short-lived example. Tighten the text limit after the first agent
// run, then retire the tool after the second. Each registration has its
// own budget and token, even when the library is loaded by a shared host.
struct Counter(Mutex<State>);
struct State {
    tool: LiveTool,
    runs: u8,
}
impl State {
    fn refresh(&mut self) -> Result<(), i32> {
        if self.runs >= 2 {
            return self.tool.withdraw().map(|_| ());
        }
        let limit = if self.runs == 0 { 256 } else { 32 };
        let parameters = json!({"type":"object","required":["text"],"additionalProperties":false,
            "properties":{"text":{"type":"string","maxLength":limit}}})
        .to_string();
        self.tool.publish(LiveToolSchema {
            name: "work_text_count",
            description: "Count Unicode scalar values in text",
            parameters: &parameters,
        })
    }
}
impl Agent for Counter {
    fn observe(&self, event: Event) {
        let mut state = self.0.lock().unwrap();
        match event {
            Event::Started => (),
            Event::Settled => state.runs = state.runs.saturating_add(1),
            Event::Closing => state.runs = 2,
            _ => return,
        }
        if let Err(code) = state.refresh() {
            eprintln!("work_text_count refresh failed ({code})");
        }
    }
    fn approve(&self, name: &str, input: &Value) -> bool {
        if name != "work_text_count" {
            return true;
        }
        let state = self.0.lock().unwrap();
        let limit = match state.runs {
            0 => 256,
            1 => 32,
            _ => return false,
        };
        input["text"]
            .as_str()
            .is_some_and(|s| s.chars().count() <= limit)
    }
}
rpi_plugin_sdk::export_shared_plugin!(|api| {
    let callbacks = Callbacks {
        execute,
        poll,
        cancel,
        destroy,
    };
    let tool = match LiveTool::new(api, callbacks) {
        Ok(tool) => tool,
        Err(code) => {
            eprintln!("Live tools unavailable ({code})");
            return code;
        }
    };
    native_agent::register(api, Counter(Mutex::new(State { tool, runs: 0 })))
});
