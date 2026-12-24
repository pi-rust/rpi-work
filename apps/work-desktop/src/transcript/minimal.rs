//! Per-turn presentation only. Keep the original row indices for history, search and diffs.
use super::{ActivityItem, Page, Row, Shell, question};
use crate::{icons::icon, shell::tool_timing};
use gpui::{Context, Div, Stateful, prelude::*};
use std::{collections::HashMap, time::Duration};
use work_core::{ConnectionState, RunPhase};
use work_viewmodel::conversation::tool_display;

#[derive(Default)]
pub(super) struct Fold {
    pub hidden: bool,
    pub header: Option<Summary>,
}

pub(super) struct Summary {
    key: String,
    pub(super) live: bool,
    expandable: bool,
    calls: usize,
    failed: bool,
    open: bool,
    elapsed: Option<String>,
}

fn turn_key(rows: &[Row], running: bool) -> String {
    let prefix = if running { "live-process" } else { "process" };
    format!("{prefix}/{}", rows[0].key())
}

fn tools(rows: &[Row]) -> impl DoubleEndedIterator<Item = &crate::shell::ToolView> {
    rows.iter()
        .flat_map(|row| match row {
            Row::Activity { items, .. } => items.as_slice(),
            _ => &[],
        })
        .filter_map(|item| match item {
            ActivityItem::Tool { block, .. } => Some(block),
            _ => None,
        })
}

/// Logical slots for one turn. The header and visible answer do not depend on
/// the disclosure state. Keep original indices for search and file actions.
struct MinimalTurn {
    answer: Option<usize>,
    first_activity: Option<usize>,
    calls: usize,
    failed: bool,
}

impl MinimalTurn {
    fn new(rows: &[Row]) -> Self {
        // An entry can produce multiple text parts. Only its final part owns
        // the reply actions. A trailing tool cannot replace visible text.
        let mut answer = None;
        for (index, row) in rows.iter().enumerate().rev() {
            match row {
                Row::Assistant { source, reply, .. } => {
                    if answer.is_some() && reply.is_some() {
                        break;
                    }
                    if !source.trim().is_empty() {
                        answer = Some(index);
                    }
                }
                _ if answer.is_some() && row.has_tools() => break,
                _ => {}
            }
        }
        let mut turn = Self {
            answer,
            first_activity: None,
            calls: 0,
            failed: false,
        };
        turn.first_activity = rows
            .iter()
            .enumerate()
            .position(|(i, row)| turn.is_activity(i, row));
        for tool in tools(rows) {
            turn.calls += 1;
            turn.failed |= tool.status == "failed";
        }
        turn
    }

    fn is_activity(&self, index: usize, row: &Row) -> bool {
        match row {
            Row::Activity { items, .. } => items.iter().any(|item| {
                !matches!(item, ActivityItem::Tool { block, .. } if question::is_answer_result(block))
            }),
            Row::Assistant { attachments, .. } => {
                self.answer.is_some_and(|start| index < start) && attachments.is_empty()
            }
            _ => false,
        }
    }

    fn header(&self, live: bool) -> Option<usize> {
        match (self.first_activity, self.answer) {
            (Some(first), Some(answer)) => Some(first.min(answer)),
            (Some(first), None) => Some(first),
            (None, answer) if live => answer,
            _ => None,
        }
    }
}

