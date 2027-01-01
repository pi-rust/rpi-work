//! Render one message and its actions from the same page used for measurement.

#[cfg(all(test, feature = "ui-tests"))]
#[path = "agent_slots.rs"]
mod agent_slots;

use super::{Messages, Page, TurnActions};
use crate::icons::icon;
use crate::shell::{
    CONVERSATION_AVATAR_GAP, CONVERSATION_AVATAR_SIZE, MESSAGE_ACTION_GROUP, Row, Shell,
    desktop_plugins::{ActionTarget, Input as PluginInput},
    settings,
};
use gpui::{
    AnyElement, Context, Div, FontWeight, Pixels, SharedString, Stateful, div, prelude::*, px,
};
use work_client::NoticePhase;
use work_plugin_api::UiSlot;
use work_viewmodel::conversation::markdown::MarkdownView;

// Turn header and changes share the first row key (user/<id> or goal/<id>).
// Ratings use the canonical final text/<id>-text-<part> row. Tool and pending
// question targets use tool/<callId> and question/<requestId>. The session's
// single side conversation has the literal instance "btw".
// Session entry and projection IDs may come from a remote node. Allow a single
// opaque ID after the host namespace, including the local compaction fallback.
fn conversation_row_key(key: &str) -> Option<&str> {
    let id = key
        .strip_prefix("compaction/row/")
        .or_else(|| key.split_once('/').map(|(_, id)| id))?;
    (!id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':')))
    .then_some(key)
}

impl Shell {
    pub(super) fn message_row(
        &self,
        messages: &Messages<'_>,
        index: usize,
        row: &Row,
        spacing: Pixels,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let Messages {
            ref page,
            reading_width,
            ..
        } = *messages;
        let palette = self.palette;
        let active_find_row = self.transcript.search.active_row();
        let fold = messages.folds.get(index);
        let hidden = fold.is_some_and(|fold| fold.hidden);
        let header = fold.and_then(|fold| fold.header.as_ref());
        let spacing = if hidden && header.is_none() {
            px(0.)
        } else {
            spacing
        };
        let message_slot = |slot| {
            if !self.has_plugin_slot(slot) || hidden {
                return None;
            }
            let role = match row {
                Row::User { .. } => "user",
                Row::Assistant { .. } => "assistant",
                _ => return None,
            };
            self.plugin_context_group(
                slot,
                ActionTarget::Message {
                    row: row.key().to_owned(),
                    role,
                },
                cx,
            )
        };
        let outer = div()
            .id(SharedString::from(row.key().to_owned()))
            .when(self.preferences.minimal_activity, |row| {
                row.group(MESSAGE_ACTION_GROUP)
            })
            .when(matches!(row, Row::User { .. }), |row| {
                row.debug_selector(|| "user-row".into())
            })
            .flex_none()
            .min_w_0()
            .mt(spacing)
            // Pending queue bubbles are appended outside the projected page.
            .when(index < page.rows.len() && row.starts_turn(), |outer| {
                outer.children(self.conversation_outlet(
                    UiSlot::ConversationTurnHeader,
                    conversation_row_key(row.key()),
                    cx,
                ))
            })
            .when_some(header, |outer, summary| {
                outer.child(self.process_header(summary, cx))
            });
        if hidden {
            let outer = if let Row::Activity { items, .. } = row {
                outer.children(items.iter().filter_map(|item| {
                    let super::ActivityItem::Tool { key, block } = item else {
                        return None;
                    };
                    self.recorded_question(key, block, page.history, cx)
                }))
            } else {
                outer
            };
            return self.message_actions_and_plugins(outer, messages, index, row, cx);
        }
        let fade = fold.is_some_and(|fold| fold.fade);
        let progress_message = fold.is_some_and(|fold| fold.progress);
        let outer = if progress_message {
            let (button, open) = self.progress_disclosure(row, cx);
            let outer = outer.child(self.fade_activity(self.activity_branch(button), fade));
            if !open {
                return outer;
            }
            outer
        } else {
            outer
        };
        let user_avatar = matches!(row, Row::User { .. })
            .then(|| self.conversation_avatar(settings::AvatarRole::User))
            .flatten();
        let message_width = if user_avatar.is_some() {
            (reading_width - CONVERSATION_AVATAR_SIZE - CONVERSATION_AVATAR_GAP).max(0.0)
        } else {
            reading_width
        };

        let content = self.message_content(messages, index, row, message_width, cx);
        // Give wrapped text its final width during height measurement as well as paint.
        let message = div().flex_none().w(px(message_width)).child(content);
        let content = match user_avatar {
            Some(avatar) => div()
                .flex()
                .items_start()
                .gap(px(CONVERSATION_AVATAR_GAP))
                .flex_row_reverse()
                .child(avatar.mt_1())
                .child(message),
            None => message,
        };
        outer
            .when(
                active_find_row == Some(index) || page.highlight == Some(row.key()),
                |row| {
                    row.relative()
                        .rounded(px(6.0))
                        .bg(palette.info.opacity(0.12))
                        .child(
                            div()
                                .absolute()
                                .left(px(-6.0))
                                .top_0()
                                .bottom_0()
                                .w(px(3.0))
                                .rounded_full()
                                .bg(palette.info),
                        )
                },
            )
            .when_some(
                self.transcript.search.tool_preview(index),
                |row, preview| {
                    row.child(
                        self.text(preview.to_owned(), 12.0, palette.text)
                            .px_2()
                            .py_1()
                            .line_clamp(2),
                    )
                },
            )
            .children(message_slot(UiSlot::ConversationMessageHeader))
            .children(message_slot(UiSlot::ConversationMessageDecorations))
            .child(self.fade_activity(content, fade && !progress_message))
            .when(
                matches!(row, Row::Assistant { attachments, .. } if !attachments.is_empty()),
                |outer| {
                    outer.when_some(
                        message_slot(UiSlot::ConversationArtifactActions),
                        |outer, group| {
                            outer.child(
                                div()
                                    .min_w_0()
                                    .debug_selector(|| "plugin-message-artifacts".into())
                                    .child(group),
                            )
                        },
                    )
                },
            )
            .children(self.conversation_row_outlets(row, cx))
            .children(message_slot(UiSlot::ConversationMessageFooter))
            .map(|outer| self.message_actions_and_plugins(outer, messages, index, row, cx))
    }

