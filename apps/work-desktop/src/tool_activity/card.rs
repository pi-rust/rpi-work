//! Tool card summary, file links and activity status.

#[path = "detail.rs"]
mod detail;

use super::{
    Shell,
    desktop_plugins::{ActionTarget, Input as PluginInput, MAX_SELECTION_BYTES},
    tool_activity::{tool_action_target, tool_glyph},
    tool_files, tool_progress, tool_result, tool_timing,
};
use crate::icons::icon;
use gpui::{AnyElement, Context, Div, FontWeight, SharedString, div, prelude::*, px, relative};
use serde_json::Value;
use work_plugin_api::UiSlot;
use work_viewmodel::conversation::tool_display;
use work_viewmodel::conversation::transcript_view::ToolView;

use std::sync::Arc;
use tool_files::{FileButton, FileLocation};
use tool_result::ToolResult;

/// All detail tabs use the same resolved arguments, history and result.
struct ToolDetail<'a> {
    key: &'a str,
    block: &'a ToolView,
    history: &'a Arc<Vec<Value>>,
    arguments: &'a str,
    target: &'a str,
    file: Option<&'a FileLocation>,
    result: &'a ToolResult<'a>,
    project_link: bool,
    progress: Option<tool_progress::Progress>,
}

impl ToolDetail<'_> {
    fn raw_arguments(&self) -> bool {
        !matches!(self.arguments.trim(), "" | "{}")
    }

    fn has_output(&self) -> bool {
        !self.result.text.trim().is_empty()
            || self.result.image_result
            || !self.block.attachments.is_empty()
            || self.read_excerpt().is_some()
    }

    fn expandable(&self) -> bool {
        self.has_output()
            || matches!(self.block.status, "completed" | "failed")
            || self.result.diff.is_some()
            || self.result.shell.is_some()
            || self.raw_arguments()
            || self.progress.is_some()
    }

    fn progress_input(&self) -> PluginInput<'_> {
        let name = &self.block.name;
        let tool_key = name.strip_prefix("functions.").unwrap_or(name);
        PluginInput {
            instance: Some(self.key),
            tool: Some(tool_key),
            message: None,
        }
    }

    fn read_excerpt(&self) -> Option<&FileLocation> {
        self.file.filter(|_| {
            tool_display::is_read(&self.block.name)
                && self.result.captured_text(self.block).is_some()
        })
    }

    fn path(&self) -> &str {
        self.file.map_or(self.target, |file| &file.path)
    }
}

// Confirm the projection still belongs to this history page. Only accept
// plain text blocks and compare them without joining another copy.
fn matches_read_text(content: &Value, mut remaining: &str) -> bool {
    if remaining.is_empty() {
        return false;
    }
    let parts = content
        .as_array()
        .map_or(std::slice::from_ref(content), Vec::as_slice);
    for part in parts {
        let text = match part {
            Value::String(text) => Some(text.as_str()),
            Value::Object(_) if matches!(part["type"].as_str(), Some("text" | "output_text")) => {
                part.get("content")
                    .or_else(|| part.get("text"))
                    .and_then(Value::as_str)
            }
            _ => None,
        };
        let Some(rest) = text.and_then(|text| remaining.strip_prefix(text)) else {
            return false;
        };
        remaining = rest;
    }
    remaining.is_empty()
}

// The transcript can also display live output. A snapshot requires a matching
// persisted read result and never falls back to the file or the call arguments.
fn tool_snapshot_target(
    path: String,
    block: &ToolView,
    result: &ToolResult<'_>,
    history: &[Value],
    arguments: &str,
    first_line: u32,
) -> Option<ActionTarget> {
    let message = history.get(block.result_message?)?;
    if !tool_display::is_read(&block.name)
        || !matches!(
            message["role"].as_str(),
            Some("tool" | "toolResult" | "tool_result")
        )
        || block.id.is_empty()
        || message["toolCallId"].as_str()? != block.id
        || message
            .get("toolName")
            .is_some_and(|name| !name.as_str().is_some_and(tool_display::is_read))
        || message["isError"].as_bool() != Some(false)
        || !matches_read_text(&message["content"], result.captured_text(block)?)
    {
        return None;
    }
    let (excerpt, note) = result.read_excerpt(block, history, arguments, first_line);
    if excerpt.is_empty() {
        return None;
    }
    let end = excerpt.floor_char_boundary(MAX_SELECTION_BYTES.min(excerpt.len()));
    Some(ActionTarget::ToolSnapshot {
        path,
        text: excerpt[..end].to_owned(),
        truncated: end < excerpt.len()
            || !note.is_empty()
            || message["details"]["truncation"]["truncated"].as_bool() == Some(true),
    })
}

