use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

use gpui::{
    AnyElement, Context, Div, Entity, ScrollHandle, SharedString, Task, WeakEntity, Window,
};
use gpui::{div, point, prelude::*, px};
use serde_json::Value;
use work_client::canonical_entry_id;
use work_viewmodel::conversation::transcript_view::ActivityItem;

use super::{Row, Shell, present_rows, project_files::Tab};
use crate::data::{AbortRead, ConversationPreviewPage, Node};
use crate::icons::icon;
use work_plugin_api::UiSlot;

#[derive(Default)]
pub(super) struct Panel {
    preview: Option<Preview>,
    request: u64,
}

struct Preview {
    source: WeakEntity<Shell>,
    local_origin: Option<(Node, String)>,
    session: String,
    saved_project: Option<String>,
    title: String,
    project: Option<Arc<Path>>,
    history: Option<History>,
    scroll: ScrollHandle,
    pending: Option<(Task<()>, AbortRead)>,
    failed: bool,
}

struct History {
    messages: Arc<Vec<Value>>,
    rows: Vec<Row>,
    before: Option<String>,
}

impl History {
    fn from_page(
        mut page: ConversationPreviewPage,
        newer: Option<&mut Self>,
        session: &str,
    ) -> Option<Self> {
        if let Some(newer) = newer {
            let ids: HashSet<_> = newer
                .messages
                .iter()
                .filter_map(canonical_entry_id)
                .collect();
            if page
                .messages
                .iter()
                .filter_map(canonical_entry_id)
                .any(|id| ids.contains(id))
            {
                return None;
            }
            page.messages
                .extend(Arc::unwrap_or_clone(std::mem::take(&mut newer.messages)));
        }
        let mut rows = present_rows(
            &mut Default::default(),
            session,
            &page.messages,
            &[],
            None,
            Default::default(),
            &[],
        );
        rows.retain(|row| {
            match row {
            Row::User { .. } | Row::Assistant { .. } | Row::Notice { .. } => true,
            Row::Activity { items, .. } => items.iter().any(|item| {
                matches!(item, ActivityItem::Tool { block, .. } if !block.attachments.is_empty())
            }),
            _ => false,
        }
        });
        Some(Self {
            messages: Arc::new(page.messages),
            rows,
            before: page.before,
        })
    }
}

impl Shell {
    pub(super) fn open_conversation_preview(
        &mut self,
        source: Entity<Self>,
        session_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let owner = if source.entity_id() == cx.entity_id() {
            &*self
        } else {
            source.read(cx)
        };
        let Some(session) = owner
            .snapshot
            .sessions
            .iter()
            .find(|session| session.id == session_id && session.visible())
        else {
            return;
        };
        let project = owner
            .node
            .as_ref()
            .filter(|node| node.is_local())
            .and_then(|_| {
                owner.snapshot.projects.iter().find(|project| {
                    project.id == session.project_id
                        && !project.removed
                        && Path::new(&project.path).is_absolute()
                })
            })
            .map(|project| Arc::<Path>::from(Path::new(&project.path)));
        let title = owner.session_title(session).to_owned();
        let local_origin = owner
            .node
            .as_ref()
            .filter(|node| source.entity_id() == cx.entity_id() && node.is_local())
            .map(|node| (node.clone(), session.project_id.clone()));
        self.conversation_preview.request += 1;
        self.conversation_preview.preview = Some(Preview {
            source: source.downgrade(),
            local_origin,
            saved_project: None,
            session: session_id.to_owned(),
            title,
            project,
            history: None,
            scroll: ScrollHandle::new(),
            pending: None,
            failed: false,
        });
        self.show_project_tab(Tab::ConversationPreview, cx);
        self.reveal_inspector(window);
        self.read_conversation_preview(false, cx);
    }