    // Let each outlet shrink within a wrapped message, search or recovery bar.
    pub(in crate::shell) fn conversation_outlet(
        &self,
        slot: UiSlot,
        key: Option<&str>,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let item = self.plugin_outlet(slot, key, cx)?;
        Some(
            div()
                .min_w_0()
                .flex()
                .items_center()
                .debug_selector(|| {
                    format!(
                        "plugin-conversation/{}/{}",
                        slot.wire_name(),
                        key.unwrap_or_default()
                    )
                })
                .child(item),
        )
    }

    // Tool and pending dialog IDs come from the node. Use one key across
    // disclosure states, independent of the host's virtual list element IDs.
    pub(in crate::shell) fn conversation_target_outlet(
        &self,
        slot: UiSlot,
        id: &str,
        cx: &Context<Self>,
    ) -> Option<Div> {
        if !self.has_plugin_slot(slot) {
            return None;
        }
        let namespace = if slot == UiSlot::ConversationQuestionActions {
            "question"
        } else {
            "tool"
        };
        let key = format!("{namespace}/{id}");
        self.conversation_outlet(slot, conversation_row_key(&key), cx)
    }

    fn conversation_row_outlets(&self, row: &Row, cx: &Context<Self>) -> Option<Div> {
        if !self.desktop_plugins.has_transcript_outlets() {
            return None;
        }
        let key = conversation_row_key(row.key());
        let outlet = |slot| self.conversation_outlet(slot, key, cx);
        match row {
            Row::Compaction { .. } => return outlet(UiSlot::ConversationCompactionAfter),
            Row::Failure { .. } => return outlet(UiSlot::ConversationErrorActions),
            Row::User { .. } | Row::Assistant { .. } => {}
            _ => return None,
        }
        let streaming = matches!(
            row,
            Row::Assistant {
                streaming: true,
                ..
            }
        );
        let mut items = [
            UiSlot::ConversationBookmarks,
            UiSlot::ConversationAnnotations,
            UiSlot::ConversationReferences,
            UiSlot::ConversationCitations,
            UiSlot::ConversationTranslation,
        ]
        .into_iter()
        .chain(streaming.then_some(UiSlot::ConversationStreamingStatus))
        .filter_map(outlet);
        let first = items.next()?;
        Some(
            div()
                .flex()
                .flex_wrap()
                .min_w_0()
                .items_center()
                .gap_1()
                .when(matches!(row, Row::User { .. }), |bar| bar.justify_end())
                .child(first)
                .children(items),
        )
    }

