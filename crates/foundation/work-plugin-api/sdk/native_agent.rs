//! Registration-scoped Rust callbacks. Include alongside native_hooks.rs.
//! Only ToolCall is a veto. Lifecycle and provider events are notifications.
use rpi_plugin_sdk::{
    handles::ToolHandles, EventTag as Tag, PluginApi, StepHandle, EVENT_HANDLER_ABORT,
    EVENT_HANDLER_CONTINUE, EVENT_HANDLER_ERROR,
};
use serde_json::Value;
use std::sync::{atomic::Ordering, Arc};

#[derive(Debug, PartialEq, Eq)]
pub enum Event {
    Started,
    Changed,
    Closing,
    BeforeCompact,
    Compacted,
    BeforeRequest { provider: String, model: String },
    AfterResponse { stop_reason: Option<String> },
    ToolFinished { name: String, failed: bool },
    TurnFinished { outcome: Option<String> },
    Settled,
}

pub trait Agent: Send + Sync + 'static {
    fn observe(&self, event: Event);
    /// Returning true leaves the runtime's other checks in place.
    fn approve(&self, name: &str, arguments: &Value) -> bool;
}

// Opaque, never reused handles. The same library may serve concurrent sessions.
static REGISTRATIONS: ToolHandles<Arc<dyn Agent>> = ToolHandles::new();

fn metadata(tag: Tag, raw: &str) -> Option<Event> {
    // Provider payloads can include credentials and full messages. Do not relay
    // the original object, even when a field is missing or the payload is invalid.
    let value: Value = serde_json::from_str(raw).ok()?;
    let text = |key: &str| value[key].as_str().map(str::to_owned);
    match tag {
        Tag::BeforeProviderRequest => Some(Event::BeforeRequest {
            provider: text("provider")?,
            model: text("model")?,
        }),
        Tag::AfterProviderResponse => Some(Event::AfterResponse {
            stop_reason: text("stopReason"),
        }),
        Tag::TurnEndPayload => Some(Event::TurnFinished {
            outcome: text("outcome"),
        }),
        _ => None,
    }
}

rpi_plugin_sdk::event_handler! {
    fn dispatch(view, handle) {
        let Some(entry) = REGISTRATIONS.get(handle) else { return EVENT_HANDLER_ERROR; };
        if entry.cancelled.load(Ordering::Acquire) { return EVENT_HANDLER_ERROR; }
        let agent = Arc::clone(&entry.lock());
        let event = match view.tag() {
            Tag::ToolCall => {
                let Some(call) = view.tool_call() else { return EVENT_HANDLER_ABORT; };
                let Ok(args) = serde_json::from_str::<Value>(&call.params) else { return EVENT_HANDLER_ABORT; };
                return if args.is_object() && agent.approve(&call.tool_name, &args)
                    && !entry.cancelled.load(Ordering::Acquire) {
                    EVENT_HANDLER_CONTINUE
                } else { EVENT_HANDLER_ABORT };
            }
            Tag::ToolExecutionEnd => view.tool_result().map(|r| Event::ToolFinished {name:r.tool_name, failed:r.is_error}),
            Tag::SessionStart => Some(Event::Started),
            Tag::SessionInfoChanged => Some(Event::Changed),
            Tag::SessionBeforeCompact => Some(Event::BeforeCompact),
            Tag::SessionCompact => Some(Event::Compacted),
            Tag::SessionShutdown => Some(Event::Closing),
            Tag::AgentSettled => Some(Event::Settled),
            tag => view.data_text().and_then(|raw|metadata(tag, &raw)),
        };
        if let Some(event) = event { agent.observe(event); }
        EVENT_HANDLER_CONTINUE
    }
}

extern "C" fn stop(handle: StepHandle) {
    REGISTRATIONS.cancel(handle);
}
extern "C" fn finish(handle: StepHandle) -> i32 {
    rpi_plugin_sdk::guard_or(EVENT_HANDLER_ERROR, || {
        drop(REGISTRATIONS.remove(handle));
        EVENT_HANDLER_CONTINUE
    })
}