impl Shell {
    pub(super) fn process_folds(&self, page: &Page<'_>) -> Vec<Fold> {
        if !self.preferences.minimal_activity {
            return Vec::new();
        }
        let rows = page.rows;
        let mut folds: Vec<_> = rows.iter().map(|_| Fold::default()).collect();
        let timestamps: HashMap<_, _> = page
            .history
            .iter()
            .filter_map(|message| {
                Some((message["entryId"].as_str()?, message["timestamp"].as_u64()?))
            })
            .collect();
        let mut offset = 0;
        for turn in rows.chunk_by(|_, next| !next.starts_turn()) {
            let end = offset + turn.len();
            let latest = end == rows.len() && page.show_live;
            let live = latest && self.minimal_run_active();
            let model = MinimalTurn::new(turn);
            let key = turn_key(turn, live);
            let open = self.transcript.reading.is_open(self.session, &key, false);
            for (i, row) in turn.iter().enumerate() {
                if model.is_activity(i, row) {
                    let index = offset + i;
                    folds[index].hidden = !open
                        && self.transcript.search.active_row() != Some(index)
                        && page.highlight != Some(row.key());
                }
            }
            if let Some(first) = model.header(live) {
                let elapsed = (latest && !live)
                    .then(|| self.turn_duration_metric())
                    .flatten()
                    .map(|v| v.0)
                    .or_else(|| {
                        let Row::User {
                            entry_id: Some(id), ..
                        } = &turn[0]
                        else {
                            return None;
                        };
                        let last = turn
                            .get(model.answer?..)?
                            .iter()
                            .rev()
                            .find_map(Row::reply_target)?
                            .1
                            .entry_id
                            .as_deref()?;
                        let ms = timestamps
                            .get(last)?
                            .checked_sub(*timestamps.get(id.as_str())?)?;
                        (ms > 0).then(|| tool_timing::format_elapsed(Duration::from_millis(ms)))
                    });
                folds[offset + first].header = Some(Summary {
                    key,
                    live,
                    expandable: model.first_activity.is_some(),
                    open,
                    elapsed,
                    calls: model.calls,
                    failed: model.failed,
                });
            }
            offset = end;
        }
        folds
    }

    pub(in crate::shell) fn minimal_run_active(&self) -> bool {
        self.preferences.minimal_activity
            && self.session.is_some()
            && self.transcript.session == self.session
            && !self.transcript.user_history.browsing()
            && self.runtime.frame.as_ref().is_some_and(|frame| {
                frame.projection.connection == ConnectionState::Online
                    && !matches!(
                        frame.projection.phase,
                        RunPhase::Ready | RunPhase::Settled(_)
                    )
            })
    }

    fn append_call_count(&self, label: &mut String, calls: usize) {
        if calls > 0 {
            let unit = if calls == 1 {
                self.tr("次工具调用", "tool call")
            } else {
                self.tr("次工具调用", "tool calls")
            };
            label.push_str(&format!(" · {calls} {unit}"));
        }
    }

    fn process_label(&self, calls: usize, failed: bool) -> String {
        let mut label = self.tr("执行过程", "Activity").to_owned();
        self.append_call_count(&mut label, calls);
        if failed {
            label.push_str(self.tr(" · 有工具失败", " · Tool failure"));
        }
        label
    }

    pub(super) fn process_header(&self, summary: &Summary, cx: &Context<Self>) -> Stateful<Div> {
        if summary.live {
            return self.minimal_progress(Some(summary), cx);
        }
        let mut label = summary.elapsed.as_ref().map_or_else(
            || self.tr("执行过程", "Activity").to_owned(),
            |elapsed| format!("{} {elapsed}", self.tr("已用时", "Worked for")),
        );
        self.append_call_count(&mut label, summary.calls);
        let color = self.palette.muted;
        let button = self
            .activity_disclosure("process-summary", &summary.key, summary.open, cx)
            .debug_selector(|| "process-summary".into())
            .w_full()
            .child(self.text(label, 12., color).min_w_0().truncate())
            .child(icon(
                if summary.open {
                    "chevron-down"
                } else {
                    "chevron-right"
                },
                12.,
                color,
            ))
            .child(gpui::div().flex_1().h(gpui::px(1.)).bg(self.palette.line));
        self.navigation_tooltip(button, self.process_label(summary.calls, summary.failed))
    }