    fn message_content(
        &self,
        messages: &Messages<'_>,
        index: usize,
        row: &Row,
        message_width: f32,
        cx: &Context<Self>,
    ) -> AnyElement {
        let Messages {
            ref page,
            prompt_width,
            keyboard,
            fork_messages,
            edit_messages,
            ..
        } = *messages;
        let inline_progress = messages
            .progress_label
            .filter(|_| !messages.compacting && !self.preferences.expand_tool_activity);
        let Page { rows, history, .. } = *page;
        let palette = self.palette;
        let prompt_width = prompt_width.min(message_width);
        match row {
            Row::User {
                key,
                entry_id,
                sent_time,
                text,
                view,
                attachments,
                ..
            } => div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .group(MESSAGE_ACTION_GROUP)
                .items_end()
                .when(!text.trim().is_empty(), |row| {
                    row.child(self.user_bubble(key, &view.body(text), keyboard, prompt_width, cx))
                })
                .when(!attachments.is_empty(), |row| {
                    row.child(self.user_attachment_cards(
                        history,
                        attachments,
                        prompt_width,
                        self.local_image_project(),
                        Some(cx),
                    ))
                })
                .map(|row| {
                    if self.queue.is_remote_prompt(key) {
                        row
                    } else if index >= rows.len() {
                        row.child(self.text(
                            self.tr("已发送 · 等待处理", "Sent · Awaiting processing"),
                            11.0,
                            palette.muted,
                        ))
                    } else {
                        row.children(self.user_message_actions(
                            key,
                            entry_id.as_deref().filter(|_| fork_messages),
                            text,
                            edit_messages,
                            sent_time.as_ref(),
                            cx,
                        ))
                    }
                })
                .into_any_element(),
            Row::TurnBoundary { .. } => div().h(px(0.)).into_any_element(),
            Row::Compaction { key, message, .. } => {
                let details = crate::data::CompactionDetails::for_display(
                    &history[*message],
                    self.session_context.observed_compaction(),
                );
                self.compaction_row(
                    key,
                    &details,
                    self.transcript.search.active_row() == Some(index),
                    cx,
                )
                .into_any_element()
            }
            Row::Notice {
                key,
                source,
                phase,
                view,
                ..
            } => self
                .transcript_notice(key, source, *phase, view, keyboard, cx)
                // Use the extension namespace, never the displayed title or notice text.
                .when(
                    key.starts_with("goal/")
                        && self.has_plugin_slot(UiSlot::ConversationGoalStatus),
                    |notice| {
                        let status = self.plugin_component_group(
                            UiSlot::ConversationGoalStatus,
                            ActionTarget::Message {
                                row: key.clone(),
                                role: "goal",
                            },
                            cx,
                        );
                        notice.when_some(status, |notice, group| {
                            notice.child(
                                div()
                                    .min_w_0()
                                    .debug_selector(|| "plugin-goal-status".into())
                                    .child(group),
                            )
                        })
                    },
                )
                .into_any_element(),
            Row::Assistant {
                key,
                source,
                view,
                attachments,
                ..
            } => {
                let body = self
                    .assistant_body(key, &view.answer_body(source), cx)
                    .when(!attachments.is_empty(), |row| {
                        row.child(self.attachment_cards(history, attachments, message_width, cx))
                    });
                self.reply_with_actions(body, messages, index, row, cx)
            }
            Row::Failure { key, detail } => self.reply_failure(key, detail, cx).into_any_element(),
            Row::Stopped { .. } => self.stopped_row().into_any_element(),
            Row::Activity { key, items } => self.activity_group(
                key,
                items,
                inline_progress,
                index + 1 == rows.len(),
                history,
                cx,
            ),
        }
    }

