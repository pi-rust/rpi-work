//! Device contributions can use an exact public ID for presentation. A missing
//! key gives no access to private identifiers, fields, searches or diagnostics.
use super::{ProviderSearch, Shell, cards, definition::Editor, public_provider_id};
use gpui::{Context, Div};
use work_core::api::ProviderCatalog;
use work_plugin_api::UiSlot;

impl Shell {
    fn provider_outlet_catalog(&self) -> Option<&ProviderCatalog> {
        let panel = &self.provider_settings;
        if !self.model_settings_open()
            || !self
                .node
                .as_ref()
                .is_some_and(|node| node.is_local() || self.remote_online())
            || panel.default_draft.is_some()
            || panel.discard_confirmation
            || panel.editor.is_some()
            || panel.subscription.is_some()
            || panel.pending.is_some()
            || panel.writing
        {
            return None;
        }
        panel.saved_catalog(&self.navigation_node_key())
    }

    pub(super) fn provider_outlet(
        &self,
        slot: UiSlot,
        key: Option<&str>,
        cx: &Context<Self>,
    ) -> Option<Div> {
        if !self.has_plugin_slot(slot) {
            return None;
        }
        // Rows already passed matching_providers. Repeat that search only on
        // dispatch, never once per row during layout.
        if matches!(
            slot,
            UiSlot::ProviderRowActions | UiSlot::ProviderStatusItems
        ) {
            if self.provider_settings.editing() || self.provider_outlet_catalog().is_none() {
                return None;
            }
        } else if !self.model_outlet_current(slot, key) {
            return None;
        }
        self.model_outlet(slot, key, cx)
    }

    /// Recheck the original control at dispatch, before dismissing its surface.
    pub(in crate::shell) fn model_outlet_current(
        &self,
        slot: UiSlot,
        instance: Option<&str>,
    ) -> bool {
        use UiSlot::*;
        let panel = &self.provider_settings;
        match slot {
            ModelPickerHeader | ModelPickerFooter => {
                return self.composer.config.menu_open() && self.composer_model_key() == instance;
            }
            ProviderRowActions
            | ProviderStatusItems
            | ProviderHealthActions
            | ProviderSetupProviders
            | ModelParametersSections
            | ModelCostItems => {}
            _ => return true,
        }
        let Some(catalog) = self.provider_outlet_catalog() else {
            return false;
        };
        match slot {
            ProviderRowActions | ProviderStatusItems => {
                !panel.editing()
                    && cards::provider_row_current(
                        catalog,
                        &panel.search_query(ProviderSearch::Models),
                        instance,
                    )
            }
            ProviderSetupProviders => {
                instance.is_none()
                    && panel.choosing_provider()
                    && panel.writable_catalog().is_some()
            }
            ProviderHealthActions => panel
                .definition
                .as_ref()
                .and_then(Editor::library_provider)
                .is_some_and(|id| {
                    panel.provider_entry(id).is_some() && public_provider_id(id) == instance
                }),
            ModelParametersSections | ModelCostItems => {
                matches!(&panel.definition, Some(Editor::Definition(draft)) if draft.model_outlet_active() && draft.model_outlet_key() == instance)
            }
            _ => false,
        }
    }
}
