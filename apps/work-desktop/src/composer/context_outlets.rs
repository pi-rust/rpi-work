//! Only host-generated handles identify a preview or a group of reference chips.
//! Recompute eligibility on activation and when a panel claims its action.
use super::{Context, Div, Shell, UiSlot, div};
use gpui::prelude::*;
use std::hash::{BuildHasher, Hash, Hasher};

enum Target {
    Session,
    Instance(String),
    Unrelated,
}

impl Shell {
    pub(super) fn reference_group_key(&self) -> Option<String> {
        let draft = self.drafts.get(&self.draft_key())?;
        if draft.references.is_empty() {
            return None;
        }
        // A restore may reuse chip IDs. Bind the ordered snapshot, including any
        // changed paths, with a private salt which resets on session changes.
        let mut key = self.composer.extensions.reference_keys.build_hasher();
        self.navigation_revision.hash(&mut key);
        self.session.hash(&mut key);
        for item in &draft.references {
            (item.id, &item.path, &item.revision).hash(&mut key);
        }
        Some(format!("{:016x}", key.finish()))
    }

    fn composer_context_target(&self, slot: UiSlot) -> Option<Target> {
        let target = match slot {
            UiSlot::ContextSourceProviders
            | UiSlot::ContextMemorySections
            | UiSlot::ContextItemActions
            | UiSlot::ContextReferenceActions
                if !self.composer_input_visible() =>
            {
                return None;
            }
            UiSlot::ContextSourceProviders | UiSlot::ContextMemorySections => Target::Session,
            UiSlot::ContextBudgetItems => {
                self.preferences.show_context.then_some(Target::Session)?
            }
            UiSlot::ContextCompressionActions => {
                self.can_compact_for_recovery().then_some(Target::Session)?
            }
            UiSlot::ContextReferenceActions => Target::Instance(self.reference_group_key()?),
            UiSlot::ContextItemActions => {
                let offer = self.composer.extensions.offer.as_ref()?;
                return Some(Target::Instance(offer.selected_key(self)?.to_owned()));
            }
            _ => return Some(Target::Unrelated),
        };
        self.context_recipient()?;
        Some(target)
    }

    pub(in crate::shell) fn context_outlet_current(
        &self,
        slot: UiSlot,
        instance: Option<&str>,
    ) -> bool {
        match self.composer_context_target(slot) {
            Some(Target::Unrelated) => true,
            Some(Target::Session) => instance.is_none(),
            Some(Target::Instance(key)) => instance == Some(key.as_str()),
            None => false,
        }
    }

    pub(in crate::shell::composer_view) fn context_controls(
        &self,
        slot: UiSlot,
        title: &'static str,
        cx: &Context<Self>,
    ) -> Option<Div> {
        if !self.has_plugin_slot(slot) {
            return None;
        }
        let target = self.composer_context_target(slot)?;
        let instance = match &target {
            Target::Instance(key) => Some(key.as_str()),
            _ => None,
        };
        let outlet = self.plugin_outlet(slot, instance, cx)?;
        Some(
            div()
                .flex()
                .flex_wrap()
                .min_w_0()
                .items_center()
                .gap_1()
                .child(self.text(title, 12., self.palette.muted).flex_none())
                .child(outlet),
        )
    }
}
