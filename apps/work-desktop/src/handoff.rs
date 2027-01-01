//! Explicit transfers between the selected local workspace and its paired App devices.
use super::{
    Shell,
    attachments::{self, Attachment},
    project_files::Tab,
    workbench::Workbench,
};
use crate::{data::Node, prompt::SubmittedDraft};
use gpui::{Context, Entity, PromptButton, PromptLevel, Window};
use gpui_component::menu::{PopupMenu, PopupMenuItem};
use rpi_extcore::prompt::PromptBlock;
use std::time::Duration;
use work_core::api::{
    HandoffImage, HandoffItem as Item, HandoffKind as Kind, HandoffReply as Reply,
    HandoffRequest as Request, HandoffState, HandoffSummary as Summary, NodeErrorKind,
};

const NOTICE: Duration = Duration::from_secs(6);
#[derive(Default)]
pub(super) struct State {
    last: Option<String>,
    busy: bool,
    position: Option<(u64, String, String)>,
}
struct Scope {
    node: Node,
    navigation: u64,
    binding: u64,
    draft: Option<SubmittedDraft>,
    attachment_ids: Vec<u64>,
}
impl Scope {
    fn current(&self, shell: &Shell, window: &Window, cx: &Context<Shell>) -> bool {
        shell.navigation_revision == self.navigation
            && shell.runtime.binding == self.binding
            && shell
                .node
                .as_ref()
                .is_some_and(|n| n.same_connection(&self.node))
            && Workbench::shows(cx.entity_id(), window, cx)
    }
}
#[derive(Clone, Copy)]
enum Action {
    Send(Kind),
    SendImage,
    Receive,
    Presence,
    Status,
}

pub(super) fn menu(
    menu: PopupMenu,
    view: &Entity<Shell>,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    let shell = view.read(cx);
    let title = shell.tr("跨设备接力", "Device Handoff");
    let actions = [
        (
            shell.tr("发送当前会话到手机", "Send Conversation to Phone"),
            Action::Send(Kind::Session),
            shell.session.is_some(),
        ),
        (
            shell.tr("发送当前文件到手机", "Send Open File to Phone"),
            Action::Send(Kind::File),
            shell.handoff_source().is_some(),
        ),
        (
            shell.tr("发送草稿文字到手机…", "Send Draft Text to Phone…"),
            Action::Send(Kind::Draft),
            shell.handoff_recipient().is_some()
                && shell
                    .drafts
                    .get(&shell.draft_key())
                    .is_some_and(|d| !d.input.text.trim().is_empty()),
        ),
        (
            shell.tr(
                "发送草稿和单张图片到手机…",
                "Send Draft with One Image to Phone…",
            ),
            Action::SendImage,
            shell.handoff_recipient().is_some() && shell.handoff_image().is_some(),
        ),
        (
            shell.tr("接收手机接力…", "Receive from Phone…"),
            Action::Receive,
            true,
        ),
        (
            shell.tr("查看会话连接", "Check Conversation Connections"),
            Action::Presence,
            shell.session.is_some() && shell.session_controls().online,
        ),
        (
            shell.tr("查看上次发送状态", "Check Last Handoff"),
            Action::Status,
            shell.handoff.last.is_some(),
        ),
    ];
    let view = view.clone();
    let busy = shell.handoff.busy;
    let navigation = shell.navigation_revision;
    let file = shell.file_view_sequence();
    menu.submenu(title, window, cx, move |menu, _, _| {
        actions
            .into_iter()
            .fold(menu, |menu, (label, action, enabled)| {
                let view = view.clone();
                menu.item(
                    PopupMenuItem::new(label)
                        .disabled(!enabled || busy)
                        .on_click(move |_, window, cx| {
                            view.update(cx, |shell, cx| {
                                if shell.navigation_revision == navigation
                                    && (!matches!(action, Action::Send(Kind::File))
                                        || shell.file_view_sequence() == file)
                                {
                                    shell.start_handoff(action, window, cx);
                                }
                            });
                        }),
                )
            })
    })
}