struct ToolLinks {
    preview_button: Option<Div>,
    project_file_button: Option<Div>,
}

struct ToolSummary<'a> {
    key: &'a str,
    group: Option<&'a str>,
    open: bool,
    expandable: bool,
    elapsed: Option<Div>,
    status_items: Vec<AnyElement>,
}

impl Shell {
    pub(super) fn tool_card(
        &self,
        group: Option<&str>,
        key: &str,
        block: &ToolView,
        cx: &Context<Self>,
    ) -> AnyElement {
        let palette = &self.palette;
        let ToolView { name, status, .. } = block;
        let context = self.transcript.user_history.context.as_deref();
        let history = context.map_or(&self.transcript.history, |page| &page.messages);
        let arguments = block.display_arguments(history);
        let arguments = arguments.as_ref();
        let target = tool_display::target(name, arguments);
        let mut result = tool_result::ToolResult::present(block, history, arguments);
        let file = tool_files::FileLocation::from_call(name, arguments);
        let links = self.tool_links(block, &result, file.as_ref(), cx);
        let open = self.transcript.reading.is_open(
            self.session,
            key,
            !self.preferences.minimal_activity
                && block.skill_name.is_none()
                && (tool_result::show_read_preview(block)
                    || group.is_none()
                    // Todo history already has a visible checklist above the calls.
                    || result.prefers_open() && !super::tool_activity::is_todo_tool(name)),
        );
        let timing = context
            .is_none()
            .then(|| self.runtime.tool_timings.get(&block.id))
            .flatten();
        let animate = matches!(timing, Some(tool_timing::ToolTiming::Running(_)));
        let elapsed = timing.and_then(|timing| self.tool_duration_label(timing, false, cx));
        let progress = self.tool_card_progress(block);
        let live_images = std::mem::take(&mut result.live_images);

        let detail_data = ToolDetail {
            key,
            block,
            history,
            arguments,
            target: &target,
            file: file.as_ref(),
            result: &result,
            project_link: links.project_file_button.is_some(),
            progress,
        };
        let expandable = detail_data.expandable();
        let (detail, detail_has_progress) = if open && expandable {
            let (view, meter) = self.tool_detail(&detail_data, live_images, cx);
            (Some(view), meter)
        } else {
            (None, false)
        };
        let status_items = self.tool_status(&detail_data, animate, detail_has_progress, cx);
        let summary = ToolSummary {
            key,
            group,
            open,
            expandable,
            elapsed,
            status_items,
        };
        let plugin_links = self.tool_file_plugins(&detail_data, cx);
        let title = self.tool_title(block, target, file.as_ref(), links);
        div()
            .id(SharedString::from(key.to_owned()))
            .w_full()
            .flex()
            .flex_col()
            .min_w_0()
            .rounded(px(8.0))
            .border_1()
            .border_color(palette.line)
            .bg(palette.bg)
            .debug_selector(|| format!("tool-card-{key}"))
            .child(self.tool_summary(summary, name, title, &result, cx))
            .when(
                self.has_plugin_slot(UiSlot::ConversationToolActions),
                |card| {
                    // Keep shortcuts outside the disclosure button, even on narrow cards.
                    let actions = self.plugin_context_group(
                        UiSlot::ConversationToolActions,
                        tool_action_target(block),
                        cx,
                    );
                    card.when_some(actions, |card, actions| {
                        card.child(
                            div()
                                .debug_selector(|| format!("plugin-tool-actions-{key}"))
                                .flex()
                                .min_w_0()
                                .px_2()
                                .child(actions),
                        )
                    })
                },
            )
            .children(plugin_links)
            .children(self.tool_call_outlets(block, history, cx))
            .children(detail.map(|panel| {
                self.fade_activity(
                    panel.debug_selector(|| format!("tool-detail-{key}")),
                    self.activity_transitioning(key),
                )
            }))
            .when(
                (!self.preferences.minimal_activity || open)
                    && matches!(*status, "completed" | "failed"),
                |card| {
                    card.children(self.plugin_items(
                        UiSlot::ToolRenderer,
                        PluginInput {
                            instance: Some(key),
                            tool: Some(name),
                            message: Some(result.raw_text(block)),
                        },
                        cx,
                    ))
                    .children(self.plugin_items(
                        UiSlot::ConversationToolResult,
                        PluginInput {
                            instance: Some(key),
                            tool: Some(name),
                            message: None,
                        },
                        cx,
                    ))
                },
            )
            .into_any_element()
    }

