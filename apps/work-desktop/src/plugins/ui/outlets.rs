//! Workbench contributions share the same validated actions and navigation scope.
use super::{ActionTarget, Context, Shell, Surface, UiSlot, Window};
use gpui::AnyElement;
use serde_json::Value;
impl Shell {
    pub(super) fn browser_snapshot(&self) -> Option<(u64, u64, Option<String>)> {
        let id = self.selected_browser_tab()?;
        Some((id, self.browser.automation_epoch, self.browser_origin(id)))
    }
    pub(in crate::shell) fn plugin_outlet(
        &self,
        slot: UiSlot,
        instance: Option<&str>,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        if !slot.is_outlet() || !self.has_plugin_slot(slot) {
            return None;
        }
        let target = ActionTarget::Outlet {
            instance: instance.map(str::to_owned),
        };
        self.plugin_component_group(slot, target, cx)
    }
    // An editor may veto closing to protect unsaved changes. Never click through
    // a confirmation or deliver a form to a panel hidden behind that editor.
    pub(super) fn exit_plugin_settings(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.settings_plugin_open() {
            let editing = self.provider_settings.editing();
            self.close_settings(window, cx);
            if editing && !self.provider_settings.editing() && self.settings_plugin_open() {
                self.close_settings(window, cx);
            }
        }
        !self.settings_plugin_open()
    }
    pub(super) fn submit_plugin_form(
        &mut self,
        source: Surface,
        slot: UiSlot,
        value: Value,
        context: Option<ActionTarget>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((_, action, _)) = self
            .context_actions(
                slot,
                ActionTarget::Form {
                    fields: value,
                    source: context.map(Box::new),
                },
            )
            .into_iter()
            .find(|(_, a, _)| a.source == source)
        else {
            return;
        };
        if !slot.is_outlet() && !self.exit_plugin_settings(window, cx) {
            return;
        }
        self.run_context_action(action, window, cx);
    }
}