impl Shell {
    fn handoff_notice(&mut self, zh: &'static str, en: &'static str, cx: &mut Context<Self>) {
        self.show_workbench_notice(self.tr(zh, en), NOTICE, cx);
    }
    fn handoff_scope(&self) -> Option<Scope> {
        Some(Scope {
            node: self.node.as_ref().filter(|node| node.is_local())?.clone(),
            navigation: self.navigation_revision,
            binding: self.runtime.binding,
            attachment_ids: self.handoff_attachment_ids(),
            draft: self
                .drafts
                .get(&self.draft_key())
                .map(crate::prompt::Draft::submitted),
        })
    }
    fn handoff_recipient(&self) -> Option<&str> {
        let project = self.snapshot.projects.get(self.project?)?;
        let session = self.snapshot.sessions.get(self.session?)?;
        let frame = self.runtime.frame.as_ref()?;
        let access = frame.access.as_ref()?;
        let key = self.draft_key();
        if !self.node.as_ref()?.is_local()
            || project.removed
            || !session.visible()
            || session.project_id != project.id
            || frame.session_id != session.id
            || !self.session_controls().online
            || !access.descriptor.supports("prompt")
            || !access.supports_command("prompt")
            || !self.draft_context_available()
            || self.drafts.loading_attachments(key)
            || self
                .drafts
                .get(&key)
                .is_some_and(|d| !d.input.is_committed() || d.pending().submitting)
        {
            return None;
        }
        Some(&session.id)
    }
    fn handoff_attachment_ids(&self) -> Vec<u64> {
        self.drafts
            .get(&self.draft_key())
            .into_iter()
            .flat_map(|draft| draft.attachments.iter().map(|file| file.id))
            .collect()
    }
    // Only the immutable inline snapshot can cross this boundary. Never resolve a
    // project reference or revisit FileOrigin, even for a raster filename.
    fn handoff_image(&self) -> Option<&Attachment> {
        let [file] = self.drafts.get(&self.draft_key())?.attachments.as_slice() else {
            return None;
        };
        (self.supports_attachments()
            && file.project_file.is_none()
            && matches!(file.block.as_ref(), PromptBlock::Image { .. }))
        .then_some(file)
    }
    fn outgoing(&self, kind: Kind, with_image: bool) -> Option<Item> {
        let project_id = self
            .snapshot
            .projects
            .get(self.project?)
            .filter(|p| !p.removed)?
            .id
            .clone();
        if kind == Kind::File {
            return Some(Item::File {
                project_id,
                path: self.handoff_source()?.to_owned(),
                line: self.files.source_line,
            });
        }
        let session_id = self
            .snapshot
            .sessions
            .get(self.session?)
            .filter(|s| s.visible() && s.project_id == project_id)?
            .id
            .clone();
        if kind == Kind::Draft {
            if self.handoff_recipient() != Some(&session_id) {
                return None;
            }
            let text = self.drafts.get(&self.draft_key())?.input.text.clone();
            let image = if with_image {
                let file = self.handoff_image()?;
                let PromptBlock::Image { mime_type, data } = file.block.as_ref() else {
                    return None;
                };
                let image = HandoffImage {
                    name: file.name.clone(),
                    data: data.clone(),
                };
                if image.mime_type()? != mime_type {
                    return None;
                }
                Some(image)
            } else {
                None
            };
            return Some(Item::Draft {
                project_id,
                session_id,
                text,
                image,
            });
        }
        let message_id = self.transcript.reading.active_user().and_then(|key| {
            if self.session != self.transcript.session {
                return None;
            }
            let physical = key.strip_prefix("user/")?;
            let message = self
                .transcript
                .history
                .iter()
                .find(|m| work_viewmodel::transcript::message_id(m) == Some(physical))?;
            work_client::canonical_entry_id(message).map(str::to_owned)
        });
        Some(Item::Session {
            project_id,
            session_id,
            message_id,
        })
    }
    fn start_handoff(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        let Some(scope) = self.handoff_scope() else {
            return;
        };
        if self.handoff.busy || !scope.current(self, window, cx) {
            return;
        }
        let with_image = matches!(action, Action::SendImage);
        let request = match action {
            Action::Receive => Request::Inbox {},
            Action::Presence => {
                let Some(Item::Session {
                    project_id,
                    session_id,
                    ..
                }) = self.outgoing(Kind::Session, false)
                else {
                    return;
                };
                if !self.session_controls().online {
                    return;
                }
                Request::Presence {
                    project_id,
                    session_id,
                }
            }
            Action::Status => {
                let Some(id) = self.handoff.last.clone() else {
                    return;
                };
                Request::Status { id }
            }
            Action::Send(_) | Action::SendImage => {
                let kind = if let Action::Send(kind) = action {
                    kind
                } else {
                    Kind::Draft
                };
                // Image decoding runs on the node adapter's blocking worker.
                let Some(item) = self
                    .outgoing(kind, with_image)
                    .filter(|item| with_image || item.valid())
                else {
                    self.handoff_notice(
                        "请检查会话、文件或草稿。仅支持单张 1 MiB 以内的 PNG 或 JPEG。",
                        "Check the conversation, file or draft. Use one PNG or JPEG up to 1 MiB.",
                        cx,
                    );
                    return;
                };
                let request = Request::Send {
                    id: uuid::Uuid::new_v4().simple().to_string(),
                    item,
                };
                if kind == Kind::Draft {
                    let title = if with_image {
                        self.tr(
                            "将草稿文字和一张图片发到已配对手机？",
                            "Send composer text and one image to paired phones?",
                        )
                    } else {
                        self.tr(
                            "将草稿文字发到已配对手机？",
                            "Send draft text to paired phones?",
                        )
                    };
                    let detail = if with_image {
                        self.tr("图片可能含有位置等元数据。已登录的所有者设备中，首个接收者可取走图文。", "The image may contain metadata such as location. The first signed-in owner device to accept receives the draft and image.")
                    } else {
                        self.tr(
                            "仅发送当前输入框文字，不含附件。已登录的所有者设备中，首个接收者可取走文字。",
                            "Only composer text is shared. The first signed-in owner device to accept receives it. Attachments stay here.",
                        )
                    };
                    let answer = window.prompt(
                        PromptLevel::Warning,
                        title,
                        Some(detail),
                        &[
                            PromptButton::cancel(self.tr("取消", "Cancel")),
                            PromptButton::ok(self.tr("发送", "Send")),
                        ],
                        cx,
                    );
                    cx.spawn_in(window, async move |this, cx| {
                        if answer.await == Ok(1) {
                            let _ = cx.update(|window, cx| {
                                let _ = this.update(cx, |shell, cx| {
                                    if shell.handoff_recipient().is_some()
                                        && (!with_image || shell.supports_attachments())
                                        && shell.draft_matches(&scope)
                                    {
                                        shell.exchange(scope, request, None, window, cx)
                                    }
                                });
                            });
                        }
                    })
                    .detach();
                    return;
                }
                request
            }
        };
        self.exchange(scope, request, None, window, cx);
    }
    fn draft_matches(&self, scope: &Scope) -> bool {
        self.drafts
            .get(&self.draft_key())
            .map(crate::prompt::Draft::submitted)
            == scope.draft
            && self.handoff_attachment_ids() == scope.attachment_ids
    }
    fn exchange(
        &mut self,
        scope: Scope,
        request: Request,
        expected: Option<Summary>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.handoff.busy || !scope.current(self, window, cx) {
            return;
        }
        if let Request::Send { id, .. } = &request {
            self.handoff.last = Some(id.clone());
        }
        self.handoff.busy = true;
        let presence = matches!(request, Request::Presence { .. });
        let work = scope.node.handoff(request);
        cx.spawn_in(window, async move |this, cx| {
            let reply = work.await;
            let _ = cx.update(|window, cx| {
                let _ = this.update(cx, |shell, cx| {
                    shell.handoff.busy = false;
                    if !scope.current(shell, window, cx) { return; }
                    match reply {
                        Ok(Ok(Reply::Status { state:HandoffState::Pending, .. })) => shell.handoff_notice(
                            "等待手机接收，请在发送后 5 分钟内领取。",
                            "Waiting for a phone. Accept within 5 minutes of sending.", cx,
                        ),
                        Ok(Ok(Reply::Status { state:HandoffState::Accepted, .. })) => shell.handoff_notice(
                            "手机已领取接力。", "Handoff claimed by a phone.", cx,
                        ),
                        Ok(Ok(Reply::Presence { other_phones, .. })) if shell.session_controls().online => {
                            let label = shell.tr("查询时连接此会话的手机数", "Phones connected at last check");
                            shell.show_workbench_notice(format!("{label} · {other_phones}"), NOTICE, cx);
                        }
                        _ if presence => shell.handoff_notice(
                            "无法查询会话连接，请检查节点版本和连接。", "Could not check connections. Check the node version and connection.", cx,
                        ),
                        Ok(Ok(Reply::Inbox { items })) => shell.confirm_handoff(scope, items, window, cx),
                        Ok(Ok(Reply::Accept { id, item })) if expected.as_ref()==Some(&item.summary(&id)) => {
                            shell.apply_handoff(&scope, item, window, cx);
                        }
                        Ok(Err(e)) if e.kind==NodeErrorKind::InvalidInput => shell.handoff_notice(
                            "接力内容无效。请检查文字长度和图片格式、大小与尺寸。",
                            "Invalid handoff. Check text length, image format, size and dimensions.", cx,
                        ),
                        Ok(Err(e)) if e.kind==NodeErrorKind::Unsupported => shell.handoff_notice(
                            "当前节点不支持接力。", "This node does not support handoff.", cx,
                        ),
                        Ok(Err(e)) if e.kind==NodeErrorKind::NotFound => shell.handoff_notice(
                            "接力已失效或目标不可用。", "Handoff expired or target unavailable.", cx,
                        ),
                        _ => shell.handoff_notice(
                            "未确认接力结果。请检查手机登录并回读状态，不要重复发送。",
                            "Handoff unconfirmed. Check phone sign-in and status before sending again.", cx,
                        ),
                    }
                });
            });
        }).detach();
    }
    fn handoff_target(&self, summary: &Summary) -> Option<(usize, Option<usize>)> {
        let (project, _) = self
            .snapshot
            .registered_projects()
            .find(|(_, p)| p.id == summary.project_id)?;
        let session =
            match &summary.session_id {
                Some(id) => Some(self.snapshot.sessions.iter().position(|s| {
                    s.visible() && s.id == *id && s.project_id == summary.project_id
                })?),
                None => None,
            };
        Some((project, session))
    }
    fn confirm_handoff(
        &mut self,
        scope: Scope,
        mut items: Vec<Summary>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if items.is_empty() {
            self.handoff_notice(
                "暂无待接收的手机接力。",
                "No pending handoffs from a phone.",
                cx,
            );
            return;
        }
        let Some((index, (project, session))) = items
            .iter()
            .enumerate()
            .find_map(|(i, item)| self.handoff_target(item).map(|target| (i, target)))
        else {
            self.handoff_notice(
                "请刷新项目与会话后重新接收。",
                "Refresh projects and conversations before receiving.",
                cx,
            );
            return;
        };
        let summary = items.remove(index);
        let target = session
            .map(|i| self.snapshot.sessions[i].title.as_str())
            .or(summary.path.as_deref())
            .unwrap_or_default();
        let detail = format!("{} · {}", self.snapshot.projects[project].name, target);
        let switch = summary.kind == Kind::Draft
            && (self.session != session
                || self.handoff_recipient() != summary.session_id.as_deref());
        let label = match summary.kind {
            Kind::Draft if switch => self.tr(
                "先打开会话，再次接收以追加草稿",
                "Open the conversation, then receive again to append the draft",
            ),
            Kind::Draft => self.tr(
                "将手机草稿（可能含一张图片）追加到当前输入框？",
                "Append the phone draft, including any image, to the composer?",
            ),
            Kind::Session => self.tr(
                "打开手机上的会话？",
                "Open the conversation from your phone?",
            ),
            Kind::File => self.tr(
                "打开手机上查看的项目文件？",
                "Open the project file from your phone?",
            ),
        };
        let mut buttons = vec![
            PromptButton::cancel(self.tr("取消", "Cancel")),
            PromptButton::ok(if summary.kind == Kind::Draft && !switch {
                self.tr("追加草稿", "Append to Draft")
            } else {
                self.tr("打开", "Open")
            }),
        ];
        if !items.is_empty() {
            buttons.push(PromptButton::new(self.tr("下一条", "Next")));
        }
        let answer = window.prompt(PromptLevel::Info, label, Some(&detail), &buttons, cx);
        cx.spawn_in(window, async move |this, cx| {
            let choice = answer.await;
            let _ = cx.update(|window, cx| {
                let _ = this.update(cx, |shell, cx| {
                    if !scope.current(shell, window, cx)
                        || shell.handoff_target(&summary) != Some((project, session))
                    {
                        return;
                    }
                    match choice {
                        Ok(2) => shell.confirm_handoff(scope, items, window, cx),
                        Ok(1) if switch => {
                            if shell.session == session {
                                shell.handoff_notice("请等会话和输入框就绪后再接收。", "Wait for the conversation and composer to be ready before receiving.", cx);
                            } else if let Some(index) = session {
                                shell.select_session(index, cx);
                            }
                        }
                        Ok(1) => {
                            if summary.kind == Kind::Draft
                                && (!shell.draft_matches(&scope)
                                    || shell.handoff_recipient() != summary.session_id.as_deref())
                            {
                                return;
                            }
                            shell.exchange(
                                scope,
                                Request::Accept {
                                    id: summary.id.clone(),
                                },
                                Some(summary),
                                window,
                                cx,
                            );
                        }
                        _ => {}
                    }
                });
            });
        })
        .detach();
    }
    fn apply_handoff(
        &mut self,
        scope: &Scope,
        item: Item,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((project, session)) = self.handoff_target(&item.summary("")) else {
            return;
        };
        match item {
            Item::Session {
                session_id,
                message_id,
                ..
            } => {
                if let Some(index) = session {
                    self.select_session(index, cx);
                }
                if self.session == session
                    && let Some(id) = message_id
                {
                    self.handoff.position = Some((self.runtime.binding, session_id, id));
                    self.restore_handoff_position();
                }
            }
            Item::File { path, line, .. } => {
                if self.project != Some(project) {
                    self.select_project(project, cx);
                }
                if self.project != Some(project) {
                    return;
                }
                self.reveal_inspector(window);
                self.show_project_tab(Tab::Files, cx);
                self.open_node_source(&path, window, cx);
                self.files.source_line = line;
            }
            Item::Draft {
                session_id,
                text,
                image,
                ..
            } => {
                if !self.draft_matches(scope) || self.handoff_recipient() != Some(&session_id) {
                    self.handoff_notice(
                        "输入状态已变，未修改草稿。",
                        "Composer changed. Your draft was left intact.",
                        cx,
                    );
                    return;
                }
                if !self.append_handoff(&text, image) {
                    self.handoff_notice(
                        "当前会话不支持该附件或合并后超出限制，已保留原草稿。",
                        "Attachment unsupported or merged draft too large. Your draft was left intact.", cx,
                    );
                    return;
                }
                self.append_context_text(&text, window, cx);
            }
        }
    }
    // Check the combined prompt before mutating either part of the draft.
    fn append_handoff(&mut self, text: &str, image: Option<HandoffImage>) -> bool {
        let mut incoming = Vec::new();
        if let Some(image) = image {
            let Some(mime) = image.mime_type().filter(|_| self.supports_attachments()) else {
                return false;
            };
            incoming.push(Attachment::inline(
                image.name,
                PromptBlock::Image {
                    mime_type: mime.into(),
                    data: image.data,
                },
            ));
        }
        let key = self.draft_key();
        let draft = self.drafts.edit(key);
        let mut message = draft.message();
        if !message.is_empty() && !text.is_empty() {
            message.push_str("\n\n");
        }
        message.push_str(text);
        let mut files = draft.attachments.clone();
        files.extend_from_slice(&incoming);
        attachments::content_blocks(message, &files).is_ok()
            && draft.try_add_attachments(&mut incoming).is_ok()
    }
    pub(super) fn restore_handoff_position(&mut self) {
        let Some(frame) = self.runtime.frame.as_ref() else {
            return;
        };
        let Some((binding, session, id)) = self.handoff.position.take() else {
            return;
        };
        if self.runtime.binding == binding
            && frame.session_id == session
            && self.session == self.transcript.session
            && let Some(message) = self
                .transcript
                .history
                .iter()
                .find(|m| work_client::canonical_entry_id(m) == Some(id.as_str()))
            && let Some(physical) = work_viewmodel::transcript::message_id(message)
        {
            let key = format!("user/{physical}");
            if self.transcript.rows.iter().any(|row| row.key() == key) {
                self.transcript
                    .reading
                    .jump_to_row(&self.transcript.scroll, key);
            }
        }
    }
}