    fn tool_file_plugins(&self, detail: &ToolDetail<'_>, cx: &Context<Self>) -> Option<Div> {
        let file = detail.file?;
        let slot = UiSlot::ConversationToolFileActions;
        let snapshot_slot = UiSlot::ConversationToolSnapshotActions;
        let snapshot = self.has_plugin_slot(snapshot_slot);
        if !snapshot && !self.has_plugin_slot(slot) {
            return None;
        }
        let path = self.tool_plugin_path(file)?;
        let actions = self.plugin_outlet(slot, Some(&path), cx);
        let snapshots = if snapshot {
            tool_snapshot_target(
                path,
                detail.block,
                detail.result,
                detail.history,
                detail.arguments,
                file.line.unwrap_or(1),
            )
            .and_then(|target| self.plugin_context_group(snapshot_slot, target, cx))
        } else {
            None
        };
        (actions.is_some() || snapshots.is_some()).then(|| {
            div()
                .min_w_0()
                .flex()
                .flex_wrap()
                .gap_1()
                .px_2()
                .children(actions)
                .children(snapshots)
        })
    }

    fn tool_links(
        &self,
        block: &ToolView,
        result: &ToolResult<'_>,
        file: Option<&FileLocation>,
        cx: &Context<Self>,
    ) -> ToolLinks {
        let name = &block.name;
        let read_tool = tool_display::is_read(name);
        let edit_tool = tool_display::is_edit(name);
        let compact_file = read_tool || edit_tool;
        let captured_text = read_tool.then(|| result.captured_text(block)).flatten();
        let preview_button = file.and_then(|file| {
            if result.image_result && tool_result::show_read_preview(block) {
                self.tool_file_link(
                    "tool-read-image",
                    file,
                    FileButton::ReadImage(&block.id),
                    cx,
                )
            } else if let Some(text) = captured_text {
                self.tool_file_link(
                    "tool-read-snapshot",
                    file,
                    FileButton::ReadSnapshot(text),
                    cx,
                )
            } else {
                let diff = result.diff.as_ref().filter(|_| edit_tool)?;
                self.tool_file_link("tool-edit-diff", file, FileButton::EditDiff(diff), cx)
            }
        });
        let project_file_button = file.and_then(|file| {
            let action = if preview_button.is_some() {
                FileButton::ProjectIcon
            } else if compact_file {
                FileButton::ProjectFilename
            } else {
                FileButton::ProjectLocation
            };
            self.tool_file_link("tool-file-link", file, action, cx)
        });

        ToolLinks {
            preview_button,
            project_file_button,
        }
    }

