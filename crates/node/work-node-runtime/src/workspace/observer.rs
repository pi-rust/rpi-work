//! Recover the in-flight part of a desktop transcript from the owner's retained events.
use std::collections::HashMap;

use rpi_extcore::host::BufferedEvent;
use work_node_api::api::SnapshotEvent;

pub(super) fn live_events(history: Vec<BufferedEvent>, through: u64) -> Vec<SnapshotEvent> {
    let mut assistant = None;
    let mut assistant_finished = false;
    let mut tools = HashMap::new();
    for event in history
        .into_iter()
        .rev()
        .filter(|event| event.seq <= through)
    {
        let kind = event.value["type"].as_str();
        let assistant_message =
            matches!(event.value["message"]["role"].as_str(), Some("assistant"));
        match kind {
            Some("agent_start" | "agent_settled" | "host_closed") => break,
            Some("message_end") if assistant_message => assistant_finished = true,
            Some("message_start" | "message_update")
                if assistant_message && !assistant_finished =>
            {
                if assistant.is_none() {
                    assistant = Some(event);
                }
            }
            Some("tool_execution_start" | "tool_execution_update" | "tool_execution_end") => {
                if let Some(id) = event.value["toolCallId"].as_str() {
                    let unfinished = kind != Some("tool_execution_end");
                    tools
                        .entry(id.to_owned())
                        .or_insert_with(|| unfinished.then_some(event));
                }
            }
            _ => {}
        }
    }
    let mut live: Vec<_> = assistant
        .into_iter()
        .chain(tools.into_values().flatten())
        .collect();
    live.sort_unstable_by_key(|event| event.seq);
    live.into_iter()
        .map(|event| SnapshotEvent {
            seq: event.seq,
            event: event.value,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn event(seq: u64, kind: &str, args: Value) -> BufferedEvent {
        let mut value = args;
        value["type"] = json!(kind);
        BufferedEvent { seq, value }
    }

    #[test]
    fn recovers_only_active_rows_at_the_snapshot_boundary() {
        let history = vec![
            event(1, "agent_start", json!({})),
            event(
                2,
                "message_update",
                json!({"message":{"role":"assistant","content":"old"}}),
            ),
            event(
                3,
                "message_end",
                json!({"message":{"role":"assistant","content":"old"}}),
            ),
            event(4, "tool_execution_start", json!({"toolCallId":"finished"})),
            event(5, "tool_execution_end", json!({"toolCallId":"finished"})),
            event(6, "tool_execution_start", json!({"toolCallId":"active"})),
            event(7, "message_start", json!({"message":{"role":"assistant"}})),
            event(
                8,
                "message_update",
                json!({"message":{"role":"assistant","content":"current"}}),
            ),
            event(9, "tool_execution_update", json!({"toolCallId":"active"})),
            event(10, "message_end", json!({"message":{"role":"assistant"}})),
            event(11, "agent_settled", json!({})),
        ];
        let live = live_events(history.clone(), 9);
        assert_eq!(
            live.iter().map(|event| event.seq).collect::<Vec<_>>(),
            [8, 9]
        );
        assert!(live_events(history, 11).is_empty());
    }
}