    pub(super) fn minimal_progress(
        &self,
        summary: Option<&Summary>,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let rows = &self.transcript.rows;
        let start = rows.iter().rposition(Row::starts_turn).unwrap_or(0);
        let turn = &rows[start..];
        let Some(frame) = self.runtime.frame.as_ref() else {
            return gpui::div().id("live-process");
        };
        let active = tools(turn).rev().find(|tool| tool.status == "running");
        let title = if !frame.dialogs.is_empty()
            || frame.projection.phase == RunPhase::AwaitingInput
        {
            self.tr("等待确认", "Waiting for input")
        } else if frame.projection.phase == RunPhase::Cancelling {
            self.tr("正在停止…", "Stopping…")
        } else if let Some(tool) = active {
            let name = &tool.name;
            if tool_display::is_shell(name) {
                self.tr("正在运行命令", "Running command")
            } else if tool_display::is_read(name) {
                self.tr("正在读取文件", "Reading file")
            } else if tool_display::is_file_change(name) {
                self.tr("正在编辑文件", "Editing file")
            } else if tool_display::is_search(name) {
                self.tr("正在搜索", "Searching")
            } else {
                name.as_str()
            }
        } else if matches!(turn.last(), Some(Row::Activity {items, ..}) if matches!(items.last(),Some(ActivityItem::Note { .. })))
        {
            self.tr("正在思考", "Thinking")
        } else {
            match frame.projection.phase {
                RunPhase::Text => self.tr("正在回复", "Responding"),
                RunPhase::AwaitingSettlement => self.tr("正在收尾", "Finishing"),
                _ => self.tr("正在处理", "Working"),
            }
        };
        let mut label = title.to_owned();
        if let Some(summary) = summary {
            self.append_call_count(&mut label, summary.calls);
        }
        let details = summary.filter(|s| s.expandable);
        let button = if let Some(s) = details {
            self.activity_disclosure("live-process", &s.key, s.open, cx)
        } else {
            gpui::div()
                .id("live-process")
                .flex()
                .items_center()
                .gap_2()
                .h(gpui::px(28.))
        };
        let button = button
            .debug_selector(|| "live-process".into())
            .max_w_full()
            .child(self.activity_progress_dot(self.tr("运行中", "Running")))
            .child(
                self.text(label, 12., self.palette.muted)
                    .min_w_0()
                    .truncate(),
            )
            .child(self.composer.turn_clock.clone())
            .when_some(details, |row, s| {
                row.child(icon(
                    if s.open {
                        "chevron-down"
                    } else {
                        "chevron-right"
                    },
                    12.,
                    self.palette.muted,
                ))
            });
        if let Some(s) = details {
            self.navigation_tooltip(button, self.process_label(s.calls, s.failed))
        } else {
            button
        }
    }
}

#[cfg(test)]
mod contract {
    use super::*;
    use crate::shell::present_rows;
    use serde_json::Value;