#[cfg(all(test, feature = "ui-tests"))]
#[gpui::test]
fn handoff_appends_without_sending_and_fences_edits_and_connections(cx: &mut gpui::TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let (view, cx) = super::node_actions::outlet_tests::window(cx, root.path());
    cx.update(|window, cx| {
        view.update(cx, |shell, cx| {
            let local = shell.node.clone();
            shell.set_test_goal_frame(work_core::RunPhase::Ready);
            shell.node = local;
            let key = shell.draft_key();
            shell.drafts.edit(key).input.append_paragraphs("existing");
            let scope = shell.handoff_scope().unwrap();
            assert!(scope.current(shell, window, cx));
            let Some(Item::Draft {
                project_id,
                session_id,
                text,
                image: None,
            }) = shell.outgoing(Kind::Draft, false)
            else {
                panic!("no active draft")
            };
            assert_eq!(text, "existing");
            let item = Item::Draft {
                project_id,
                session_id,
                text: "from phone".into(),
                image: None,
            };
            shell.apply_handoff(&scope, item.clone(), window, cx);
            let draft = shell.drafts.get(&key).unwrap();
            assert_eq!(draft.input.text, "existing\n\nfrom phone");
            assert!(draft.request_kind().is_none());
            shell.apply_handoff(&scope, item, window, cx);
            assert_eq!(
                shell.drafts.get(&key).unwrap().input.text,
                "existing\n\nfrom phone"
            );
            shell.node = Some(Node::column_test_node());
            assert!(!scope.current(shell, window, cx));
            assert!(shell.handoff_scope().is_none());
        })
    });
}

