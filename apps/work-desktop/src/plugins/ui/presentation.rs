//! Ephemeral display overrides. Plugins never receive a search query or register code.
use super::{Binding, Contribution, Key, Shell, UiIcon, UiScope, UiSlot};
use serde::Deserialize;
use serde_json::Value;
use std::{collections::HashSet, sync::Arc};
use work_plugin_api::SET_UI_ITEMS;

const MAX_ITEMS: usize = 32;
const MAX_RESULTS: usize = 64;
const LABEL_BYTES: usize = 120;
const DETAIL_BYTES: usize = 240;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Replacement {
    items: Vec<Item>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Item {
    #[serde(skip)]
    pub(super) publisher: std::sync::Weak<()>,
    id: String,
    pub(super) label: Option<String>,
    #[serde(default = "visible")]
    pub(super) visible: bool,
    pub(super) icon: Option<UiIcon>,
    pub(super) component: Option<work_plugin_api::UiComponent>,
    #[serde(default)]
    pub(super) results: Vec<Hit>,
}
fn visible() -> bool {
    true
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Hit {
    pub(super) id: String,
    pub(super) title: String,
    #[serde(default)]
    pub(super) detail: String,
}

#[derive(Default)]
pub(super) struct Publication {
    token: Arc<()>,
    items: Option<Items>,
}
impl Publication {
    fn replace(&mut self, mut items: Items) -> usize {
        // Invalidate frozen search results even when a replacement reuses IDs.
        self.token = Arc::new(());
        for item in &mut items.items {
            item.publisher = Arc::downgrade(&self.token);
        }
        let count = items.items.len();
        self.items = Some(items);
        count
    }
    pub(super) fn suspend(&mut self) {
        // Workbench search suspends native surfaces but keeps the snapshot
        // until the document closes or a new publication supersedes it.
        self.items = None;
    }
    pub(super) fn owns(&self, token: &std::sync::Weak<()>) -> bool {
        token.ptr_eq(&Arc::downgrade(&self.token))
    }
}
struct Items {
    navigation: u64,
    items: Vec<Item>,
}
fn text(value: &str, max: usize) -> bool {
    value.len() <= max && !value.trim().is_empty() && !value.chars().any(char::is_control)
}
impl Items {
    fn parse(
        value: Value,
        navigation: u64,
        declared: impl Fn(&str) -> Option<UiSlot>,
    ) -> Result<Self, String> {
        let Replacement { items } =
            serde_json::from_value(value).map_err(|_| "Invalid UI items")?;
        let mut ids = HashSet::new();
        let mut total = 0;
        if items.len() > MAX_ITEMS {
            return Err("Too many UI items".into());
        }
        for item in &items {
            let slot = declared(&item.id)
                .filter(|slot| slot.supports_live_items())
                .ok_or("Unknown UI item in this scope")?;
            if item.component.as_ref().is_some_and(|component| {
                !component.valid_for(slot)
                    || matches!(component, work_plugin_api::UiComponent::Buttons { .. })
            }) || !ids.insert(&item.id)
                || item.label.as_ref().is_some_and(|v| !text(v, LABEL_BYTES))
                || (!item.results.is_empty() && slot != UiSlot::SearchProviders)
                || (item.icon.is_some()
                    && !matches!(
                        slot,
                        UiSlot::SessionRowDecorations
                            | UiSlot::ComposerActions
                            | UiSlot::ComposerFooterItems
                            | UiSlot::SessionRowActions
                    ))
            {
                return Err("Invalid UI item".into());
            }
            total += item.results.len();
            let mut hits = HashSet::new();
            if total > MAX_RESULTS
                || item.results.iter().any(|r| {
                    !work_plugin_api::is_plugin_id(&r.id)
                        || !hits.insert(&r.id)
                        || !text(&r.title, LABEL_BYTES)
                        || (!r.detail.is_empty() && !text(&r.detail, DETAIL_BYTES))
                })
            {
                return Err("Invalid search candidates".into());
            }
        }
        Ok(Self { navigation, items })
    }
}

impl Shell {
    pub(super) fn display_condition(
        &self,
        entry: &Contribution,
        binding: &Binding,
        target: Option<&super::ActionTarget>,
    ) -> bool {
        use super::ActionTarget as T;
        use work_plugin_api::UiVisibility as Rule;
        let Contribution::Ui {
            show_if: Some(rule),
            ..
        } = entry
        else {
            return true;
        };
        let session = || {
            self.snapshot.sessions.iter().enumerate().find(|(_, s)| {
                s.visible()
                    && Some(&s.id) == binding.session.as_ref()
                    && Some(&s.project_id) == binding.project.as_ref()
            })
        };
        match rule {
            Rule::SessionRunning {} => {
                session().is_some_and(|(index, s)| self.sidebar_session_running(index, s))
            }
            Rule::SessionPinned {} => session().is_some_and(|(_, s)| s.pinned),
            Rule::HasDraft {} => self
                .drafts
                .get(&self.draft_key())
                .is_some_and(|draft| draft.has_content()),
            Rule::HasSelection {} => self.plugin_draft_selection().is_some(),
            Rule::ToolFailed {} => matches!(target,Some(T::Tool{status,..}) if status=="failed"),
            Rule::Model { id } => {
                session().is_some_and(|(i, _)| self.session == Some(i))
                    && self
                        .latest_runtime_state()
                        .and_then(|s| s.model_id.as_ref())
                        == Some(id)
            }
            Rule::FileExtension { extension } => match target {
                Some(
                    T::File {
                        directory: false,
                        path,
                    }
                    | T::Markdown { path }
                    | T::Editor { path }
                    | T::EditorSelection { path, .. }
                    | T::Diff { path, .. },
                ) => std::path::Path::new(path)
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case(extension)),
                _ => false,
            },
        }
    }

    pub(super) fn set_live_items(
        &mut self,
        token: &Arc<()>,
        value: Value,
    ) -> Result<usize, String> {
        let doc = self.plugin_ui.document_for(token).ok_or("Panel inactive")?;
        let plugin = &doc.surface.key.plugin;
        if self.plugin_ui.surface(doc.slot) != Some(&doc.surface)
            || !self.context_granted(plugin, SET_UI_ITEMS)
            || doc.revision != self.desktop_plugins.archives.revision
            || self.plugin_surface(&doc.surface, doc.slot).is_none()
        {
            return Err("Panel inactive".into());
        }
        let items = self.parse_presentation(plugin, Some(&doc.surface.binding), value)?;
        let document = self
            .plugin_ui
            .document_for_mut(token)
            .ok_or("Panel closed")?;
        Ok(document.publication.replace(items))
    }

    // Only a project worker whose node and navigation are already verified may
    // omit the panel binding. Device-wide entries are outside its scope.
    fn parse_presentation(
        &self,
        plugin: &str,
        panel: Option<&Binding>,
        value: Value,
    ) -> Result<Items, String> {
        Items::parse(value, self.navigation_revision, |id| {
            let key = Key {
                plugin: plugin.to_owned(),
                contribution: id.to_owned(),
            };
            UiSlot::ALL.iter().copied().find(|&slot| {
                let Some(entry) = self.desktop_plugins.entry(&key, slot) else {
                    return false;
                };
                let Contribution::Ui { scope, .. } = entry.view else {
                    return false;
                };
                let Some(binding) = self.plugin_binding(*scope) else {
                    return false;
                };
                match panel {
                    Some(owner) => owner == &binding,
                    None => {
                        matches!(scope, UiScope::Project | UiScope::Session)
                            && binding.project.is_some()
                    }
                }
            })
        })
    }

    pub(super) fn publish_worker_items(
        &mut self,
        plugin: &str,
        value: Value,
    ) -> Result<usize, String> {
        let items = self.parse_presentation(plugin, None, value)?;
        let worker = self
            .plugin_ui
            .workers
            .get_mut(plugin)
            .ok_or("Worker stopped")?;
        Ok(worker.publication.replace(items))
    }

    pub(super) fn live_presentation(&self, key: &Key, binding: &Binding) -> Option<&Item> {
        UiSlot::PANELS
            .iter()
            .find_map(|&slot| {
                let doc = self.plugin_ui.document(slot)?;
                let items = doc.publication.items.as_ref()?;
                if doc.surface.key.plugin != key.plugin
                    || &doc.surface.binding != binding
                    || items.navigation != self.navigation_revision
                    || doc.revision != self.desktop_plugins.archives.revision
                    || self.plugin_ui.surface(slot) != Some(&doc.surface)
                    || self.plugin_surface(&doc.surface, slot).is_none()
                    || !self.context_granted(&key.plugin, SET_UI_ITEMS)
                {
                    return None;
                }
                items.items.iter().find(|item| item.id == key.contribution)
            })
            .or_else(|| {
                let worker = self.plugin_ui.workers.get(&key.plugin)?;
                let items = worker.publication.items.as_ref()?;
                if items.navigation != self.navigation_revision
                    || !worker.presentation_live(self)
                    || self.plugin_binding(binding.scope).as_ref() != Some(binding)
                {
                    return None;
                }
                items.items.iter().find(|item| item.id == key.contribution)
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn presentation_is_atomic_scoped_and_bounded() {
        let parse = |items| {
            Items::parse(json!({"items":items}), 1, |id| match id {
                "docs" => Some(UiSlot::SearchProviders),
                "flag" => Some(UiSlot::SessionRowDecorations),
                _ => None,
            })
        };
        assert!(parse(json!([])).unwrap().items.is_empty());
        let ok=parse(json!([{"id":"docs","results":[{"id":"read","title":"Read"}]},{"id":"flag","label":"待办 2","icon":"clock","visible":false}])).unwrap();
        assert!(!ok.items[1].visible);
        for value in [
            json!([{"id":"unknown"}]),
            json!([{"id":"flag"},{"id":"flag"}]),
            json!([{"id":"flag","label":"x\ny"}]),
            json!([{"id":"flag","results":[{"id":"ok","title":"Ok"}]}]),
            json!([{"id":"docs","action":"send"}]),
            json!([{"id":"docs","results":[{"id":"a","title":"A"},{"id":"a","title":"B"}]}]),
            json!([{"id":"docs","results":(0..=MAX_RESULTS).map(|i|json!({"id":format!("x{i}"),"title":"ok"})).collect::<Vec<_>>()}]),
        ] {
            assert!(parse(value).is_err());
        }
    }
}

#[cfg(all(test, feature = "ui-tests"))]
#[gpui::test]
fn live_search_uses_selected_id_and_rejects_replaced_or_revoked_publishers(
    cx: &mut gpui::TestAppContext,
) {
    use super::plugin_tabs_fixture;
    use crate::shell::{desktop_plugins::Store, workbench::Workbench};
    use serde_json::json;
    use work_plugin_api::TAKE_UI_ACTION;
    let root = tempfile::tempdir().unwrap();
    let cx = plugin_tabs_fixture(cx, false, false);
    let catalog = |grants: &[&str]| {
        Store(serde_json::from_value(json!({"revision":1,"records":[{"enabled":true,"sha256":"a".repeat(64),"inspector_grants":grants,
      "manifest":{"schemaVersion":2,"version":"1.0.0","name":"Search","id":"local.search","engines":{"work":"*"},"contributions":[
      {"type":"ui","slot":"workspace.bottom.panels","id":"index","scope":"project","title":"Index"},
      {"type":"ui","slot":"workspace.floating.panel","id":"preview","scope":"project","title":"Preview"},
      {"type":"ui","slot":"composer.above","id":"hint","scope":"project","title":"Hint"},
      {"type":"ui","slot":"composer.above","id":"wrong","scope":"session","title":"Wrong scope"},
      {"type":"ui","slot":"workspace.search.providers","id":"docs","scope":"project","title":"Manual","action":{"type":"runAction","target":"preview"}}]}}]})).unwrap())
    };
    cx.update(|window,cx|{
        let view=Workbench::from_window(window,cx).unwrap().read(cx).active();
        view.update(cx,|shell,cx|{
            shell.node=Some(crate::data::Node::share_test_node(root.path()));
            shell.desktop_plugins.set_archives(catalog(&[TAKE_UI_ACTION]));
            let panel=shell.resolve_panel_target("local.search".into(),"index".into()).unwrap();
            let slot=UiSlot::BottomPanels;
            shell.show_plugin_panel(panel,window,cx);
            shell.sync_plugin_panel(slot,true,true,cx);
            let token=shell.plugin_ui.document(slot).unwrap().request.clone();
            let replacement=json!({"items":[
                {"id":"docs","results":[{"id":"intro","title":"Overview"}]},
                {"id":"hint","visible":false}
            ]});
            assert!(shell.set_live_items(&token,replacement.clone()).is_err());
            shell.desktop_plugins.set_archives(catalog(&[TAKE_UI_ACTION,SET_UI_ITEMS]));
            assert_eq!(shell.set_live_items(&token,replacement.clone()).unwrap(),2);
            let previous=shell.plugin_search_entries().remove(0);
            assert_eq!(previous.title,"Overview");
            assert_eq!(shell.desktop_plugin_slots(Some("local.search")).unwrap()["contributions"][2]["state"],"hiddenByPanel");
            assert!(shell.set_live_items(&token,json!({"items":[{"id":"wrong"}]})).is_err());
            assert!(shell.search_plugin_available(&previous));
            shell.set_live_items(&token,replacement).unwrap();
            assert!(!shell.search_plugin_available(&previous));
            let current=shell.plugin_search_entries().remove(0);
            shell.open_workbench_search(window,cx);
            shell.search.set_value("overview");
            shell.activate_search(true,window,cx);
            assert!(!shell.workbench_search.open);
            let target=shell.plugin_ui.document(UiSlot::FloatingPanel).unwrap().request.clone();
            assert_eq!(shell.take_ui_action(&target,cx).unwrap()["context"],json!({"kind":"search","id":"intro"}));
            assert!(shell.take_ui_action(&target,cx).is_none());
            shell.desktop_plugins.set_archives(catalog(&[TAKE_UI_ACTION]));
            assert!(!shell.search_plugin_available(&current));
            assert_eq!(shell.plugin_search_entries()[0].title,"Manual");
            shell.plugin_ui.close_dock(slot);
            assert!(shell.set_live_items(&token,json!({"items":[]})).is_err());
        });
    });
}