    #[test]
    fn minimal_turn_contract() {
        let cases: Vec<Value> = serde_json::from_str(include_str!(
            "../../../../tests/fixtures/minimal-turns.json"
        ))
        .unwrap();
        for case in cases {
            let rows = present_rows(
                &mut Default::default(),
                "fixture",
                case["messages"].as_array().unwrap(),
                &[],
                None,
                Default::default(),
                &[],
            );
            let turn = MinimalTurn::new(&rows);
            let visible = rows
                .iter()
                .enumerate()
                .filter_map(|(index, row)| match row {
                    Row::Assistant { source, .. } if !turn.is_activity(index, row) => {
                        Some(source.as_str())
                    }
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert_eq!(
                serde_json::json!(visible),
                case["visible"],
                "{}",
                case["name"]
            );
            assert_eq!(
                turn.header(false).is_some(),
                case["activity"].as_bool().unwrap()
            );
        }
    }
}

#[cfg(all(test, feature = "ui-tests"))]
mod tests {
    use super::*;
    use crate::data::{SessionFrame, Snapshot};
    use gpui::{AppContext, px};
    use serde_json::json;
    use std::{sync::Arc, time::Instant};
    use work_core::{MessageBlock, RunProjection, SettlementOutcome, ToolStatus};

    #[gpui::test]
    fn empty_live_minimal_progress_stays_above_the_composer(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            gpui_component::init(cx);
            crate::updates::Updates::initialize(vec![], cx);
        });
        let (_, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| Shell::new(Snapshot::fixture(), None, window.appearance(), cx));
            crate::prepare_node_view(&view, window, cx, false);
            crate::Workbench::root(view, window, cx)
        });
        cx.simulate_resize(gpui::size(px(1200.), px(840.)));
        let view = cx.update(|window, cx| {
            crate::Workbench::from_window(window, cx)
                .unwrap()
                .read(cx)
                .active()
        });
        cx.update(|_, cx| {
            view.update(cx, |shell, cx| {
                shell.preferences.minimal_activity = true;
                let mut projection = RunProjection::new("dark");
                projection.phase = RunPhase::Tool;
                shell.apply_frame(
                    shell.session.unwrap(),
                    SessionFrame {
                        session_id: "dark".into(),
                        history: Arc::new(Vec::new()),
                        message_page: Default::default(),
                        projection,
                        settlement: None,
                        access: None,
                        dialogs: vec![],
                        pending_resume: false,
                        event: "agent_start".into(),
                        tool_call_id: None,
                        thinking_boundary: None,
                        compaction_active: None,
                        output_tokens: None,
                        observed_at: Instant::now(),
                    },
                    cx,
                );
            })
        });
        cx.run_until_parked();
        let progress = cx.debug_bounds("live-process").unwrap();
        let composer = cx.update(|_, cx| view.read(cx).test_composer_bounds());
        assert!(progress.bottom() <= composer.top());
        assert!(composer.top() - progress.bottom() < px(96.));
    }

    #[gpui::test]
    fn minimal_turn_keeps_answers_and_file_changes_and_collapses_live_details(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(|cx| {
            gpui_component::init(cx);
            crate::updates::Updates::initialize(vec![], cx);
        });
        let (_, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| Shell::new(Snapshot::fixture(), None, window.appearance(), cx));
            crate::prepare_node_view(&view, window, cx, false);
            crate::Workbench::root(view, window, cx)
        });
        cx.simulate_resize(gpui::size(px(1200.), px(840.)));
        let view = cx.update(|window, cx| {
            crate::Workbench::from_window(window, cx)
                .unwrap()
                .read(cx)
                .active()
        });
        let frame = |live| {
            let mut projection = RunProjection::new("dark");
            let mut messages = vec![
                json!({"entryId":"q1","role":"user","content":"First question","timestamp":1000}),
                json!({"entryId":"a1","role":"assistant","content":[
                    {"type":"thinking","thinking":"checking input"},
                    {"type":"text","text":"I will update it"},
                    {"type":"toolCall","id":"edit1","name":"edit","arguments":{"path":"demo.rs"}}
                ]}),
                json!({"role":"toolResult","entryId":"result1","toolCallId":"edit1","toolName":"edit","isError":false,"content":"Updated"}),
                json!({"entryId":"end1","role":"assistant","content":"Updated demo.rs","timestamp":7000}),
                json!({"entryId":"q2","role":"user","content":"Second question"}),
            ];
            if live {
                projection.phase = RunPhase::Tool;
                projection.blocks = vec![
                    MessageBlock::Thinking {
                        id: "n".into(),
                        text: "checking details\n\n".repeat(70),
                    },
                    MessageBlock::Text {
                        id: "p".into(),
                        text: "Running checks".into(),
                    },
                    MessageBlock::ToolCall {
                        id: "call".into(),
                        name: "bash".into(),
                        arguments: "{}".into(),
                        output: String::new(),
                        status: ToolStatus::Running,
                    },
                ];
            } else {
                projection.phase = RunPhase::Settled(SettlementOutcome::Completed);
                messages.extend([
                    json!({"role":"assistant", "entryId":"step2", "content":[{"type":"toolCall","id":"call","name":"bash","arguments":{}}]}),
                    json!({"role":"toolResult","entryId":"result2","toolCallId":"call","toolName":"bash","isError":true,"content":"error"}),
                    json!({"role":"assistant","entryId":"end2","content":"Tests failed"}),
                ]);
            }
            SessionFrame {
                session_id: "dark".into(),
                history: Arc::new(messages),
                message_page: Default::default(),
                projection,
                settlement: None,
                access: None,
                dialogs: vec![],
                pending_resume: false,
                event: if live { "agent_start" } else { "agent_settled" }.into(),
                tool_call_id: None,
                thinking_boundary: None,
                compaction_active: None,
                output_tokens: None,
                observed_at: Instant::now(),
            }
        };
        cx.update(|_, cx| {
            view.update(cx, |shell, cx| {
                shell.preferences.minimal_activity = true;
                shell.apply_frame(shell.session.unwrap(), frame(true), cx);
            })
        });
        cx.run_until_parked();
        let check = |shell: &Shell, live: bool, open: bool| {
            let page = shell.transcript.visible_page(true, false, !live);
            let folds = shell.process_folds(&page);
            let headers: Vec<_> = folds.iter().filter_map(|f| f.header.as_ref()).collect();
            assert_eq!(headers.len(), 2);
            assert_eq!(headers[1].live, live);
            assert_eq!(headers[0].calls, 1);
            assert_eq!(headers[0].elapsed.as_deref(), Some("6 s"));
            assert!(!headers[0].open);
            if !live {
                assert!(headers[1].failed);
                assert_eq!(headers[1].open, open);
            }
            for (row, fold) in page.rows.iter().zip(folds) {
                match row {
                    Row::User { .. } | Row::Failure { .. } => assert!(!fold.hidden),
                    Row::Assistant { source, .. }
                        if source == "Updated demo.rs"
                            || source == "Tests failed"
                            || source == "Running checks" =>
                    {
                        assert!(!fold.hidden)
                    }
                    Row::Assistant { source, .. } if source == "I will update it" => {
                        assert!(fold.hidden)
                    }
                    _ => (),
                }
            }
        };
        cx.update(|_, cx| check(view.read(cx), true, false));
        assert!(cx.debug_bounds("minimal-file-changes").is_some());
        let scroll = cx.update(|_, cx| view.read(cx).transcript.scroll.clone());
        let collapsed = scroll.max_offset().height;
        let button = cx.debug_bounds("live-process").unwrap().center();
        let answer = cx.debug_bounds("assistant-body").unwrap();
        assert!(answer.size.height > px(0.) && answer.top() >= button.y);
        assert!(answer.bottom() <= scroll.bounds().bottom());
        cx.simulate_click(button, Default::default());
        cx.run_until_parked();
        assert!(scroll.max_offset().height >= collapsed);
        assert_eq!(cx.debug_bounds("live-process").unwrap().center(), button);
        assert!(cx.debug_bounds("tool-viewport").is_none());
        cx.simulate_click(button, Default::default());
        cx.run_until_parked();
        assert_eq!(scroll.max_offset().height, collapsed);
        assert_eq!(cx.debug_bounds("assistant-body"), Some(answer));
        cx.update(|_, cx| {
            view.update(cx, |shell, cx| {
                let mut streaming = frame(true);
                streaming.projection.phase = RunPhase::Text;
                streaming.projection.blocks.pop();
                streaming.event = "message_update".into();
                shell.apply_frame(shell.session.unwrap(), streaming, cx);
                let page = shell.transcript.visible_page(true, false, false);
                let folds = shell.process_folds(&page);
                let text = page
                    .rows
                    .iter()
                    .position(|row| {
                        matches!(row,
                    Row::Assistant {source, ..} if source == "Running checks")
                    })
                    .unwrap();
                assert!(!folds[text].hidden);
                assert!(
                    folds
                        .iter()
                        .any(|f| f.header.as_ref().is_some_and(|h| h.live))
                );
            })
        });
        cx.run_until_parked();
        cx.update(|_, cx| {
            view.update(cx, |shell, cx| {
                shell.apply_frame(shell.session.unwrap(), frame(false), cx)
            })
        });
        cx.run_until_parked();
        cx.update(|_, cx| check(view.read(cx), false, false));
        let button = cx.debug_bounds("process-summary").unwrap().center();
        cx.simulate_click(button, Default::default());
        cx.run_until_parked();
        cx.update(|_, cx| check(view.read(cx), false, true));
    }
}