    pub(super) fn preview_saved_text(
        &mut self,
        project: String,
        id: String,
        title: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.conversation_preview.request += 1;
        self.conversation_preview.preview = Some(Preview {
            source: cx.weak_entity(),
            local_origin: self
                .node
                .as_ref()
                .filter(|node| node.is_local())
                .map(|node| (node.clone(), project.clone())),
            session: id,
            title,
            saved_project: Some(project),
            project: None,
            history: None,
            scroll: ScrollHandle::new(),
            pending: None,
            failed: false,
        });
        self.show_project_tab(Tab::ConversationPreview, cx);
        self.reveal_inspector(window);
        self.read_conversation_preview(false, cx);
    }

    fn read_conversation_preview(&mut self, earlier: bool, cx: &mut Context<Self>) {
        let Some(preview) = self.conversation_preview.preview.as_ref() else {
            return;
        };
        if preview.pending.is_some() {
            return;
        }
        let before = if earlier {
            let Some(cursor) = preview
                .history
                .as_ref()
                .and_then(|history| history.before.clone())
            else {
                return;
            };
            Some(cursor)
        } else {
            None
        };
        let read = preview.source.upgrade().and_then(|source| {
            let owner = if source.entity_id() == cx.entity_id() {
                &*self
            } else {
                source.read(cx)
            };
            let node = owner.node.as_ref()?;
            if let Some(project) = &preview.saved_project {
                return (node.is_local()
                    && owner
                        .snapshot
                        .registered_projects()
                        .any(|(_, p)| p.id == *project))
                .then(|| {
                    node.preview_saved_conversation(project.clone(), preview.session.clone())
                });
            }
            owner
                .snapshot
                .sessions
                .iter()
                .any(|session| session.id == preview.session && session.visible())
                .then(|| node.read_conversation_preview(preview.session.clone(), before))
        });
        let panel = &mut self.conversation_preview;
        let Some(preview) = panel.preview.as_mut() else {
            return;
        };
        preview.failed = read.is_none();
        cx.notify();
        let Some(read) = read else {
            return;
        };

        panel.request += 1;
        let request = panel.request;
        let abort = AbortRead(read.abort_handle());
        let task = cx.spawn(async move |this, cx| {
            let page = read.await.ok().and_then(Result::ok);
            let _ = this.update(cx, |shell, cx| {
                let panel = &mut shell.conversation_preview;
                if panel.request != request {
                    return;
                }
                let Some(preview) = panel.preview.as_mut() else {
                    return;
                };
                preview.pending = None;
                let history = page.and_then(|page| {
                    let newer = preview.history.as_mut().filter(|_| earlier);
                    History::from_page(page, newer, &preview.session)
                });
                preview.failed = history.is_none();
                if let Some(history) = history {
                    preview.history = Some(history);
                    if earlier {
                        preview.scroll.set_offset(point(px(0.), px(0.)));
                    } else {
                        preview.scroll.scroll_to_bottom();
                    }
                }
                cx.notify();
            });
        });
        preview.pending = Some((task, abort));
    }

    fn close_conversation_preview(&mut self, cx: &mut Context<Self>) {
        self.conversation_preview.request += 1;
        self.conversation_preview.preview = None;
        if self.files.tab == Tab::ConversationPreview {
            if self.plugin_ui.inspector.is_none() {
                self.show_project_tab(Tab::Files, cx);
            } else {
                self.files.tab = Tab::Files;
                self.reset_project_files(cx);
            }
        }
        cx.notify();
    }

