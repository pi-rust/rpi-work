//! Pure, single-file scaffolds. The manifest validator owns the scope and target rules.
use crate::shell::desktop_plugins::HOST_VERSION;
use serde_json::json;
use work_plugin_api::{
    Manifest, UiIcon, UiScope, UiSlot,
    slots::{HOST_OUTLETS, HOST_SLOT_OWNER},
};

pub(super) struct Template {
    pub json: String,
    pub scope: UiScope,
    pub title: String,
    pub opens_panel: bool,
}

impl Template {
    pub fn build(slot: UiSlot, name: &str) -> Option<Self> {
        use UiSlot::*;
        // Slash tokens and shortcuts have a fixed grammar. The editable plugin
        // name is still used for those templates and for the destination panel.
        let title = match slot {
            ComposerCommands => "/sample",
            ComposerCompletions => "@sample",
            CommandShortcuts => "mod-shift-k",
            _ => name,
        };
        let mut item = json!({"type":"ui","slot":slot,"id":"entry","title":title});
        if matches!(slot, ToolRenderer | ConversationToolResult) {
            item["tool"] = json!("sample");
        }
        if matches!(slot, ToolRenderer | MessageRenderer) {
            item["text"] = json!(name);
        }
        if matches!(slot, SidebarRailActions | BrowserToolbar) {
            item["icon"] = json!(UiIcon::Workflow);
        }
        let mut source = json!({
            "schemaVersion":2,"id":format!("demo.{}", slot.wire_name()),"version":"0.1.0",
            "name":name,"engines":{"work":format!("={HOST_VERSION}")}
        });
        if slot == NestedComponents {
            let (_, target) = HOST_OUTLETS
                .iter()
                .find(|(location, _)| *location == HomeCards)?;
            source["slots"] = json!({"contributions":[{"id":"example","component":"entry",
                "target":{"owner":HOST_SLOT_OWNER,"slot":target}}]});
        }
        // Prefer a standalone label. Only add a local navigation target when
        // the standalone form cannot pass the real contract. No worker or script.
        for opens_panel in [false, true] {
            for scope in [UiScope::Device, UiScope::Project, UiScope::Session] {
                item["scope"] = json!(scope);
                source["contributions"] = if opens_panel {
                    item["action"] = json!({"type":"openPanel","target":"details"});
                    json!([item, {"type":"ui","slot":InspectorTabs,"scope":scope,
                        "id":"details","title":name,"text":name}])
                } else {
                    json!([item])
                };
                let manifest: Manifest = serde_json::from_value(source.clone()).ok()?;
                if manifest.validate(HOST_VERSION).is_ok() {
                    return Some(Self {
                        json: serde_json::to_string_pretty(&source).ok()?,
                        scope,
                        title: title.to_owned(),
                        opens_panel,
                    });
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use work_plugin_api::{Contribution, MAX_MANIFEST_BYTES, UiAction};

    #[test]
    fn every_desktop_template_round_trips_without_privileges() {
        assert_eq!(UiSlot::ALL.len(), 277);
        for &slot in UiSlot::ALL {
            for name in ["Sample", "示例 \"标题\" \\ 测试"] {
                let draft = Template::build(slot, name).unwrap_or_else(|| panic!("{slot:?}"));
                assert!(draft.json.len() <= MAX_MANIFEST_BYTES);
                let manifest: Manifest = serde_json::from_str(&draft.json).unwrap();
                manifest.validate(HOST_VERSION).unwrap();
                assert_eq!(manifest.name, name);
                assert!(
                    manifest.background.is_none()
                        && manifest.resources.is_empty()
                        && manifest.dependencies.is_empty()
                );
                assert_eq!(
                    manifest.slots.contributions.len(),
                    usize::from(slot == UiSlot::NestedComponents)
                );
                assert_eq!(
                    manifest.contributions.len(),
                    1 + usize::from(draft.opens_panel)
                );
                for (index, entry) in manifest.contributions.iter().enumerate() {
                    let Contribution::Ui {
                        slot: actual,
                        scope,
                        action,
                        ..
                    } = entry
                    else {
                        panic!()
                    };
                    assert_eq!(
                        *actual,
                        if index == 0 {
                            slot
                        } else {
                            UiSlot::InspectorTabs
                        }
                    );
                    assert_eq!(*scope, draft.scope);
                    assert!(matches!(action, None | Some(UiAction::OpenPanel { .. })));
                    assert_eq!(action.is_some(), index == 0 && draft.opens_panel);
                }
            }
        }
    }

    #[test]
    fn invalid_names_never_produce_a_copyable_draft() {
        for name in ["", "   ", "bad\nname", &"示".repeat(41)] {
            assert!(Template::build(UiSlot::ComposerCommands, name).is_none());
        }
        assert!(Template::build(UiSlot::BrowserToolbar, &"示".repeat(40)).is_some());
    }
}
