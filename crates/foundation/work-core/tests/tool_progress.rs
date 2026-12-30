//! Offline replay of tool events, including optional fields from older hosts.
use serde_json::{Value, json};
use work_core::api::events::normalize_event;
use work_core::{ApplyResult, DelegateProgress, Event, MessageBlock, RunProjection};

fn apply(run: &mut RunProjection, seq: u64, kind: &str, data: &Value) -> ApplyResult {
    run.apply(Event {
        id: format!("{kind}-{seq}"),
        seq: Some(seq),
        kind: normalize_event(kind, data).unwrap(),
    })
}

fn start(run: &mut RunProjection, seq: u64, name: &str) {
    apply(
        run,
        seq,
        "tool_execution_start",
        &json!({"toolCallId":"call","toolName":name}),
    );
}

#[test]
fn late_events_cannot_overwrite_a_finished_call() {
    let mut run = RunProjection::new("session");
    start(&mut run, 1, "delegate_task");
    apply(
        &mut run,
        2,
        "tool_execution_end",
        &json!({"toolCallId":"call","result":{
            "content":"done","details":{"progressPercent":91}
        }}),
    );
    apply(
        &mut run,
        3,
        "tool_execution_update",
        &json!({"toolCallId":"call","partialResult":{
            "content":"late","details":{"progressPercent":4}
        }}),
    );
    apply(
        &mut run,
        4,
        "tool_execution_end",
        &json!({"toolCallId":"call","result":"late"}),
    );
    assert_eq!(
        run.delegate_progress("call"),
        Some(DelegateProgress::Reported(91))
    );
    assert!(matches!(&run.blocks[0], MessageBlock::ToolCall {output, ..} if output == "done"));
}

#[test]
fn structured_progress_follows_only_the_started_tool_and_ends_with_its_result() {
    use work_core::ToolProgress;
    let mut run = RunProjection::new("progress");
    start(&mut run, 1, "functions.subagent");
    for (seq, name, value, expected) in [
        (2, "subagent", json!(0), Some(0)),
        (3, "other", json!(85), Some(0)),
        (4, "subagent", json!(101), None),
        (5, "subagent", json!("25"), None),
        (6, "subagent", json!(35), Some(35)),
        (7, "subagent", json!(100), Some(100)),
    ] {
        apply(
            &mut run,
            seq,
            "tool_execution_update",
            &json!({"toolCallId":"call","toolName":name,"partialResult":{"content":"partial","details":{"progressPercent":value}}}),
        );
        assert_eq!(
            run.display_snapshot().tool_progress("call", "subagent"),
            expected.map(ToolProgress::Running)
        );
        assert_eq!(run.tool_progress("call", "other"), None);
        assert_eq!(run.delegate_progress("call"), None);
    }
    apply(
        &mut run,
        8,
        "tool_execution_end",
        &json!({"toolCallId":"call","toolName":"other","result":{"content":"wrong tool"}}),
    );
    assert_eq!(
        run.tool_progress("call", "subagent"),
        Some(ToolProgress::Running(100))
    );
    apply(
        &mut run,
        9,
        "tool_execution_end",
        &json!({"toolCallId":"call","result":{"content":"done","details":{"progressPercent":91}}}),
    );
    assert_eq!(
        run.tool_progress("call", "functions.subagent"),
        Some(ToolProgress::Final(91))
    );
    start(&mut run, 10, "read");
    apply(
        &mut run,
        11,
        "tool_execution_update",
        &json!({"toolCallId":"call","partialResult":{"content":"{\"progressPercent\":50}","details":{"kind":"rpi-delegation-progress","progressPercent":65}}}),
    );
    assert_eq!(run.tool_progress("call", "read"), None);
    assert_eq!(run.tool_progress("call", "subagent"), None);
}
