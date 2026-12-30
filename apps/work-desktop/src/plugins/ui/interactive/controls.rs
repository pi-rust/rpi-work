//! A live panel may publish its own buttons. The host never evaluates a selector
//! or a script from a plugin, and only delivers a click to the original mount.
use super::{Document, Shell, UiSlot, Window};
use crate::shell::desktop_tools::ui::Control;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashSet;
use work_plugin_api::SET_UI_CONTROLS;

const MAX_BUTTONS: usize = 32;
const MAX_LABEL_BYTES: usize = 120;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Button {
    id: String,
    label: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Buttons {
    expected: Option<String>,
    items: Vec<Button>,
}

pub(super) struct Registration {
    navigation: u64,
    key: uuid::Uuid,
    items: Vec<Button>,
}
impl Registration {
    pub(super) fn parse(
        value: Value,
        navigation: u64,
        current: Option<&Self>,
    ) -> Result<Self, String> {
        let Buttons { items, expected } =
            serde_json::from_value(value).map_err(|_| "Expected a button list")?;
        if let Some(expected) = expected
            && current.is_none_or(|c| c.key.to_string() != expected)
        {
            return Err("Plugin control registration expired".into());
        }
        let mut seen = HashSet::new();
        if items.len() > MAX_BUTTONS
            || items.iter().any(|b| {
                !work_plugin_api::is_plugin_id(&b.id)
                    || !seen.insert(&b.id)
                    || b.label.trim().is_empty()
                    || b.label.len() > MAX_LABEL_BYTES
                    || b.label.chars().any(char::is_control)
            })
        {
            return Err("Invalid, duplicate or excessive panel controls".into());
        }
        Ok(Self {
            navigation,
            key: uuid::Uuid::new_v4(),
            items,
        })
    }
    pub(super) fn receipt(&self) -> Value {
        json!({"registration":self.key.to_string(),"count":self.items.len()})
    }
}

impl Shell {
    fn visit_panel_controls(
        &self,
        window: &Window,
        mut visit: impl FnMut(&str, &str, &super::Mount, &Registration, &str, &Button),
    ) {
        for &slot in UiSlot::PANELS {
            let Some(doc) = self.plugin_ui.document(slot) else {
                continue;
            };
            let Some(Ok(Some(Document::Interactive(panel)))) = &doc.result else {
                continue;
            };
            let Some(mount) = &panel.mount else { continue };
            let Some(reg) = &mount.controls else { continue };
            let key = &doc.surface.key;
            if reg.navigation != self.navigation_revision
                || panel.error.is_some()
                || !self.live_inspector(&doc.request, window)
                || !self.desktop_plugins.archives.records().iter().any(|r| {
                    r.enabled
                        && r.manifest.id == key.plugin
                        && r.sha256 == panel.sha256
                        && r.inspector_grants.contains(SET_UI_CONTROLS)
                })
            {
                continue;
            }
            for button in &reg.items {
                let id = format!(
                    "plugin/{}/{}/{}/{}",
                    key.plugin, key.contribution, reg.key, button.id
                );
                visit(&key.plugin, &panel.sha256, mount, reg, &id, button);
            }
        }
    }
    pub(in crate::shell) fn panel_controls(&self, window: &Window, controls: &mut Vec<Control>) {
        self.visit_panel_controls(window, |plugin, _, _, _, id, button| {
            controls.push(Control::plugin(
                id.to_owned(),
                format!("{plugin} · {}", button.label),
            ))
        });
    }
    pub(in crate::shell) fn activate_panel_control(
        &self,
        target: &str,
        window: &Window,
    ) -> Result<(), String> {
        let mut result = Err("Plugin control expired".to_string());
        self.visit_panel_controls(window, |plugin, digest, mount, reg, id, button| {
            if target != id {
                return;
            }
            let admission = work_host::plugins::Store::admit_inspector_call(
                self.desktop_plugins.archives.revision,
                plugin,
                digest,
                SET_UI_CONTROLS,
            );
            result = admission.map(|_guard| {
                let event = json!({
                    "type":"hostState", "field":"uiControl",
                    "value":{"id":button.id,"registration":reg.key.to_string()}
                });
                mount.view.event(&event);
            });
        });
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn re_registration_invalidates_ids_and_rejects_ambiguous_buttons() {
        let item = json!({"id":"refresh","label":"Refresh"});
        let parse = |items| Registration::parse(json!({"items":items}), 1, None);
        let first = parse(json!([item])).unwrap();
        let next = parse(json!([item])).unwrap();
        assert_ne!(first.key, next.key);
        let withdraw = json!({"items":[],"expected":first.key.to_string()});
        assert!(Registration::parse(withdraw.clone(), 1, Some(&next)).is_err());
        assert!(Registration::parse(withdraw, 1, Some(&first)).is_ok());
        assert_eq!(parse(json!([])).unwrap().receipt()["count"], 0);
        for invalid in [
            json!([item, item]),
            json!([{"id":"host/x","label":"x"}]),
            json!([{"id":"x","label":"x","action":"files.save"}]),
            json!([{"id":"x","label":"x\n"}]),
            json!(vec![item; MAX_BUTTONS + 1]),
        ] {
            assert!(parse(invalid.clone()).is_err(), "{invalid}");
        }
    }
}