    pub(super) fn conversation_preview_tab(&self, cx: &Context<Self>) -> Option<Div> {
        self.conversation_preview.preview.as_ref()?;
        let palette = self.palette;
        let keyboard = self.project_keyboard_enabled();
        let selected =
            self.files.tab == Tab::ConversationPreview && self.plugin_ui.inspector.is_none();
        Some(
            div()
                .flex()
                .flex_none()
                .items_center()
                .rounded_md()
                .when(selected, |tab| tab.bg(palette.selected_bg))
                .child(
                    self.navigation_control(
                        self.button_frame("conversation-preview-tab"),
                        keyboard,
                    )
                    .gap_1()
                    .child(icon("message-circle", 14.0, palette.muted))
                    .child(self.text(
                        self.tr("会话预览", "Conversation Preview"),
                        12.0,
                        palette.text,
                    ))
                    .on_click(cx.listener(|shell, _, _, cx| {
                        shell.show_project_tab(Tab::ConversationPreview, cx);
                    })),
                )
                .child(
                    self.navigation_tooltip(
                        self.navigation_control(
                            self.icon_button("conversation-preview-close", "x", 24.0),
                            keyboard,
                        ),
                        self.tr("关闭会话预览", "Close Conversation Preview"),
                    )
                    .on_click(cx.listener(|shell, _, _, cx| shell.close_conversation_preview(cx))),
                ),
        )
    }

    // Outlets use the active project's binding. Never select a different project,
    // session or node to make it fit a preview or picker row.
    pub(super) fn local_history_outlet(
        &self,
        slot: UiSlot,
        connection: &Node,
        project: &str,
        session: &str,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        if !self.has_plugin_slot(slot)
            || session.is_empty()
            || !connection.is_local()
            || self.local_node_unavailable()
            || !self.node.as_ref()?.same_connection(connection)
        {
            return None;
        }
        let active = self.snapshot.projects.get(self.project?)?;
        if active.removed || active.id != project {
            return None;
        }
        let key = super::resource_settings::outlet_key(("history", project, session));
        self.plugin_outlet(slot, Some(&key), cx)
    }

    fn preview_actions(&self, preview: &Preview, cx: &Context<Self>) -> Option<AnyElement> {
        let slot = UiSlot::SessionPreviewActions;
        if !self.has_plugin_slot(slot)
            || preview.failed
            || preview.pending.is_some()
            || preview.history.is_none()
            || !self.project_keyboard_enabled()
            || preview.source.upgrade()?.entity_id() != cx.entity_id()
        {
            return None;
        }
        let (connection, project) = preview.local_origin.as_ref()?;
        let current = match &preview.saved_project {
            Some(saved) => saved == project,
            None => self.snapshot.sessions.iter().any(|session| {
                session.id == preview.session && session.project_id == *project && session.visible()
            }),
        };
        if !current {
            return None;
        }
        self.local_history_outlet(slot, connection, project, &preview.session, cx)
    }