/// Install from the SDK entrypoint. Propagate any error to the native loader.
pub fn register(api: &PluginApi, agent: impl Agent) -> i32 {
    let (Some(lifecycle), Some(subscribe)) =
        (api.register_plugin_lifecycle, api.register_event_handler)
    else {
        return -1;
    };
    let handle = REGISTRATIONS.insert(Arc::new(agent));
    let result = lifecycle(stop, finish, handle);
    if result != 0 {
        finish(handle);
        return result;
    }
    for tag in [
        Tag::ToolCall,
        Tag::ToolExecutionEnd,
        Tag::BeforeProviderRequest,
        Tag::AfterProviderResponse,
        Tag::TurnEndPayload,
        Tag::AgentSettled,
        Tag::SessionStart,
        Tag::SessionInfoChanged,
        Tag::SessionBeforeCompact,
        Tag::SessionCompact,
        Tag::SessionShutdown,
    ] {
        let result = subscribe(tag, dispatch, handle);
        if result != 0 {
            // The loader owns finish even when a later subscription fails.
            stop(handle);
            return result;
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use rpi_plugin_sdk::StablePluginEvent;
    use std::sync::atomic::AtomicUsize;
    struct Count(Arc<AtomicUsize>);
    impl Agent for Count {
        fn observe(&self, _: Event) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
        fn approve(&self, _: &str, _: &Value) -> bool {
            false
        }
    }
    #[test]
    fn shared_library_shutdown_retires_only_its_own_callbacks() {
        let count = Arc::new(AtomicUsize::new(0));
        let add = || REGISTRATIONS.insert(Arc::new(Count(count.clone())));
        let first = add();
        let other = add();
        let deliver =
            |handle| dispatch(StablePluginEvent::empty(Tag::SessionBeforeCompact), handle);
        assert_eq!(deliver(first), 0);
        stop(first);
        assert_ne!(deliver(first), 0);
        assert_eq!(finish(first), 0);
        assert_ne!(deliver(first), 0);
        assert_eq!(deliver(other), 0);
        assert_eq!(count.load(Ordering::SeqCst), 2);
        finish(other);
    }
    #[test]
    fn cancellation_during_tool_review_overrides_a_late_approval() {
        use rpi_plugin_sdk::{StbString, StbStringRef};
        struct Review(Arc<AtomicUsize>);
        impl Agent for Review {
            fn observe(&self, _: Event) {}
            fn approve(&self, _: &str, _: &Value) -> bool {
                stop(self.0.load(Ordering::Acquire) as StepHandle);
                true
            }
        }
        let key = Arc::new(AtomicUsize::new(0));
        let handle = REGISTRATIONS.insert(Arc::new(Review(key.clone())));
        key.store(handle as usize, Ordering::Release);
        let borrowed = |s: &'static str| {
            let text = StbStringRef::from_str(s);
            StbString {
                ptr: text.ptr.cast_mut(),
                len: text.len,
            }
        };
        let event = |input| {
            StablePluginEvent::tool_call(
                Tag::ToolCall,
                borrowed("call"),
                borrowed("read"),
                borrowed(input),
            )
        };
        assert_eq!(dispatch(event("[]"), handle), EVENT_HANDLER_ABORT);
        assert_eq!(dispatch(event("{}"), handle), EVENT_HANDLER_ABORT);
        assert_eq!(dispatch(event("{}"), handle), EVENT_HANDLER_ERROR);
        finish(handle);
    }

    #[test]
    fn provider_metadata_discards_secrets_messages_and_malformed_payloads() {
        assert_eq!(
            metadata(
                Tag::BeforeProviderRequest,
                r#"{"provider":"p","model":"m","apiKey":"private","headers":{"x":"private"},"messages":["private"]}"#
            ),
            Some(Event::BeforeRequest {
                provider: "p".into(),
                model: "m".into()
            })
        );
        assert_eq!(metadata(Tag::BeforeProviderRequest, "{"), None);
        assert_eq!(
            metadata(
                Tag::AfterProviderResponse,
                r#"{"stopReason":"stop","content":"private"}"#
            ),
            Some(Event::AfterResponse {
                stop_reason: Some("stop".into())
            })
        );
    }
}
