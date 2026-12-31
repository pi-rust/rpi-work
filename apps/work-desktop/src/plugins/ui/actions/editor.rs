//! A single bounded offer consumes a reference issued for a current local editor gesture.
use super::{ActionTarget, App, Context, ContextAction, Invocation, Shell};
use crate::shell::project_files::EditorStamp;
use serde_json::{Value, json};
use std::{sync::Arc, time::Instant};
use work_core::components::editor::{Item, Offer};
use work_plugin_api::{OFFER_EDITOR_SERVICES, UiScope};

const STALE: &str = "editor_offer_expired";

pub(in crate::shell::desktop_plugins::ui) struct EditorOffer {
    owner: Arc<()>,
    invocation: Invocation,
    items: Vec<Item>,
}

impl Shell {
    pub(super) fn editor_gesture(&self, action: &ContextAction, cx: &App) -> Option<EditorStamp> {
        if action.source.binding.scope != UiScope::Project
            || !self.context_granted(&action.source.key.plugin, OFFER_EDITOR_SERVICES)
        {
            return None;
        }
        let path = match action.target.as_ref() {
            ActionTarget::EditorSelection { path, .. } | ActionTarget::Editor { path } => path,
            ActionTarget::Outlet { instance: Some(id) }
                if action.slot.wire_name().starts_with("editor.") =>
            {
                id
            }
            _ => return None,
        };
        self.editor_stamp(path, cx)
    }

    pub(in crate::shell::desktop_plugins::ui) fn offer_editor_services(
        &mut self,
        token: &Arc<()>,
        args: Value,
        cx: &mut Context<Self>,
    ) -> Result<Value, String> {
        let Offer { reference, items } = Offer::parse(args)?;
        let pending = self
            .plugin_ui
            .document_for(token)
            .and_then(|d| d.invocation.as_ref())
            .ok_or(STALE)?;
        if pending.reference.as_deref() != Some(&reference)
            || pending.editor.is_none()
            || !self.invocation_current(token, pending, cx)
            || self.editor_gesture(&pending.action, cx) != pending.editor
        {
            return Err(STALE.into());
        }
        if !self.editor_items_valid(&items) {
            return Err("invalidEditorOffer".into());
        }
        let mut invocation = self
            .plugin_ui
            .document_for_mut(token)
            .and_then(|d| d.invocation.take())
            .ok_or(STALE)?;
        // The gesture remains bound to the originating selection but does not
        // need to keep attachment bytes alive while the review is displayed.
        invocation.payload = None;
        let count = items.len();
        let owner = token.clone();
        let timer = cx
            .background_executor()
            .timer(invocation.expires.saturating_duration_since(Instant::now()));
        self.plugin_ui.editor_offer = Some(EditorOffer {
            owner: owner.clone(),
            invocation,
            items,
        });
        cx.spawn(async move |this, cx| {
            timer.await;
            let _ = this.update(cx, |shell, cx| {
                if shell.plugin_ui.editor_offer.as_ref().is_some_and(|o| {
                    Arc::ptr_eq(&o.owner, &owner)
                        && o.invocation.reference.as_deref() == Some(&reference)
                }) {
                    shell.clear_editor_offer(cx);
                }
            });
        })
        .detach();
        cx.notify();
        Ok(json!({"offered":count}))
    }

    pub(in crate::shell) fn has_editor_offer(&self) -> bool {
        self.plugin_ui.editor_offer.is_some()
    }
    pub(in crate::shell) fn editor_offer_identity(&self) -> Option<&str> {
        self.plugin_ui
            .editor_offer
            .as_ref()?
            .invocation
            .reference
            .as_deref()
    }
    pub(in crate::shell) fn current_editor_offer(&self, cx: &App) -> Option<(&str, &[Item])> {
        let offer = self.plugin_ui.editor_offer.as_ref()?;
        let invocation = &offer.invocation;
        let action = &invocation.action;
        if !self.invocation_current(&offer.owner, invocation, cx)
            || self.editor_gesture(action, cx) != invocation.editor
        {
            return None;
        }
        Some((&action.source.key.plugin, &offer.items))
    }
    pub(in crate::shell) fn editor_item_current(
        &self,
        plugin: &str,
        item: &Item,
        cx: &App,
    ) -> bool {
        self.current_editor_offer(cx)
            .is_some_and(|(id, items)| id == plugin && items.contains(item))
    }
    pub(in crate::shell) fn clear_editor_offer(&mut self, cx: &mut Context<Self>) {
        self.plugin_ui.editor_offer = None;
        cx.notify();
    }
}

#[cfg(all(test, feature = "ui-tests"))]
impl Shell {
    pub(in crate::shell) fn editor_test_take(&mut self, cx: &App) -> Option<(Arc<()>, Value)> {
        let token = self
            .plugin_ui
            .document(work_plugin_api::UiSlot::BottomPanels)
            .expect("bottom panel did not open")
            .request
            .clone();
        if let Some(pending) = self.plugin_ui.document_for(&token)?.invocation.as_ref() {
            assert!(
                self.invocation_current(&token, pending, cx),
                "stale panel or selection"
            );
            assert!(pending.editor.is_some(), "missing editor gesture");
            assert!(
                self.editor_gesture(&pending.action, cx) == pending.editor,
                "document changed before claim"
            );
        }
        Some((token.clone(), self.take_ui_action(&token, cx)?))
    }
    pub(in crate::shell) fn editor_test_offer(
        &mut self,
        token: &Arc<()>,
        value: Value,
        cx: &mut Context<Self>,
    ) -> Result<Value, String> {
        self.offer_editor_services(token, value, cx)
    }
}