    fn tool_title(
        &self,
        block: &ToolView,
        target: String,
        file: Option<&FileLocation>,
        links: ToolLinks,
    ) -> Div {
        let name = &block.name;
        let ToolLinks {
            preview_button,
            project_file_button,
        } = links;
        let compact_file = tool_display::is_read(name) || tool_display::is_edit(name);
        let palette = &self.palette;
        let has_preview_button = preview_button.is_some();
        let has_file_button = has_preview_button || project_file_button.is_some();
        let tool_key = name.strip_prefix("functions.").unwrap_or(name);
        let title = if let Some(skill) = &block.skill_name {
            let action = self.tr(
                tool_display::skill_read_action(block.status_label, block.status == "failed"),
                match block.status {
                    "completed" => "skills",
                    "running" => "Reading skill",
                    "failed" => "Failed to read skill",
                    "cancelled" => "Skill read cancelled",
                    _ => "Read skill",
                },
            );
            format!("{action} · {skill}")
        } else if self.preferences.minimal_activity
            && let Some(kind) = super::tool_activity::ToolCategory::of(name)
        {
            self.activity_name(kind).to_owned()
        } else {
            tool_key.to_owned()
        };
        let label = self.navigation_tooltip(
            self.text(title, self.preferences.activity_label_size(), palette.text)
                .font_weight(FontWeight::MEDIUM)
                .id("tool-name")
                .font(self.preferences.code_font())
                .line_clamp(1)
                .truncate(),
            name.to_owned(),
        );
        div()
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap_2()
            .child(
                div()
                    .min_w_0()
                    .max_w(if target.is_empty() {
                        relative(1.0)
                    } else {
                        relative(0.6)
                    })
                    .child(label),
            )
            .children(preview_button.map(|link| link.flex_1()))
            .children(project_file_button.map(|link| {
                if has_preview_button {
                    link.flex_none()
                } else {
                    link.flex_1()
                }
            }))
            .when(!has_file_button && !target.is_empty(), |row| {
                let (label, tooltip) = match file.filter(|_| compact_file) {
                    Some(file) => (file.filename().to_owned(), file.label()),
                    None => (target.clone(), target),
                };
                row.child(
                    self.navigation_tooltip(
                        self.text(label, 12.0, palette.muted)
                            .id("tool-target")
                            .flex_1()
                            .min_w_0()
                            .font(self.preferences.code_font())
                            .line_clamp(1)
                            .truncate(),
                        tooltip,
                    ),
                )
            })
    }

