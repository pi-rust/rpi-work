//! Read-only registration diagnostics. Do not mount a component or read any payload.
use super::{Contribution, HOST_SLOT_OWNER, Key, Shell, UiAction, UiSlot};
use serde_json::{Value, json};
use work_plugin_api::{
    canonical_plugin_id,
    slots::{HOST_SLOTS, SlotContribution, SlotOperation},
};

impl Shell {
    pub(in crate::shell) fn desktop_plugin_slots(
        &self,
        plugin: Option<&str>,
    ) -> Result<Value, String> {
        let slots = UiSlot::ALL.iter().map(|slot| json!({
            "slot":slot.wire_name(), "panel":slot.is_panel(), "runAction":slot.is_contextual(),
            "decoration":slot.is_decoration(),"liveItems":slot.supports_live_items(),
        })).collect::<Vec<_>>();
        let host = HOST_SLOTS
            .iter()
            .map(|(name, key)| json!({"slot":name,"keyKind":key}))
            .collect::<Vec<_>>();
        let mut result = json!({"version":super::super::HOST_VERSION,"slots":slots,"owner":HOST_SLOT_OWNER,"hostSlots":host});
        if let Some(plugin) = plugin {
            let catalog = &self.desktop_plugins;
            let record = catalog
                .archives
                .records()
                .iter()
                .find(|r| r.manifest.id == plugin)
                .ok_or("Unknown installed plugin")?;
            let entries = record
                .manifest
                .contributions
                .iter()
                .filter_map(|item| {
                    let Contribution::Ui {
                        id,
                        slot,
                        scope,
                        action,
                        ..
                    } = item
                    else {
                        return None;
                    };
                    let key = Key {
                        plugin: plugin.to_owned(),
                        contribution: id.clone(),
                    };
                    let state = if !record.enabled {
                        "disabled"
                    } else if catalog.preferences.is_hidden(plugin, id)
                        || (*slot != UiSlot::SettingsSections && catalog.ui_hidden(plugin))
                    {
                        "hidden"
                    } else if catalog.entry(&key, *slot).is_none() {
                        "inactive"
                    } else if self.plugin_binding(*scope).is_none() {
                        "scopeUnavailable"
                    } else if self.plugin_binding(*scope).is_some_and(|binding| {
                        self.live_presentation(&key, &binding)
                            .is_some_and(|item| !item.visible)
                    }) {
                        "hiddenByPanel"
                    } else if self.plugin_ui.closed_tabs.contains(&key) {
                        "closed"
                    } else if matches!(action, Some(UiAction::RunAction { .. }))
                        && !record
                            .inspector_grants
                            .contains(work_plugin_api::TAKE_UI_ACTION)
                        || matches!(action, Some(UiAction::RunCommand { .. }))
                            && !record
                                .inspector_grants
                                .contains(work_plugin_api::TAKE_SLASH_COMMAND)
                    {
                        "grantRequired"
                    } else if let Some(
                        UiAction::RunAction { target }
                        | UiAction::OpenPanel { target }
                        | UiAction::RunCommand { target },
                    ) = action
                        && self
                            .resolve_panel_target(plugin.to_owned(), target.clone())
                            .is_none()
                    {
                        "targetUnavailable"
                    } else {
                        "eligible"
                    };
                    Some(json!({"id":id,"slot":slot,"scope":scope,"state":state}))
                })
                .collect::<Vec<_>>();
            result["contributions"] = Value::Array(entries);
            result["placements"] = Value::Array(
                record
                    .manifest
                    .slots
                    .contributions
                    .iter()
                    .map(|item| {
                        let state = if !record.enabled {
                            "disabled"
                        } else {
                            self.placement_state(plugin, item)
                        };
                        json!({"id":item.id,"target":item.target,"state":state})
                    })
                    .collect(),
            );
        }
        Ok(result)
    }

    fn placement_state(&self, plugin: &str, item: &SlotContribution) -> &'static str {
        let owner = canonical_plugin_id(&item.target.owner);
        let frame = self.desktop_plugins.nested.0.borrow();
        let name = &item.target.slot;
        if owner == HOST_SLOT_OWNER {
            let Some((_, key)) = HOST_SLOTS.iter().find(|(slot, _)| slot == name) else {
                return "unknownSlot";
            };
            if item.key.is_some() != key.is_some() {
                return "keyMismatch";
            }
        }
        let Some((_, manifest)) = frame
            .registrations
            .iter()
            .find(|(id, _)| canonical_plugin_id(id) == owner)
            .map(|(_, pair)| pair)
        else {
            return "ownerUnavailable";
        };
        let Some(declaration) = manifest.declarations.iter().find(|slot| slot.id == *name) else {
            return "unknownSlot";
        };
        let eligible = |id: &str, component: &str| {
            let key = Key {
                plugin: id.to_owned(),
                contribution: component.to_owned(),
            };
            self.desktop_plugins.entry(&key,UiSlot::NestedComponents).is_some_and(|entry|matches!(entry.view,Contribution::Ui{scope,..} if self.plugin_binding(*scope).is_some()))
        };
        if !eligible(plugin, &item.component) {
            return "inactive";
        }
        // Resolve against a private root. Live mount IDs and visibility sets must
        // never be changed by inspection. Dynamic keys still require a matching UI.
        let mut resolver = work_plugin_api::slots::SlotResolver::default();
        for (id, (_, spec)) in &frame.registrations {
            if resolver.set_plugin(id, spec.clone()).is_err() {
                return "inactive";
            }
        }
        let Ok(root) = resolver.mount_root(work_plugin_api::slots::SlotComponentId {
            plugin: owner.to_owned(),
            component: declaration.component.clone(),
        }) else {
            return "inactive";
        };
        let Ok(resolved) = resolver.resolve_filtered(root, name, item.key.as_deref(), eligible)
        else {
            return "inactive";
        };
        let matches = |candidate: &work_plugin_api::slots::SlotPlacement| {
            candidate.contribution.plugin == canonical_plugin_id(plugin)
                && candidate.contribution.id == item.id
        };
        if resolved
            .cycles
            .iter()
            .any(|id| id.plugin == canonical_plugin_id(plugin) && id.id == item.id)
        {
            return "cycle";
        }
        if item.operation == SlotOperation::Wrap && resolved.wrappers.iter().any(matches) {
            return "eligible";
        }
        match resolved.content {
            work_plugin_api::slots::SlotContent::Replace(selected) if !matches(&selected) => {
                "replaced"
            }
            work_plugin_api::slots::SlotContent::Add(list) if !list.iter().any(matches) => {
                "lowerPriority"
            }
            _ => "eligible",
        }
    }
}
