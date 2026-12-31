//! Composer contributions never receive editor, clipboard, microphone or file data.

use super::Shell;
use crate::{data::Node, shell::DraftKey};
use gpui::{AnyElement, Context, Div, Window, div, prelude::*, px};
use std::{path::PathBuf, rc::Rc};
use work_plugin_api::UiSlot;

#[path = "context_offer.rs"]
mod context_offer;
#[path = "context_outlets.rs"]
mod context_outlets;

const EXTENSIONS_HEIGHT: f32 = 112.;

#[derive(Default)]
pub(super) struct Extensions {
    send_menu: Option<(DraftKey, u64)>,
    offer: Option<context_offer::Offer>,
    reference_keys: std::hash::RandomState,
    drop: Option<PendingDrop>,
}

struct PendingDrop {
    identity: Rc<()>,
    paths: Vec<PathBuf>,
    key: DraftKey,
    navigation: u64,
    node: Option<Node>,
}

impl PendingDrop {
    fn current(&self, shell: &Shell) -> bool {
        self.key == shell.draft_key()
            && self.navigation == shell.navigation_revision
            && match (&self.node, &shell.node) {
                (Some(old), Some(node)) => old.same_connection(node),
                (None, None) => true,
                _ => false,
            }
    }
}

impl Shell {
    pub(in crate::shell) fn expire_composer_extensions(&mut self) {
        let state = &self.composer.extensions;
        let stale_offer = state
            .offer
            .as_ref()
            .is_some_and(|offer| !offer.current(self));
        let stale_drop = state.drop.as_ref().is_some_and(|drop| !drop.current(self));
        let close_menu = state.send_menu.is_some_and(|key| {
            key != self.composer_revision()
                || !self.draft_context_available()
                || !self.has_plugin_slot(UiSlot::ComposerSendMenu)
        });
        let state = &mut self.composer.extensions;
        if stale_offer {
            state.offer = None;
        }
        if stale_drop {
            state.drop = None;
        }
        if close_menu {
            state.send_menu = None;
        }
    }

    pub(super) fn composer_extensions(
        &self,
        has_content: bool,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        if !self.desktop_plugins.has_indexed_outlets() {
            return None;
        }
        let committed = has_content && !self.composer_is_marked();
        let groups = [
            (UiSlot::ComposerPasteActions, self.tr("粘贴", "Paste"), true),
            (UiSlot::ComposerVoiceActions, self.tr("语音", "Voice"), true),
            (
                UiSlot::ComposerDraftActions,
                self.tr("草稿", "Draft"),
                committed,
            ),
            (
                UiSlot::ComposerContextProviders,
                self.tr("上下文来源", "Context sources"),
                true,
            ),
            (
                UiSlot::ContextSourceProviders,
                self.tr("会话上下文来源", "Session context sources"),
                true,
            ),
            (
                UiSlot::ContextMemorySections,
                self.tr("会话记忆", "Session memory"),
                true,
            ),
            (
                UiSlot::ComposerTokenBudget,
                self.tr("用量预算", "Token budget"),
                true,
            ),
            (
                UiSlot::ComposerPreflightSections,
                self.tr("发送前检查", "Preflight checks"),
                committed,
            ),
        ];
        let mut sections = groups
            .into_iter()
            .filter(|(_, _, visible)| *visible)
            .filter_map(|(slot, title, _)| self.context_controls(slot, title, cx))
            .peekable();
        sections.peek()?;
        Some(
            div()
                .id("composer-extensions")
                .flex()
                .flex_wrap()
                .items_center()
                .gap_2()
                .max_h(px(EXTENSIONS_HEIGHT))
                .overflow_y_scroll()
                .children(sections)
                .into_any_element(),
        )
    }