    pub(super) fn conversation_preview_body(&self, width: f32, cx: &Context<Self>) -> AnyElement {
        let Some(preview) = self.conversation_preview.preview.as_ref() else {
            return div().into_any_element();
        };
        let palette = self.palette;
        let keyboard = self.project_keyboard_enabled();
        let pending = preview.pending.is_some();
        let earlier = preview
            .history
            .as_ref()
            .is_some_and(|history| history.before.is_some());
        let status = if pending {
            Some(self.tr("正在读取会话…", "Loading conversation…"))
        } else if preview.failed {
            Some(self.tr(
                "无法读取会话，请重试。",
                "Could not read the conversation. Try again.",
            ))
        } else if preview
            .history
            .as_ref()
            .is_some_and(|history| history.rows.is_empty())
        {
            Some(self.tr("暂无消息", "No messages yet"))
        } else {
            None
        };
        div()
            .flex()
            .flex_1()
            .flex_col()
            .min_h_0()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_2()
                    .border_b_1()
                    .border_color(palette.line)
                    .child(
                        self.text(preview.title.clone(), 14.0, palette.text)
                            .flex_1()
                            .min_w_0()
                            .truncate(),
                    )
                    .children(self.preview_actions(preview, cx))
                    .when(earlier, |header| {
                        header.child(
                            self.navigation_control(
                                self.button(
                                    "conversation-preview-earlier",
                                    self.tr("更早消息", "Earlier Messages"),
                                ),
                                !pending && keyboard,
                            )
                            .flex_none()
                            .when(pending, |button| button.opacity(0.5))
                            .on_click(cx.listener(
                                |shell, _, _, cx| shell.read_conversation_preview(true, cx),
                            )),
                        )
                    })
                    .child(
                        self.navigation_tooltip(
                            self.navigation_control(
                                self.icon_button(
                                    "conversation-preview-refresh",
                                    "refresh-cw",
                                    26.0,
                                ),
                                !pending && keyboard,
                            )
                            .when(pending, |button| button.opacity(0.5)),
                            self.tr("刷新会话预览", "Refresh Conversation Preview"),
                        )
                        .on_click(
                            cx.listener(|shell, _, _, cx| {
                                shell.read_conversation_preview(false, cx)
                            }),
                        ),
                    ),
            )
            .when(preview.saved_project.is_some(), |body| {
                body.child(
                    self.text(
                        self.tr(
                            "只读 · 最近 40 条已保存的文本消息，点击刷新查看更新。",
                            "Read only · Refresh to see up to 40 recent saved text messages.",
                        ),
                        12.,
                        palette.muted,
                    )
                    .px_3()
                    .py_2(),
                )
            })
            .children(status.map(|text| self.text(text, 13.0, palette.muted).px_3().py_2()))
            .child(
                div()
                    .id("conversation-preview-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&preview.scroll)
                    .p_3()
                    .children(preview.history.iter().flat_map(|history| {
                        history.rows.iter().filter_map(move |row| {
                            let attachment_width = (width - 24.0).max(0.0);
                            let cached;
                            let (label, view, cards) = match row {
                                Row::User {
                                    text,
                                    view,
                                    attachments,
                                    ..
                                } => (
                                    self.tr("你", "You"),
                                    {
                                        cached = view.body(text);
                                        &*cached
                                    },
                                    (!attachments.is_empty()).then(|| {
                                        self.user_attachment_cards(
                                            &history.messages,
                                            attachments,
                                            attachment_width,
                                            preview.project.clone(),
                                            None,
                                        )
                                    }),
                                ),
                                Row::Assistant {
                                    source,
                                    view,
                                    attachments,
                                    ..
                                } => (
                                    self.tr("助手", "Assistant"),
                                    {
                                        cached = view.body(source);
                                        &*cached
                                    },
                                    (!attachments.is_empty()).then(|| {
                                        self.preview_attachment_cards(
                                            &history.messages,
                                            attachments,
                                            attachment_width,
                                            preview.project.clone(),
                                        )
                                    }),
                                ),
                                Row::Notice { source, view, .. } => (*source, view, None),
                                Row::Activity { items, .. } => {
                                    return Some(
                                        div()
                                            .id(SharedString::from(row.key().to_owned()))
                                            .flex()
                                            .flex_col()
                                            .gap_2()
                                            .mb_3()
                                            .children(items.iter().filter_map(|item| {
                                                let ActivityItem::Tool { key, block } = item else {
                                                    return None;
                                                };
                                                (!block.attachments.is_empty()).then(|| {
                                                    div()
                                                        .id(SharedString::from(key.clone()))
                                                        .child(self.text(
                                                            block.name.clone(),
                                                            12.0,
                                                            palette.muted,
                                                        ))
                                                        .child(self.preview_attachment_cards(
                                                            &history.messages,
                                                            &block.attachments,
                                                            attachment_width,
                                                            preview.project.clone(),
                                                        ))
                                                })
                                            })),
                                    );
                                }
                                _ => return None,
                            };
                            Some(
                                div()
                                    .id(SharedString::from(row.key().to_owned()))
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .mb_3()
                                    .pb_3()
                                    .border_b_1()
                                    .border_color(palette.line)
                                    .child(self.text(label, 12.0, palette.muted))
                                    .child(if matches!(row, Row::Assistant { .. }) {
                                        self.preview_markdown(row.key(), view, keyboard)
                                            .into_any_element()
                                    } else {
                                        self.render_markdown(row.key(), view, false, keyboard)
                                            .into_any_element()
                                    })
                                    .children(cards),
                            )
                        })
                    })),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[cfg(feature = "ui-tests")]
    #[gpui::test]
    fn preview_action_does_not_select_or_resume_the_previewed_session(
        cx: &mut gpui::TestAppContext,
    ) {
        let root = tempfile::tempdir().unwrap();
        let (view, cx) = crate::shell::node_actions::outlet_tests::window(cx, root.path());
        cx.update(|window, cx| {
            view.update(cx, |shell, cx| {
                shell
                    .drafts
                    .edit(shell.draft_key())
                    .input
                    .replace(None, "draft");
                let other = &shell.snapshot.sessions[1];
                let page = ConversationPreviewPage {
                    messages: vec![json!({"role":"user", "content":"private"})],
                    before: None,
                };
                shell.conversation_preview.preview = Some(Preview {
                    source: cx.weak_entity(),
                    local_origin: Some((shell.node.clone().unwrap(), other.project_id.clone())),
                    session: other.id.clone(),
                    saved_project: None,
                    title: other.title.clone(),
                    project: None,
                    history: History::from_page(page, None, &other.id),
                    scroll: ScrollHandle::new(),
                    pending: None,
                    failed: false,
                });
                shell.show_project_tab(Tab::ConversationPreview, cx);
                shell.reveal_inspector(window);
                cx.notify();
            })
        });
        cx.run_until_parked();
        let action = cx
            .debug_bounds("plugin-action/session.preview.actions/nav-kit/preview")
            .unwrap();
        cx.simulate_click(action.center(), Default::default());
        cx.run_until_parked();
        cx.update(|_, cx| {
            view.update(cx, |shell, cx| {
                assert!(shell.plugin_ui.dock_open(UiSlot::BottomPanels));
                assert_eq!(shell.project, Some(0));
                assert_eq!(shell.session, Some(0));
                assert_eq!(shell.files.tab, Tab::ConversationPreview);
                assert_eq!(
                    shell.drafts.get(&shell.draft_key()).unwrap().input.text,
                    "draft"
                );
                let mut preview = shell.conversation_preview.preview.take().unwrap();
                assert_eq!(preview.session, shell.snapshot.sessions[1].id);
                preview.failed = true;
                assert!(shell.preview_actions(&preview, cx).is_none());
                preview.failed = false;
                shell.snapshot.sessions[1].deleted = true;
                assert!(shell.preview_actions(&preview, cx).is_none());
                preview.saved_project = Some(shell.snapshot.projects[0].id.clone());
                assert!(shell.preview_actions(&preview, cx).is_some());
                shell.project = Some(1);
                assert!(shell.preview_actions(&preview, cx).is_none());
                shell.project = Some(0);
                let replacement = tempfile::tempdir().unwrap();
                shell.node = Some(Node::share_test_node(replacement.path()));
                assert!(shell.preview_actions(&preview, cx).is_none());
                shell.node = Some(Node::column_test_node());
                assert!(shell.preview_actions(&preview, cx).is_none());
            })
        });
    }

    #[cfg(feature = "ui-tests")]
    #[gpui::test]
    fn restored_steer_thumbnail_opens_the_project_screenshot(cx: &mut gpui::TestAppContext) {
        let root = tempfile::tempdir().unwrap();
        let relative = format!("rpi-attachments/{}/截图.png", "a".repeat(64));
        let path = root.path().join(&relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        image::RgbaImage::new(20, 10).save(path).unwrap();
        let sent = format!("检查\n\n项目附件 · 截图.png\n路径：{relative}");
        let page = ConversationPreviewPage {
            messages: vec![json!({"entryId":"now","role":"user","content":sent})],
            before: None,
        };
        cx.update(|cx| {
            gpui_component::init(cx);
            crate::updates::Updates::initialize(vec![], cx);
        });
        let (_, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| {
                Shell::new(
                    crate::data::Snapshot::fixture(),
                    None,
                    window.appearance(),
                    cx,
                )
            });
            crate::prepare_node_view(&view, window, cx, false);
            crate::Workbench::root(view, window, cx)
        });
        cx.simulate_resize(gpui::size(px(1200.), px(800.)));
        let view = cx.update(|window, cx| {
            let view = crate::Workbench::from_window(window, cx)
                .unwrap()
                .read(cx)
                .active();
            view.update(cx, |shell, cx| {
                shell.conversation_preview.preview = Some(Preview {
                    saved_project: None,
                    source: cx.weak_entity(),
                    local_origin: None,
                    session: "test".into(),
                    title: "test".into(),
                    project: Some(root.path().into()),
                    history: History::from_page(page, None, "test"),
                    scroll: ScrollHandle::new(),
                    pending: None,
                    failed: false,
                });
                shell.show_project_tab(Tab::ConversationPreview, cx);
                shell.reveal_inspector(window);
                cx.notify();
            });
            view
        });
        cx.run_until_parked();
        let inspector = |cx: &mut gpui::VisualTestContext| {
            cx.update(|_, cx| {
                let shell = view.read(cx);
                (shell.desktop_inspector_open(), shell.layout.overlay)
            })
        };
        let before = inspector(cx);
        assert!(before.0 || before.1 == Some(crate::shell::Overlay::Inspector));
        let image = cx.debug_bounds("attachment-image").unwrap();
        cx.simulate_click(image.center(), Default::default());
        cx.run_until_parked();
        cx.update(|_, cx| {
            let shell = view.read(cx);
            assert!(shell.attachment_panel.image_viewer_open());
            assert_eq!(shell.files.tab, Tab::ConversationPreview);
        });
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        cx.update(|_, cx| {
            let shell = view.read(cx);
            assert!(!shell.attachment_panel.image_viewer_open());
            assert_eq!(shell.files.tab, Tab::ConversationPreview);
        });
        assert!(inspector(cx) == before);
    }

    #[test]
    fn prepending_a_page_keeps_message_order_and_attachment_references() {
        let image = json!({"type":"image","mimeType":"image/png","data":"image-bytes"});
        let mut latest = History::from_page(
            ConversationPreviewPage {
                messages: vec![json!({
                    "entryId":"reply","role":"assistant","content":[
                        {"type":"text","text":"Here it is"}, image.clone()
                    ]
                })],
                before: Some("reply".into()),
            },
            None,
            "test",
        )
        .unwrap();
        let original = latest.messages[0]["content"][1]["data"]
            .as_str()
            .unwrap()
            .as_ptr();
        let overlapping = ConversationPreviewPage {
            messages: latest.messages.as_ref().clone(),
            before: None,
        };
        assert!(History::from_page(overlapping, Some(&mut latest), "test").is_none());
        let all = History::from_page(
            ConversationPreviewPage {
                messages: vec![
                    json!({"entryId":"prompt","role":"user","content":"Show a picture"}),
                ],
                before: None,
            },
            Some(&mut latest),
            "test",
        )
        .unwrap();
        let [
            Row::User { .. },
            Row::Assistant { source, .. },
            Row::Assistant { attachments, .. },
        ] = all.rows.as_slice()
        else {
            panic!("expected the prompt followed by the reply text and image");
        };
        assert_eq!(source, "Here it is");
        assert_eq!(attachments[0].get(&all.messages), Some(&image));
        assert!(all.before.is_none());

        assert_eq!(
            attachments[0].get(&all.messages).unwrap()["data"]
                .as_str()
                .unwrap()
                .as_ptr(),
            original
        );
    }
}
