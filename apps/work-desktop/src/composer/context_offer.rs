//! An offer is ephemeral. Only the host's confirmation copies plain text to a draft.

use super::{DraftKey, Node, Rc, Shell, UiSlot};
use crate::prompt::SubmittedDraft;
use gpui::{Context, Div, Window, div, prelude::*, px};
use serde_json::{Value, json};
use std::collections::HashSet;
use work_plugin_api::Contribution;

// Limits for untrusted panel messages, counted in UTF-8 bytes before rendering.
const MAX_ITEMS: usize = 16;
const MAX_ID: usize = 64;
const MAX_TITLE: usize = 160;
const MAX_TEXT: usize = 8 * 1024;
const MAX_TOTAL: usize = 32 * 1024;
const PREVIEW_HEIGHT: f32 = 132.;
// Capability identifier defined by the desktop bridge.
use work_plugin_api::OFFER_CONTEXT;

struct Item {
    title: String,
    text: String,
    tokens: Option<u32>,
}

fn safe_text(value: &str, multiline: bool) -> bool {
    !value.trim().is_empty() && value.chars().all(|ch| {
        if multiline && matches!(ch, '\n' | '\t' | '\r') { return true; }
        !ch.is_control() && !matches!(ch, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    })
}

fn parse_offer(value: &Value) -> Option<Vec<Item>> {
    let object = value.as_object()?;
    let items = object.get("items")?.as_array()?;
    if object.len() != 1 || !(1..=MAX_ITEMS).contains(&items.len()) {
        return None;
    }
    let mut remaining = MAX_TOTAL;
    let mut ids = HashSet::new();
    items
        .iter()
        .map(|value| {
            let item = value.as_object()?;
            let id = item.get("id")?.as_str()?;
            let title = item.get("title")?.as_str()?;
            let text = item.get("text")?.as_str()?;
            let tokens = match item.get("tokens") {
                Some(n) => Some(u32::try_from(n.as_u64()?).ok()?),
                None => None,
            };
            if item.len() != 3 + usize::from(tokens.is_some())
                || id.is_empty()
                || id.len() > MAX_ID
                || !id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_:.".contains(&b))
                || !ids.insert(id)
                || title.len() > MAX_TITLE
                || !safe_text(title, false)
                || text.len() > MAX_TEXT
                || !safe_text(text, true)
            {
                return None;
            }
            remaining = remaining.checked_sub(id.len() + title.len() + text.len())?;
            Some(Item {
                title: title.into(),
                text: text.into(),
                tokens,
            })
        })
        .collect()
}

pub(super) struct Offer {
    identity: Rc<()>,
    plugin: String,
    items: Vec<Item>,
    selected: Option<usize>,
    selection_key: String,
    node: Node,
    session: String,
    key: DraftKey,
    navigation: u64,
    registration: u64,
    preferences: u64,
    draft: Option<SubmittedDraft>,
    counts: (usize, usize, usize),
}

impl Offer {
    pub(super) fn selected_key(&self, shell: &Shell) -> Option<&str> {
        self.selected?;
        self.current(shell).then_some(self.selection_key.as_str())
    }

    pub(super) fn current(&self, shell: &Shell) -> bool {
        self.key == shell.draft_key()
            && self.navigation == shell.navigation_revision
            && self.registration == shell.desktop_plugins.archives.revision
            && self.preferences == shell.desktop_plugins.preferences.revision()
            && shell
                .node
                .as_ref()
                .is_some_and(|node| self.node.same_connection(node))
            && shell.context_session(&self.plugin) == Some(self.session.as_str())
            && {
                let (draft, counts) = shell.context_draft();
                self.draft == draft && self.counts == counts
            }
    }
}

impl Shell {
    pub(super) fn context_recipient(&self) -> Option<&str> {
        let node = self.node.as_ref()?;
        let project = self.snapshot.projects.get(self.project?)?;
        let session = self.snapshot.sessions.get(self.session?)?;
        let frame = self.runtime.frame.as_ref()?;
        let access = frame.access.as_ref()?;
        if project.removed
            || session.deleted
            || session.project_id != project.id
            || frame.session_id != session.id
            || !self.session_controls().online
            || (!node.is_local() && !self.remote_online())
            || !access.descriptor.supports("prompt")
            || !access.supports_command("prompt")
            || self.drafts.loading_attachments(self.draft_key())
            || self
                .drafts
                .get(&self.draft_key())
                .is_some_and(|draft| !draft.input.is_committed() || draft.pending().submitting)
        {
            return None;
        }
        Some(&session.id)
    }

    fn context_session(&self, plugin: &str) -> Option<&str> {
        let session = self.context_recipient()?;
        // The bridge authenticates the calling panel and its scope. Recheck the
        // active registry on every host gesture, including after a grant change.
        let catalog = &self.desktop_plugins;
        let record = catalog
            .archives
            .records()
            .iter()
            .find(|record| record.enabled && record.manifest.id == plugin)?;
        if !record.inspector_grants.contains(OFFER_CONTEXT)
            || catalog.ui_hidden(plugin)
            || ![
                UiSlot::ComposerContextProviders,
                UiSlot::ContextSourceProviders,
            ]
            .into_iter()
            .any(|slot| {
                record.manifest.contributions.iter().any(|entry| {
                    matches!(entry,
                            Contribution::Ui { slot: declared, id, .. }
                                if *declared == slot && !catalog.preferences.is_hidden(plugin, id))
                }) && self
                    .plugin_commands(slot)
                    .iter()
                    .any(|entry| entry.detail == plugin && self.search_plugin_available(entry))
            })
        {
            return None;
        }
        Some(session)
    }

    fn context_draft(&self) -> (Option<SubmittedDraft>, (usize, usize, usize)) {
        let Some(draft) = self.drafts.get(&self.draft_key()) else {
            return Default::default();
        };
        (
            Some(draft.submitted()),
            (
                draft.attachments.len(),
                draft.references.len(),
                draft.feedback.len(),
            ),
        )
    }

    /// Publish choices from the authorized panel without reading or changing the draft for the caller.
    pub(in crate::shell) fn offer_plugin_context(
        &mut self,
        plugin: &str,
        items: Value,
        cx: &mut Context<Self>,
    ) -> Result<Value, String> {
        let invalid = self.tr(
            "上下文来源已失效。",
            "Context provider is no longer available.",
        );
        let session = self.context_session(plugin).ok_or(invalid)?.to_owned();
        let items = parse_offer(&items).ok_or_else(|| {
            self.tr(
                "上下文条目无效或过大。",
                "Invalid or oversized context items.",
            )
        })?;
        let count = items.len();
        let (draft, counts) = self.context_draft();
        self.composer.extensions.offer = Some(Offer {
            identity: Rc::new(()),
            plugin: plugin.into(),
            items,
            selected: None,
            selection_key: String::new(),
            node: self.node.clone().ok_or(invalid)?,
            session,
            key: self.draft_key(),
            navigation: self.navigation_revision,
            registration: self.desktop_plugins.archives.revision,
            preferences: self.desktop_plugins.preferences.revision(),
            draft,
            counts,
        });
        cx.notify();
        Ok(json!({"offered":count}))
    }

    fn choose_context(&mut self, identity: &Rc<()>, index: Option<usize>, cx: &mut Context<Self>) {
        if !self.draft_context_available() {
            return;
        }
        self.expire_composer_extensions();
        let pending = &mut self.composer.extensions.offer;
        if let Some(offer) = pending
            && Rc::ptr_eq(&offer.identity, identity)
        {
            if let Some(index) = index {
                offer.selected = (index < offer.items.len()).then_some(index);
                // Neither the provider's item ID nor its position belongs in another panel.
                offer.selection_key = uuid::Uuid::new_v4().simple().to_string();
            } else {
                *pending = None;
            }
            cx.notify();
        }
    }

    fn confirm_context(
        &mut self,
        identity: &Rc<()>,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.draft_context_available() {
            return;
        }
        self.expire_composer_extensions();
        let pending = &mut self.composer.extensions.offer;
        let Some(offer) = pending.as_ref() else {
            return;
        };
        if !Rc::ptr_eq(&offer.identity, identity) || offer.selected != Some(index) {
            return;
        }
        if let Some(offer) = pending.take()
            && let Some(item) = offer.items.get(index)
        {
            self.append_context_text(&item.text, window, cx);
            cx.notify();
        }
    }

    pub(in crate::shell::composer_view) fn context_preview(
        &self,
        cx: &Context<Self>,
    ) -> Option<Div> {
        // The composer synchronizes pending offers before each render.
        let offer = self.composer.extensions.offer.as_ref()?;
        let enabled = self.draft_context_available();
        let identity = offer.identity.clone();
        let title = format!(
            "{} · {}",
            self.tr("插件上下文", "Plugin context"),
            offer.plugin
        );
        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .min_w_0()
            .child(
                self.text(title, 12., self.palette.text)
                    .min_w_0()
                    .truncate(),
            )
            .child(
                self.navigation_control(
                    self.button("context-dismiss", self.tr("取消", "Cancel")),
                    enabled,
                )
                .debug_selector(|| "context-dismiss".into())
                .on_click(cx.listener(move |shell, _, window, cx| {
                    shell.choose_context(&identity, None, cx);
                    shell.focus_composer(window);
                })),
            );
        let choices = div()
            .id("context-choices")
            .flex()
            .min_w_0()
            .overflow_x_scroll()
            .gap_1()
            .children(offer.items.iter().enumerate().map(|(index, item)| {
                let identity = offer.identity.clone();
                let label = match item.tokens {
                    Some(tokens) => {
                        format!("{} · ≈{tokens} {}", item.title, self.tr("Token", "tokens"))
                    }
                    None => item.title.clone(),
                };
                let button = self
                    .selectable_button(("context-choice", index), offer.selected == Some(index))
                    .debug_selector(move || format!("context-choice-{index}"))
                    .max_w(px(super::super::COMPOSER_PLUGIN_WIDTH))
                    .child(
                        self.text(label, 12., self.palette.text)
                            .min_w_0()
                            .truncate(),
                    )
                    .on_click(cx.listener(move |shell, _, _, cx| {
                        shell.choose_context(&identity, Some(index), cx)
                    }));
                self.navigation_control(button, enabled)
            }));
        Some(
            div()
                .flex()
                .flex_col()
                .min_w_0()
                .gap_1()
                .child(header)
                .child(choices)
                .when_some(offer.selected, |row, index| {
                    let identity = offer.identity.clone();
                    row.child(
                        div()
                            .id(("context-body", index))
                            .max_h(px(PREVIEW_HEIGHT))
                            .min_w_0()
                            .overflow_y_scroll()
                            .bg(self.palette.subtle)
                            .p_2()
                            .child(self.text(
                                offer.items[index].text.clone(),
                                13.,
                                self.palette.text,
                            )),
                    )
                    .children(self.context_controls(
                        UiSlot::ContextItemActions,
                        self.tr("条目操作", "Item actions"),
                        cx,
                    ))
                    .child(
                        div().flex().child(
                            self.navigation_control(
                                self.button(
                                    "context-confirm",
                                    self.tr("确认追加到草稿", "Confirm and append to draft"),
                                ),
                                enabled,
                            )
                            .debug_selector(|| "context-confirm".into())
                            .on_click(cx.listener(
                                move |shell, _, window, cx| {
                                    shell.confirm_context(&identity, index, window, cx)
                                },
                            )),
                        ),
                    )
                }),
        )
    }
}

#[cfg(test)]
#[path = "extension_tests.rs"]
mod tests;