    fn user_bubble(
        &self,
        key: &str,
        view: &MarkdownView,
        keyboard: bool,
        prompt_width: f32,
        cx: &Context<Self>,
    ) -> Div {
        let palette = self.palette;
        let font_size = self.preferences.font_size();
        let classic = self.preferences.classic;
        let compact = self.preferences.compact;
        div()
            .min_w_0()
            .text_size(px(font_size))
            .text_color(palette.text)
            .debug_selector(|| "user-bubble".into())
            .child(self.render_user_text(key, view, keyboard, Some(cx)))
            .line_height(px(self.preferences.line_height()))
            .when(!classic, |text| {
                text.max_w(px(prompt_width))
                    .px(px(16.0))
                    .py(px(if compact { 8.0 } else { 11.0 }))
                    .rounded(px(16.0))
                    .bg(palette.subtle)
            })
            .when(classic, |text| text.font_weight(FontWeight::MEDIUM))
    }

    fn stopped_row(&self) -> Div {
        let palette = self.palette;
        div()
            .flex()
            .items_center()
            .gap_2()
            .rounded(px(8.0))
            .border_1()
            .border_color(palette.warning.opacity(0.32))
            .bg(palette.warning.opacity(0.1))
            .px_3()
            .py_2()
            .child(icon("square", 16.0, palette.warning).flex_none())
            .child(
                self.text(self.tr("运行已停止", "Run stopped"), 13.0, palette.text)
                    .font_weight(FontWeight::SEMIBOLD),
            )
    }