    pub(super) fn send_menu(&self, cx: &Context<Self>) -> Option<Div> {
        let actions = self.plugin_outlet(UiSlot::ComposerSendMenu, None, cx)?;
        let key = self.composer_revision();
        let open = self.composer.extensions.send_menu == Some(key);
        let trigger = self
            .selectable_button("composer-send-menu", open)
            .debug_selector(|| "composer-send-menu".into())
            .child(self.text(self.tr("发送选项", "Send options"), 12., self.palette.muted))
            .on_click(cx.listener(move |shell, _, window, cx| {
                if shell.draft_context_available() && key == shell.composer_revision() {
                    shell.composer.extensions.send_menu = (!open).then_some(key);
                    if open {
                        shell.focus_composer(window);
                    }
                    cx.notify();
                }
            }));
        Some(
            div()
                .flex()
                .min_w_0()
                .items_center()
                .flex_wrap()
                .child(self.navigation_control(trigger, self.draft_context_available()))
                .when(open, |row| row.child(actions)),
        )
    }

    // A drop is still a native attachment gesture without a visible contribution.
    // With suggestions, hold only the paths until the host's Add button is clicked.
    pub(in crate::shell) fn suggest_drop_handlers(
        &mut self,
        paths: &[PathBuf],
        cx: &mut Context<Self>,
    ) -> bool {
        self.composer.extensions.drop = None;
        if paths.is_empty()
            || self
                .plugin_outlet(UiSlot::ComposerDropHandlers, None, cx)
                .is_none()
        {
            return false;
        }
        if paths.len() >= rpi_extcore::prompt::MAX_CONTENT_BLOCKS {
            self.drafts.edit(self.draft_key()).attachment_notice = Some(
                self.tr(
                    "请选择少于 64 个附件。",
                    "Select fewer than 64 attachments.",
                )
                .into(),
            );
        } else {
            self.composer.extensions.drop = Some(PendingDrop {
                identity: Rc::new(()),
                paths: paths.to_vec(),
                key: self.draft_key(),
                navigation: self.navigation_revision,
                node: self.node.clone(),
            });
        }
        cx.notify();
        true
    }

    fn resolve_drop(
        &mut self,
        identity: &Rc<()>,
        add: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.draft_context_available()
            || !self
                .composer
                .extensions
                .drop
                .as_ref()
                .is_some_and(|drop| Rc::ptr_eq(&drop.identity, identity) && drop.current(self))
        {
            return;
        }
        if add
            && (!self.supports_attachments() || self.drafts.loading_attachments(self.draft_key()))
        {
            return;
        }
        if let Some(drop) = self.composer.extensions.drop.take()
            && add
        {
            self.add_dropped_paths(drop.paths, cx);
        }
        self.focus_composer(window);
        cx.notify();
    }

    pub(super) fn drop_suggestions(&self, cx: &Context<Self>) -> Option<Div> {
        let drop = self
            .composer
            .extensions
            .drop
            .as_ref()
            .filter(|drop| drop.current(self))?;
        let button = |id: &'static str, label, add| {
            let identity = drop.identity.clone();
            self.navigation_control(self.button(id, label), self.draft_context_available())
                .debug_selector(move || id.into())
                .on_click(cx.listener(move |shell, _, window, cx| {
                    shell.resolve_drop(&identity, add, window, cx)
                }))
        };
        let can_add =
            self.supports_attachments() && !self.drafts.loading_attachments(self.draft_key());
        let title = format!(
            "{} · {}",
            self.tr("待添加文件", "Dropped files"),
            drop.paths.len()
        );
        Some(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .min_w_0()
                .gap_1()
                .child(self.text(title, 12., self.palette.text))
                .when(can_add, |row| {
                    row.child(button(
                        "composer-drop-add",
                        self.tr("添加为附件", "Add as attachments"),
                        true,
                    ))
                })
                .child(button(
                    "composer-drop-cancel",
                    self.tr("取消", "Cancel"),
                    false,
                ))
                .children(self.plugin_outlet(UiSlot::ComposerDropHandlers, None, cx)),
        )
    }
}