    fn tool_summary(
        &self,
        summary: ToolSummary<'_>,
        name: &str,
        title: Div,
        result: &ToolResult<'_>,
        cx: &Context<Self>,
    ) -> gpui::Stateful<Div> {
        let ToolSummary {
            key,
            group,
            open,
            expandable,
            elapsed,
            status_items,
        } = summary;
        let palette = &self.palette;
        let size = self.preferences.activity_size();
        self.button("tool-summary", "")
            .debug_selector(|| format!("tool-summary-{key}"))
            .w_full()
            .min_w_0()
            .justify_start()
            .h(px((size + 8.0).max(28.0)))
            .px_2()
            .gap(px(7.0))
            .tab_index(0)
            .tab_stop(
                expandable && self.navigation_keyboard_enabled() && self.layout.overlay.is_none(),
            )
            .when(!expandable, |button| button.cursor_default())
            .when(open && expandable, |button| {
                button.rounded_b(px(0.0)).bg(palette.tool_surface)
            })
            .focus({
                let hover = palette.hover;
                move |button| button.bg(hover)
            })
            .child(icon(tool_glyph(name), 14.0, palette.muted).flex_none())
            .child(title)
            .when_some(
                result.diff.as_ref().filter(|diff| diff.is_observed()),
                |row, diff| row.child(self.tool_diff_counts(diff)),
            )
            .when(!status_items.is_empty(), |row| {
                row.child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap_1()
                        .children(status_items),
                )
            })
            .when_some(elapsed, |row, elapsed| {
                row.child(elapsed.font(self.preferences.code_font()).flex_none())
            })
            .when(expandable, |row| {
                row.child(self.activity_arrow(key, open, 11.0))
            })
            .when(expandable, |row| {
                row.on_click(cx.listener({
                    let group = group.map(str::to_owned);
                    let key = key.to_owned();
                    move |shell, _, _, cx| {
                        if shell.preferences.minimal_activity {
                            shell.preserve_activity_position();
                        }
                        if shell.motion.enabled() {
                            shell.transcript.reading.start_transition(&key);
                        }
                        shell
                            .transcript
                            .reading
                            .set_open(shell.session, key.clone(), !open);
                        if !open && let Some(group) = &group {
                            shell
                                .transcript
                                .reading
                                .set_open(shell.session, group.clone(), true);
                        }
                        shell.schedule_reading_save(cx);
                        shell.repaint_transcript(cx);
                        cx.notify();
                    }
                }))
            })
    }

    fn tool_status(
        &self,
        detail: &ToolDetail<'_>,
        animate: bool,
        detail_has_progress: bool,
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        let progress = detail.progress;
        let status = detail.block.status;
        let running = status == "running";
        let progress_input = detail.progress_input();
        // Only the Result tab renders a meter. Keep progress visible on the other tabs.
        let status_progress =
            progress
                .filter(|_| running && !detail_has_progress)
                .map(|progress| tool_progress::Progress {
                    compact: true,
                    ..progress
                });
        let status_content = match status_progress {
            Some(meter) => vec![meter.render(self, Default::default()).into_any_element()],
            None if running && detail_has_progress => Vec::new(),
            None => vec![self.tool_state_icon(status, animate).into_any_element()],
        };
        self.plugin_tool_message_slot(
            work_plugin_api::slots::TOOL_MESSAGE_STATUS,
            progress_input,
            status_progress,
            status_content,
            cx,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::{ActivityItem, Row, present_rows};
    use serde_json::json;

    fn snapshot(name: &str, content: Value, details: Value, error: bool) -> Option<Value> {
        let history = [
            json!({"role":"assistant", "entryId":"start", "content":[{"type":"toolCall",
                "id":"call", "name":name, "arguments":{"path":"src/a.rs", "command":"unrelated"}}]}),
            json!({"role":"toolResult", "toolCallId":"call", "toolName":name, "isError":error,
                "content":content, "details":details}),
        ];
        let rows = present_rows(
            &mut Default::default(),
            "fixture",
            &history,
            &[],
            None,
            Default::default(),
            &[],
        );
        let Row::Activity { items, .. } = &rows[0] else {
            panic!("expected tool activity")
        };
        let ActivityItem::Tool { block, .. } = &items[0] else {
            panic!("expected tool call")
        };
        let args = block.display_arguments(&history);
        let result = ToolResult::present(block, &history, &args);
        let target = |page: &[Value]| {
            tool_snapshot_target("src/a.rs".into(), block, &result, page, &args, 1)
        };
        assert!(target(&[]).is_none());
        assert!(target(&[Value::Null, json!({"role":"toolResult", "toolCallId":"call", "toolName":"read", "isError":false, "content":"replacement"})]).is_none());
        target(&history).map(|target| json!(target))
    }

    #[test]
    fn plugin_snapshot_exposes_only_recorded_read_text() {
        let details = json!({"truncation":{"content":"old text"}, "other":"metadata"});
        let content = json!([{"type":"text", "text":"old text\n\n[More lines available.]"}]);
        assert_eq!(
            snapshot("functions.read", content, details, false),
            Some(json!({
                "kind":"toolSnapshot", "path":"src/a.rs", "text":"old text", "truncated":true
            }))
        );
        for name in ["bash", "write", "edit"] {
            assert!(snapshot(name, json!("output"), Value::Null, false).is_none());
        }
        assert!(snapshot("read", json!("failed"), Value::Null, true).is_none());
        assert!(snapshot("read", json!(""), Value::Null, false).is_none());
        assert!(!matches_read_text(
            &json!([{"type":"image", "text":"caption"}]),
            "caption"
        ));
    }

    #[test]
    fn plugin_snapshot_caps_utf8_without_splitting_characters() {
        let prefix = "a".repeat(16 * 1024 - 1);
        for (tail, expected, truncated) in [("b", "b", false), ("界", "", true)] {
            let value =
                snapshot("read", json!(format!("{prefix}{tail}")), Value::Null, false).unwrap();
            assert_eq!(value["text"], format!("{prefix}{expected}"));
            assert_eq!(value["truncated"], truncated);
        }
    }
}