    fn assistant_body(&self, key: &str, view: &MarkdownView, cx: &Context<Self>) -> Div {
        let compact = self.preferences.compact;
        let palette = self.palette;
        div()
            .when_some(
                self.conversation_avatar(settings::AvatarRole::Assistant),
                |row, avatar| {
                    row.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(CONVERSATION_AVATAR_GAP))
                            .mb(px(if compact { 7.0 } else { 10.0 }))
                            .child(avatar)
                            .child(
                                self.text("rpi", 13.0, palette.text)
                                    .font_weight(FontWeight::SEMIBOLD),
                            ),
                    )
                },
            )
            .when(!view.nodes.is_empty(), |row| {
                row.debug_selector(|| "assistant-body".into())
                    .child(self.rich_answer(key, view, cx))
            })
    }

    fn reply_with_actions(
        &self,
        body: Div,
        messages: &Messages<'_>,
        index: usize,
        row: &Row,
        cx: &Context<Self>,
    ) -> AnyElement {
        let progress = messages.inline_progress(index);
        let actions = row.reply_target().and_then(|(key, reply)| {
            let fork = reply
                .entry_id
                .as_deref()
                .filter(|_| messages.actions.can_fork(index))
                .map(|entry| (key, entry));
            let copy =
                (messages.actions.can_copy(index) && reply.can_copy()).then_some((key, reply));
            self.reply_actions(
                fork,
                copy,
                progress || self.preferences.minimal_activity,
                cx,
            )
        });
        let compact = self.preferences.compact;
        if progress {
            div()
                .group(MESSAGE_ACTION_GROUP)
                .flex()
                .items_end()
                .gap_2()
                .child(body.flex_1().min_w_0())
                .children(actions)
                .into_any_element()
        } else {
            body.children(actions.map(|row| row.mt(px(if compact { 4.0 } else { 6.0 }))))
                .into_any_element()
        }
    }

    fn message_actions_and_plugins(
        &self,
        outer: Stateful<Div>,
        messages: &Messages<'_>,
        index: usize,
        row: &Row,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let Page {
            rows,
            tail_finished,
            ..
        } = messages.page;
        let TurnActions {
            ref summaries,
            can_fork_replies,
            ..
        } = messages.actions;
        let compact = self.preferences.compact;
        let outer = outer.when_some(summaries.rows.get(&index), |outer, summary| {
            let fork = summary
                .fork_reply_index
                .filter(|_| can_fork_replies)
                .and_then(|index| rows[index].reply_target())
                .and_then(|(key, reply)| reply.entry_id.as_deref().map(|entry| (key, entry)));
            let copy = summary
                .copy_reply_index
                .and_then(|index| rows[index].reply_target());
            outer
                .child(
                    self.turn_changes_panel(summary, cx)
                        .debug_selector(|| "minimal-file-changes".into()),
                )
                .children(self.conversation_outlet(
                    UiSlot::ConversationTurnChanges,
                    conversation_row_key(rows[summary.start].key()),
                    cx,
                ))
                .children(
                    self.reply_actions(fork, copy, self.preferences.minimal_activity, cx)
                        .map(|actions| actions.mt(px(if compact { 4.0 } else { 6.0 }))),
                )
        });
        // Like the changes panel, the turn summary survives folded tool details.
        let outer = outer.when_some(summaries.turns.get(&index), |outer, turn| {
            let turn_group = |slot| {
                if !self.has_plugin_slot(slot) {
                    return None;
                }
                self.plugin_context_group(
                    slot,
                    ActionTarget::Turn {
                        row: row.key().to_owned(),
                        calls: turn.calls,
                        failed: turn.failed,
                        files: turn.files,
                    },
                    cx,
                )
            };
            let outer = outer.when(turn.files > 0, |outer| {
                outer.when_some(
                    turn_group(UiSlot::ConversationArtifactActions),
                    |outer, actions| {
                        // An assistant attachment and file changes can share the final row.
                        outer.child(
                            div()
                                .id("turn-artifact-actions")
                                .debug_selector(|| "plugin-turn-artifacts".into())
                                .min_w_0()
                                .child(actions),
                        )
                    },
                )
            });
            let summary = turn_group(UiSlot::ConversationTurnSummary);
            outer.when_some(summary, |outer, summary| {
                outer.child(
                    div()
                        .debug_selector(|| format!("plugin-turn-summary-{}", row.key()))
                        .flex()
                        .min_w_0()
                        .mt_1()
                        .child(summary),
                )
            })
        });
        if messages.folds.get(index).is_some_and(|fold| fold.hidden) {
            return outer;
        }
        let cards = match row {
            Row::User {
                durable_key: true, ..
            } if messages.renderers.user => Some("user"),
            Row::Assistant {
                durable_key: true,
                streaming: false,
                ..
            } if messages.renderers.assistant => Some("assistant"),
            _ => None,
        }
        .filter(|_| index < rows.len())
        .and_then(|role| {
            self.message_card_strip(index, conversation_row_key(row.key())?, role, cx)
        });
        outer
            .children(cards)
            .children(match row {
                Row::User { text, .. } if messages.renderers.templates => self.plugin_items(
                    UiSlot::MessageRenderer,
                    PluginInput {
                        instance: Some(row.key()),
                        tool: Some("user"),
                        message: Some(text),
                    },
                    cx,
                ),
                Row::Assistant { source, .. } if messages.renderers.templates => self.plugin_items(
                    UiSlot::MessageRenderer,
                    PluginInput {
                        instance: Some(row.key()),
                        tool: Some("assistant"),
                        message: Some(source),
                    },
                    cx,
                ),
                _ => Vec::new(),
            })
            .when_some(
                match row {
                    Row::User { text, .. } if index < rows.len() => {
                        self.plugin_message_menu(row.key(), text, cx)
                    }
                    Row::Assistant { source, .. } => {
                        self.plugin_message_menu(row.key(), source, cx)
                    }
                    _ => None,
                },
                |row, actions| row.child(actions),
            )
            .when(
                matches!(row, Row::Assistant { reply: Some(_), .. })
                    && match rows[index + 1..].iter().find(|row| {
                        !matches!(
                            row,
                            Row::Stopped { .. }
                                | Row::Compaction { .. }
                                | Row::Notice {
                                    phase: NoticePhase::Status,
                                    ..
                                }
                        )
                    }) {
                        Some(row) => row.starts_turn(),
                        None => tail_finished,
                    },
                |outer| {
                    // A single persisted reply can span multiple text and attachment
                    // rows. Only the canonical last part has an entry to rate.
                    let rating = match row {
                        Row::Assistant {
                            key,
                            streaming: false,
                            reply: Some(reply),
                            ..
                        } if reply.entry_id.is_some() => self.conversation_outlet(
                            UiSlot::ConversationResponseRating,
                            conversation_row_key(key),
                            cx,
                        ),
                        _ => None,
                    };
                    outer.children(rating).children(self.plugin_items(
                        UiSlot::ConversationTurnAfter,
                        PluginInput {
                            instance: Some(row.key()),
                            ..PluginInput::default()
                        },
                        cx,
                    ))
                },
            )
    }
}
