//! The panel publishes candidates. Queries, keystrokes and edits stay in GPUI.
use super::{Document, InspectorDocument, Shell, UiSlot};
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashSet;
use work_plugin_api::Contribution;

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Registration {
    items: Vec<Item>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Item {
    token: String,
    description: Option<String>,
}

impl Registration {
    pub(super) fn parse(arguments: Value) -> Result<Self, String> {
        let registration: Self = serde_json::from_value(arguments)
            .map_err(|_| "Expected an items array of composer completions")?;
        let mut seen = HashSet::new();
        if registration.items.len() > 100
            || !registration.items.iter().all(|item| {
                UiSlot::valid_completion(&item.token, item.description.as_deref())
                    && seen.insert(item.token.to_lowercase())
            })
        {
            return Err("Expected up to 100 unique @, # or / completions".into());
        }
        Ok(registration)
    }

    pub(super) fn len(&self) -> usize {
        self.items.len()
    }
}

impl Shell {
    pub(in crate::shell) fn plugin_completions(&self, prefix: &str) -> Vec<(String, String)> {
        self.collect_plugin_completions(prefix, |doc| {
            let Ok(Some(Document::Interactive(panel))) = doc.result.as_ref()? else {
                return None;
            };
            if panel.error.is_some() {
                return None;
            }
            Some((&panel.sha256, &panel.mount.as_ref()?.completions))
        })
    }

    fn collect_plugin_completions<'a>(
        &'a self,
        prefix: &str,
        mounted: impl Fn(&'a InspectorDocument) -> Option<(&'a str, &'a Registration)>,
    ) -> Vec<(String, String)> {
        let archives = &self.desktop_plugins.archives;
        let dynamic = UiSlot::PANELS
            .iter()
            .filter_map(|&slot| {
                let doc = self.plugin_ui.document(slot)?;
                let (digest, list) = mounted(doc)?;
                let binding = &doc.surface.binding;
                let plugin = doc.surface.key.plugin.as_str();
                if list.items.is_empty()
                    || binding.project.is_none()
                    || (!binding.follows_session() && doc.navigation != self.navigation_revision)
                    || doc.revision != archives.revision
                    || self.plugin_ui.surface(slot) != Some(&doc.surface)
                    || self.plugin_surface(&doc.surface, slot).is_none()
                    || !archives.records().iter().any(|record| {
                        record.enabled
                            && record.manifest.id == plugin
                            && record.sha256 == digest
                            && record
                                .inspector_grants
                                .contains("desktop.setComposerCompletions")
                    })
                {
                    return None;
                }
                Some((plugin, list))
            })
            .flat_map(|(plugin, list)| {
                list.items
                    .iter()
                    .map(move |item| (plugin, item.token.as_str(), item.description.as_deref()))
            });
        let declared = self
            .desktop_plugins
            .entries(UiSlot::ComposerCompletions)
            .filter_map(|entry| {
                let Contribution::Ui {
                    title, text, scope, ..
                } = entry.view
                else {
                    return None;
                };
                self.plugin_binding(*scope)?;
                Some((entry.plugin, title.as_str(), text.as_deref()))
            });
        let prefix = prefix.to_lowercase();
        let mut seen = HashSet::new();
        let mut items = Vec::new();
        for (plugin, token, description) in dynamic.chain(declared) {
            let folded = token.to_lowercase();
            if folded.starts_with(&prefix)
                && token.contains(' ') == prefix.contains(' ')
                && seen.insert(folded)
            {
                let label =
                    description.map_or_else(|| plugin.to_owned(), |s| format!("{plugin} · {s}"));
                items.push((token.to_owned(), label));
            }
        }
        items
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn live_completions_validate_the_entire_replacement() {
        assert_eq!(Registration::parse(json!({"items":[]})).unwrap().len(), 0);
        assert_eq!(Registration::parse(json!({"items":[{"token":"@开发"},{"token":"#review"},{"token":"/team add","description":"Add member"}]})).unwrap().len(), 3);
        for invalid in [
            json!({"items":[{"token":"@dev"},{"token":"@DEV"}]}),
            json!({"items":[{"token":"@dev", "send":true}]}),
            json!({"items":[{"token":"@dev"},{"token":"#bad\nname"}]}),
            json!({"items": (0..101).map(|i|json!({"token":format!("@dev{i}")})).collect::<Vec<_>>() }),
        ] {
            assert!(Registration::parse(invalid).is_err());
        }
    }
}

#[cfg(all(test, feature = "ui-tests"))]
#[gpui::test]
fn panel_completions_keep_priority_and_drop_stale_grants(cx: &mut gpui::TestAppContext) {
    use super::super::plugin_tabs_fixture;
    use crate::shell::{desktop_plugins::Store, workbench::Workbench};
    use serde_json::json;

    let cx = plugin_tabs_fixture(cx, false, false);
    let digest = "a".repeat(64);
    let mut items = vec![
        json!({"type":"ui","id":"fallback","slot":"composer.completions",
        "scope":"project","title":"@SHARED","text":"fallback"}),
    ];
    let mut registrations = std::collections::HashMap::new();
    for (index, &slot) in UiSlot::PANELS.iter().enumerate() {
        let id = format!("panel-{index}");
        items.push(json!({"type":"ui","id":id,"title":id,"scope":"project","slot":slot}));
        registrations.insert(
            slot,
            Registration::parse(json!({"items":[
                {"token":"@shared","description":id}, {"token":format!("@{id}")}
            ]}))
            .unwrap(),
        );
    }
    let catalog = |grants: &[&str], revision| {
        Store(serde_json::from_value(json!({
        "revision":revision,"records":[{"manifest":{"schemaVersion":2,"id":"suggest","name":"Suggest",
            "version":"1.0.0","engines":{"work":"*"},"contributions":items},
            "enabled":true,"sha256":digest,"inspector_grants":grants}]
    })).unwrap())
    };
    let granted = &["desktop.setComposerCompletions"];
    cx.update(|window, cx| {
        let view = Workbench::from_window(window, cx)
            .unwrap()
            .read(cx)
            .active();
        view.update(cx, |shell, cx| {
            shell.desktop_plugins.set_archives(catalog(granted, 1));
            // GPUI's test window has no native WebView. Supply only its published data.
            let collect = |shell: &Shell| {
                shell.collect_plugin_completions("@", |doc| {
                    Some((digest.as_str(), registrations.get(&doc.slot)?))
                })
            };
            let open = |shell: &mut Shell,
                        slot,
                        window: &mut gpui::Window,
                        cx: &mut gpui::Context<Shell>| {
                let index = UiSlot::PANELS.iter().position(|s| *s == slot).unwrap();
                let panel = shell
                    .resolve_panel_target("suggest".into(), format!("panel-{index}"))
                    .unwrap();
                shell.show_plugin_panel(panel, window, cx);
                shell.sync_plugin_panel(slot, true, true, cx);
            };
            for slot in [
                UiSlot::BottomPanels,
                UiSlot::CenterTabs,
                UiSlot::SidebarTabs,
                UiSlot::InspectorTabs,
                UiSlot::FloatingPanel,
            ] {
                open(shell, slot, window, cx);
            }
            let tokens = |shell: &Shell| {
                collect(shell)
                    .into_iter()
                    .map(|(token, _)| token)
                    .collect::<Vec<_>>()
            };
            assert_eq!(
                tokens(shell),
                [
                    "@shared", "@panel-0", "@panel-1", "@panel-2", "@panel-4", "@panel-5"
                ]
            );
            assert_eq!(collect(shell)[0].1, "suggest · panel-0");
            open(shell, UiSlot::EditorTabs, window, cx);
            assert_eq!(
                tokens(shell),
                ["@shared", "@panel-1", "@panel-2", "@panel-3", "@panel-4"]
            );
            assert_eq!(collect(shell)[0].1, "suggest · panel-1");
            shell.plugin_ui.close_dock(UiSlot::CenterTabs);
            assert_eq!(
                tokens(shell),
                ["@shared", "@panel-1", "@panel-3", "@panel-4"]
            );
            // Query before reconciliation to exercise the read-side permission checks.
            shell.desktop_plugins.set_archives(catalog(&[], 1));
            assert_eq!(tokens(shell), ["@SHARED"]);
            shell.desktop_plugins.set_archives(catalog(granted, 2));
            assert_eq!(tokens(shell), ["@SHARED"]);
            shell.desktop_plugins.set_archives(Store::default());
            assert!(tokens(shell).is_empty());
        });
    });
}
