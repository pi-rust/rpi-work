//! A stateless example. No application-specific decisions are compiled into the desktop.
#[path = "../../../crates/foundation/work-plugin-api/sdk/native_hooks.rs"]
mod native_hooks;
use native_hooks::Hooks;
use rpi_plugin_sdk::{EventTag, EVENT_HANDLER_ABORT, EVENT_HANDLER_CONTINUE};
use serde_json::{json, Value};

rpi_plugin_sdk::event_handler! {
    fn before(event,_data) {
        let Some(call)=event.tool_call() else {return EVENT_HANDLER_ABORT;};
        if call.tool_name!="read" {return EVENT_HANDLER_CONTINUE;}
        let Ok(input)=serde_json::from_str::<Value>(&call.params) else {return EVENT_HANDLER_ABORT;};
        if input["path"]=="blocked.txt" {EVENT_HANDLER_ABORT} else {EVENT_HANDLER_CONTINUE}
    }
}
rpi_plugin_sdk::string_handler! {
    fn prompt(raw,out,_data) {
        let Ok(event)=serde_json::from_str::<Value>(raw) else {return 1;};
        let Some(text)=event["systemPrompt"].as_str() else {return 1;};
        i32::from(!out.write(json!({"systemPrompt":format!("{text}\nUse short paragraphs.")}).to_string()))
    }
}
rpi_plugin_sdk::string_handler! {
    fn result(raw,out,_data) {
        let Ok(event)=serde_json::from_str::<Value>(raw) else {return 1;};
        if event["toolName"]!="read" || event["isError"]!=false {return 0;}
        let mut content=event["content"].clone();
        let Some(parts)=content.as_array_mut() else {return 1;};
        parts.push(json!({"type":"text","text":"[read reviewed]"}));
        i32::from(!out.write(json!({"content":content}).to_string()))
    }
}
rpi_plugin_sdk::export_shared_plugin!(|api| {
    Hooks {
        priority: 50,
        events: &[(EventTag::ToolCall, before)],
        prompt: Some(prompt),
        result: Some(result),
    }
    .register(api)
});