#[cfg(all(test, feature = "ui-tests"))]
#[gpui::test]
fn handoff_uses_only_inline_snapshots_and_merges_images_atomically(cx: &mut gpui::TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let (view, cx) = super::node_actions::outlet_tests::window(cx, root.path());
    let path = root.path().join("pixel.jpg");
    image::DynamicImage::new_rgb8(2, 1).save(&path).unwrap();
    let original = attachments::load_file(path.clone(), true, &mut 0).unwrap();
    std::fs::remove_file(&path).unwrap();
    cx.update(|window, cx| {
        view.update(cx, |shell, cx| {
            let local = shell.node.clone();
            shell.set_test_goal_frame(work_core::RunPhase::Ready);
            shell.node = local;
            let key = shell.draft_key();
            shell.drafts.edit(key).add_attachments(vec![original.clone()]);
            assert!(shell.outgoing(Kind::Draft, true).is_none());
            shell.runtime.frame.as_mut().unwrap().access.as_mut().unwrap().prompt_content = Some(super::editor::test_prompt_content());
            let image_only = shell.outgoing(Kind::Draft, true).unwrap();
            assert!(image_only.valid());
            let wire = serde_json::to_value(&image_only).unwrap();
            assert_eq!(wire["text"], "");
            assert_eq!(wire["image"]["name"], "pixel.jpg");
            assert_eq!(wire["image"].as_object().unwrap().len(), 2);
            assert!(!wire.to_string().contains(root.path().to_str().unwrap()));
            let scope = shell.handoff_scope().unwrap();
            shell.apply_handoff(&scope, image_only.clone(), window, cx);
            let draft = shell.drafts.get(&key).unwrap();
            assert_eq!(draft.attachments.len(), 2);
            assert!(draft.attachments[1].origin.is_none());
            assert!(draft.attachments[1].project_file.is_none());
            assert!(draft.input.text.is_empty());
            assert!(draft.request_kind().is_none());
            assert!(shell.outgoing(Kind::Draft,true).is_none());
            let scope = shell.handoff_scope().unwrap();
            let draft = shell.drafts.edit(key);
            draft.attachments.remove(0);
            assert!(!shell.draft_matches(&scope));
            let draft = shell.drafts.edit(key);
            draft.input.append_paragraphs("keep");
            draft.add_attachments(vec![original; 3]);
            let scope = shell.handoff_scope().unwrap();
            let mut overflow = image_only;
            if let Item::Draft { text, .. } = &mut overflow { *text = "must not be appended".into(); }
            shell.apply_handoff(&scope, overflow, window, cx);
            assert_eq!(shell.drafts.get(&key).unwrap().attachments.len(), 4);
            assert_eq!(shell.drafts.get(&key).unwrap().input.text, "keep");
            let draft = shell.drafts.edit(key);
            draft.attachments.clear();
            draft.add_attachments(vec![Attachment::inline("pixel.jpg".into(), PromptBlock::Text {text:"project/path/pixel.jpg".into()})]);
            assert!(shell.outgoing(Kind::Draft,true).is_none());
            assert!(matches!(shell.outgoing(Kind::Draft,false), Some(Item::Draft {text,image:None,..}) if text == "keep"));
        })
    });
}

#[cfg(all(test, feature = "ui-tests"))]
#[gpui::test]
fn handoff_confirmation_cannot_send_after_a_draft_edit(cx: &mut gpui::TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let (view, cx) = super::node_actions::outlet_tests::window(cx, root.path());
    let answer = cx.update(|window, cx| {
        view.update(cx, |shell, cx| {
            let local = shell.node.clone();
            shell.set_test_goal_frame(work_core::RunPhase::Ready);
            shell.node = local;
            let key = shell.draft_key();
            shell.drafts.edit(key).input.append_paragraphs("first");
            shell.start_handoff(Action::Send(Kind::Draft), window, cx);
            assert!(shell.handoff.last.is_none());
            shell.drafts.edit(key).input.append_paragraphs("second");
            shell.tr("发送", "Send")
        })
    });
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer(answer);
    cx.run_until_parked();
    cx.update(|_, cx| {
        let shell = view.read(cx);
        assert!(shell.handoff.last.is_none());
        assert!(!shell.handoff.busy);
        assert_eq!(
            shell.drafts.get(&shell.draft_key()).unwrap().input.text,
            "first\n\nsecond"
        );
    });
}
