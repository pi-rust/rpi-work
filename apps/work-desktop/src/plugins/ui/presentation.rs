//! Ephemeral display overrides. Plugins never receive a search query or register code.
mod changes;
use super::{Binding, Contribution, Key, Shell, UiIcon, UiScope, UiSlot};
use crate::data::Node;
use serde::Deserialize;
use serde_json::Value;
use std::{collections::HashSet, sync::Arc};
use work_plugin_api::SET_UI_ITEMS;

const MAX_ITEMS: usize = 32;
const MAX_RESULTS: usize = 64;
const LABEL_BYTES: usize = 120;
const DETAIL_BYTES: usize = 240;
const INSTANCE_BYTES: usize = 1024;
const CATEGORY_BYTES: usize = 64;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Replacement {
    items: Vec<Item>,
}

#[derive(Clone, Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Item {
    #[serde(skip)]
    pub(super) publisher: std::sync::Weak<()>,
    id: String,
    #[serde(default, deserialize_with = "instance_key")]
    instance: Option<String>,
    pub(super) label: Option<String>,
    #[serde(default = "visible")]
    pub(super) visible: bool,
    pub(super) icon: Option<UiIcon>,
    pub(super) component: Option<work_plugin_api::UiComponent>,
    #[serde(default)]
    pub(super) results: Vec<Hit>,
}
// An explicit null must not accidentally turn a targeted update into a default.
fn instance_key<'de, D: serde::Deserializer<'de>>(value: D) -> Result<Option<String>, D::Error> {
    String::deserialize(value).map(Some)
}

fn visible() -> bool {
    true
}

#[derive(Clone, Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Hit {
    pub(super) id: String,
    pub(super) title: String,
    #[serde(default)]
    pub(super) detail: String,
    pub(super) category: Option<String>,
    pub(super) icon: Option<UiIcon>,
}

#[derive(Default)]
pub(super) struct Publication {
    revision: u64,
    token: Arc<()>,
    connection: Option<Node>,
    items: Option<Items>,
}
impl Publication {
    fn replace(&mut self, mut items: Items, connection: Node) -> usize {
        self.revision = self.revision.saturating_add(1);
        self.connection = Some(connection);
        // Invalidate frozen search results even when a replacement reuses IDs.
        self.token = Arc::new(());
        for published in &mut items.items {
            published.item.publisher = Arc::downgrade(&self.token);
        }
        let count = items.items.len();
        self.items = Some(items);
        count
    }
    pub(super) fn suspend(&mut self) {
        // Workbench search suspends native surfaces but keeps the snapshot
        // until the document closes or a new publication supersedes it.
        self.items = None;
        self.revision = 0;
    }
    fn connected(&self, node: &Node) -> bool {
        self.connection
            .as_ref()
            .is_some_and(|owner| owner.same_connection(node))
    }
    fn owns(&self, token: &std::sync::Weak<()>) -> bool {
        token.ptr_eq(&Arc::downgrade(&self.token))
    }
}
#[derive(Clone)]
struct Published {
    bytes: usize,
    slot: UiSlot,
    binding: Binding,
    item: Item,
}
#[derive(Clone)]
struct Items {
    navigation: u64,
    items: Vec<Published>,
}
fn text(value: &str, max: usize) -> bool {
    value.len() <= max && !value.trim().is_empty() && !value.chars().any(char::is_control)
}
impl Items {
    fn parse(
        value: Value,
        navigation: u64,
        declared: impl Fn(&Item) -> Option<(UiSlot, Binding)>,
    ) -> Result<Self, String> {
        let Replacement { items } =
            serde_json::from_value(value).map_err(|_| "Invalid UI items")?;
        let mut ids = HashSet::new();
        let mut total = 0;
        if items.len() > MAX_ITEMS {
            return Err("Too many UI items".into());
        }
        let mut published = Vec::with_capacity(items.len());
        for item in items {
            let (slot, binding) = declared(&item)
                .filter(|(slot, _)| slot.supports_live_items())
                .ok_or("Unknown UI item in this scope")?;
            if item
                .component
                .as_ref()
                .is_some_and(|component| !component.allows_live() || !component.valid_for(slot))
                || !ids.insert((item.id.clone(), item.instance.clone()))
                || item.instance.as_deref().is_some_and(|key| {
                    !valid_instance(key)
                        || slot == UiSlot::SearchProviders
                        || (path_slot(slot)
                            && !crate::shell::project_files::plugin_relative_path(key))
                })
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
                        || r.category
                            .as_deref()
                            .is_some_and(|v| !text(v, CATEGORY_BYTES))
                        || (!r.detail.is_empty() && !text(&r.detail, DETAIL_BYTES))
                })
            {
                return Err("Invalid search candidates".into());
            }
            published.push(Published {
                bytes: serde_json::to_vec(&item)
                    .map_err(|_| "Invalid UI item")?
                    .len(),
                slot,
                binding,
                item,
            });
        }
        Ok(Self {
            navigation,
            items: published,
        })
    }
}

pub(super) fn valid_instance(value: &str) -> bool {
    text(value, INSTANCE_BYTES)
}
fn path_slot(slot: UiSlot) -> bool {
    use UiSlot::*;
    matches!(
        slot,
        FileTreeMenu
            | FileTreeActions
            | FileTreeDecorations
            | EditorToolbar
            | EditorContextMenu
            | EditorSelectionActions
            | EditorTabMenu
            | EditorDiagnostics
            | EditorCodeActions
            | EditorPreviewProviders
            | EditorGutter
            | EditorInlineDecorations
            | EditorCodelens
            | EditorHover
            | EditorOutlineProviders
            | GitFileMenu
            | GitDiffActions
            | GitConflictActions
            | MarkdownPreviewActions
            | FileHistoryActions
            | FileSearchResultActions
            | ConversationToolFileActions
            | ConversationToolSnapshotActions
            | FileSearchActions
    )
}

// Preserve literal '#' characters in paths. Only strip locations emitted by
// the source editor and the review cache.
fn outlet_path(key: &str) -> &str {
    let Some((path, location)) = key.rsplit_once('#') else {
        return key;
    };
    let line = location
        .strip_prefix("index-")
        .or_else(|| location.strip_prefix("worktree-"))
        .and_then(|side| {
            side.strip_prefix("new-")
                .or_else(|| side.strip_prefix("old-"))
        })
        .unwrap_or(location);
    if line
        .strip_prefix('L')
        .is_some_and(|range| range.split("-L").all(|n| n.parse::<usize>().is_ok()))
    {
        path
    } else {
        key
    }
}

fn session_slot(slot: UiSlot) -> bool {
    use UiSlot::*;
    matches!(
        slot,
        SessionRowDecorations
            | SessionRowActions
            | SessionRowMenu
            | SessionTabMenu
            | SessionContextSections
            | SessionTabDecorations
            | SessionForkActions
            | SessionResultActions
            | SessionCapabilitiesSections
            | SessionArchiveActions
            | SessionExportProviders
    )
}

impl Shell {
    pub(super) fn display_condition(
        &self,
        entry: &Contribution,
        binding: &Binding,
        target: Option<&super::ActionTarget>,
    ) -> bool {
        let Contribution::Ui {
            show_if: Some(rule),
            ..
        } = entry
        else {
            return true;
        };
        let target = match target {
            Some(super::ActionTarget::Form { source, .. }) => source.as_deref(),
            other => other,
        };
        self.matches_ui_rule(rule, binding, target)
    }

    fn matches_ui_rule(
        &self,
        rule: &work_plugin_api::UiVisibility,
        binding: &Binding,
        target: Option<&super::ActionTarget>,
    ) -> bool {
        use super::ActionTarget as T;
        use work_plugin_api::UiVisibility as Rule;
        let matches = |rule: &Rule| self.matches_ui_rule(rule, binding, target);
        let session = || {
            self.snapshot.sessions.iter().enumerate().find(|(_, s)| {
                s.visible()
                    && Some(&s.id) == binding.session.as_ref()
                    && Some(&s.project_id) == binding.project.as_ref()
            })
        };
        match rule {
            Rule::And { rules } => rules.iter().all(matches),
            Rule::Or { rules } => rules.iter().any(matches),
            Rule::Not { rule } => !matches(rule),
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
            Rule::FileExtension { extension } => {
                let path = match target {
                    Some(
                        T::File {
                            directory: false,
                            path,
                        }
                        | T::Markdown { path }
                        | T::Editor { path }
                        | T::EditorSelection { path, .. }
                        | T::Diff { path, .. },
                    ) => path.as_str(),
                    // Line outlets append #L<n> or #L<n>-L<m> to a project-relative path.
                    Some(T::Outlet {
                        instance: Some(key),
                    }) => outlet_path(key),
                    _ => return false,
                };
                std::path::Path::new(path)
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case(extension))
            }
        }
    }

    fn publishing_panel(&self, doc: &super::InspectorDocument) -> bool {
        self.panel_owner_current(doc)
            && (self.context_granted(&doc.surface.key.plugin, SET_UI_ITEMS)
                || self.context_granted(&doc.surface.key.plugin, work_plugin_api::PATCH_UI_ITEMS))
    }
    fn panel_owner_current(&self, doc: &super::InspectorDocument) -> bool {
        self.plugin_ui.surface(doc.slot) == Some(&doc.surface)
            && (doc.surface.binding.follows_session() || doc.navigation == self.navigation_revision)
            && doc.revision == self.desktop_plugins.archives.revision
            && self.plugin_surface(&doc.surface, doc.slot).is_some()
    }

    fn panel_publisher(
        &self,
        token: &Arc<()>,
        capability: &str,
    ) -> Result<(&super::InspectorDocument, &Node), String> {
        let doc = self.plugin_ui.document_for(token).ok_or("Panel inactive")?;
        let node = self.node.as_ref().ok_or("Panel inactive")?;
        if !self.panel_owner_current(doc)
            || !self.context_granted(&doc.surface.key.plugin, capability)
            || (!node.is_local() && !self.remote_online())
            || (doc.publication.connection.is_some() && !doc.publication.connected(node))
        {
            return Err("Panel inactive".into());
        }
        Ok((doc, node))
    }

    pub(super) fn set_live_items(
        &mut self,
        token: &Arc<()>,
        value: Value,
    ) -> Result<usize, String> {
        let (doc, node) = self.panel_publisher(token, SET_UI_ITEMS)?;
        let items =
            self.parse_presentation(&doc.surface.key.plugin, Some(&doc.surface.binding), value)?;
        let node = node.clone();
        let document = self
            .plugin_ui
            .document_for_mut(token)
            .ok_or("Panel closed")?;
        Ok(document.publication.replace(items, node))
    }

    // Resolve declarations, never caller-supplied session IDs. Unknown or hidden rows
    // have the same response and publication count as visible ones.
    fn parse_presentation(
        &self,
        plugin: &str,
        panel: Option<&Binding>,
        value: Value,
    ) -> Result<Items, String> {
        Items::parse(value, self.navigation_revision, |item| {
            let key = Key {
                plugin: plugin.to_owned(),
                contribution: item.id.clone(),
            };
            UiSlot::ALL.iter().copied().find_map(|slot| {
                let entry = self.desktop_plugins.entry(&key, slot)?;
                let Contribution::Ui {
                    scope, component, ..
                } = entry.view
                else {
                    return None;
                };
                if item.component.is_some()
                    && component.as_deref().is_some_and(|c| !c.allows_live())
                {
                    return None;
                }
                let binding = self.plugin_binding(*scope)?;
                let allowed = match panel {
                    Some(owner) => owner == &binding,
                    None => {
                        matches!(scope, UiScope::Project | UiScope::Session)
                            && binding.project.is_some()
                    }
                };
                allowed.then_some((slot, binding))
            })
        })
    }

    // A project worker owns its publication independently of the requesting
    // document. Its binding checks the local connection, project and grant generation.
    fn worker_publisher(
        &self,
        plugin: &str,
        capability: &str,
    ) -> Result<(&Publication, &Node), String> {
        let grant = work_plugin_api::host_permission(capability).ok_or("Unknown worker action")?;
        let node = self
            .node
            .as_ref()
            .filter(|node| node.is_local())
            .ok_or("Local node required")?;
        let run = self
            .plugin_ui
            .workers
            .get(plugin)
            .filter(|run| run.presentation_live(self) && self.context_granted(plugin, &grant))
            .ok_or("Worker stopped")?;
        Ok((&run.publication, node))
    }

    pub(super) fn publish_worker_items(
        &mut self,
        plugin: &str,
        value: Value,
    ) -> Result<usize, String> {
        let (_, node) = self.worker_publisher(plugin, SET_UI_ITEMS)?;
        let node = node.clone();
        let items = self.parse_presentation(plugin, None, value)?;
        let worker = self
            .plugin_ui
            .workers
            .get_mut(plugin)
            .ok_or("Worker stopped")?;
        Ok(worker.publication.replace(items, node))
    }

    fn live_binding_matches(
        &self,
        published: &Published,
        binding: &Binding,
        instance: Option<&str>,
    ) -> bool {
        let owner = &published.binding;
        if self.plugin_binding(owner.scope).as_ref() != Some(owner) {
            return false;
        }
        let Some(id) = instance.filter(|_| session_slot(published.slot)) else {
            return binding == owner;
        };
        // Only the host's current local project may supply another row. Outlet
        // targets use the active binding while session actions carry the row binding.
        let Some(project) = self
            .project
            .and_then(|i| self.snapshot.projects.get(i))
            .filter(|p| !p.removed)
        else {
            return false;
        };
        self.local_session_plugins_available()
            && self
                .snapshot
                .sessions
                .iter()
                .any(|s| s.id == id && s.project_id == project.id && s.visible())
            && (binding == owner
                && (published.slot.is_outlet() || binding.scope == UiScope::Device)
                || (binding.scope == owner.scope
                    && binding.node == owner.node
                    && binding.project == owner.project
                    && binding.session.as_deref() == Some(id)))
    }

    pub(super) fn live_presentation(&self, key: &Key, binding: &Binding) -> Option<&Item> {
        self.live_item_for(key, binding, None)
    }

    pub(super) fn live_item_for(
        &self,
        key: &Key,
        binding: &Binding,
        instance: Option<&str>,
    ) -> Option<&Item> {
        let node = self.node.as_ref()?;
        let panels = UiSlot::PANELS.iter().filter_map(|&slot| {
            let doc = self.plugin_ui.document(slot)?;
            (doc.surface.key.plugin == key.plugin
                && doc.publication.items.is_some()
                && self.publishing_panel(doc))
            .then_some(&doc.publication)
        });
        let worker = self
            .plugin_ui
            .workers
            .get(&key.plugin)
            .filter(|worker| worker.presentation_live(self))
            .map(|worker| &worker.publication);
        let mut fallback = None;
        for publication in panels.chain(worker) {
            let Some(items) = &publication.items else {
                continue;
            };
            if items.navigation != self.navigation_revision
                || !publication.connected(node)
                || (!node.is_local() && !self.remote_online())
            {
                continue;
            }
            for published in &items.items {
                let item = &published.item;
                if item.id != key.contribution
                    || (item.instance.is_some() && item.instance.as_deref() != instance)
                    || !self.live_binding_matches(published, binding, instance)
                {
                    continue;
                }
                if item.instance.as_deref() == instance {
                    return Some(item);
                }
                fallback.get_or_insert(item);
            }
        }
        fallback
    }

    pub(super) fn search_publisher_current(
        &self,
        source: &super::Surface,
        token: &std::sync::Weak<()>,
    ) -> bool {
        let Some(node) = self.node.as_ref() else {
            return false;
        };
        if !node.is_local() && !self.remote_online() {
            return false;
        }
        // Opening search suspends native panels. Preserve their frozen results
        // only for the same live document, grant, connection and publication.
        UiSlot::PANELS.iter().any(|&slot| {
            self.plugin_ui.document(slot).is_some_and(|doc| {
                doc.surface.key.plugin == source.key.plugin
                    && doc.surface.binding == source.binding
                    && doc.publication.items.is_none()
                    && doc.publication.owns(token)
                    && doc.publication.connected(node)
                    && self.publishing_panel(doc)
            })
        }) || self
            .live_presentation(&source.key, &source.binding)
            .is_some_and(|item| item.visible && item.publisher.ptr_eq(token))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn presentation_is_atomic_scoped_and_bounded() {
        let parse = |items| {
            Items::parse(json!({"items":items}), 1, |item| {
                let slot = match item.id.as_str() {
                    "docs" => Some(UiSlot::SearchProviders),
                    "flag" => Some(UiSlot::SessionRowDecorations),
                    "file" => Some(UiSlot::EditorDiagnostics),
                    _ => None,
                }?;
                Some((
                    slot,
                    Binding {
                        scope: UiScope::Project,
                        node: String::new(),
                        project: Some("test".into()),
                        session: None,
                    },
                ))
            })
        };
        assert!(parse(json!([])).unwrap().items.is_empty());
        let ok = parse(json!([
            {"id":"docs","results":[{"id":"read","title":"Read"}]},
            {"id":"flag","label":"待办 2","icon":"clock","visible":false}
        ]))
        .unwrap();
        assert!(!ok.items[1].item.visible);
        assert!(parse(json!([
            {"id":"flag"}, {"id":"flag","instance":"a"}, {"id":"flag","instance":"b"},
            {"id":"file","instance":"src/lib.rs","component":{"kind":"badge","label":"Done"}},
            {"id":"docs","results":[{"id":"guide","title":"Read","category":"文档","icon":"workflow"}]}
        ])).is_ok());
        for value in [
            json!([{"id":"unknown"}]),
            json!([{"id":"flag"},{"id":"flag"}]),
            json!([{"id":"flag","instance":"same"},{"id":"flag","instance":"same"}]),
            json!([{"id":"flag","instance":" "}]),
            json!([{"id":"flag","instance":"a\nb"}]),
            json!([{"id":"flag","instance":"a".repeat(INSTANCE_BYTES+1)}]),
            json!([{"id":"flag","instance":42}]),
            json!([{"id":"flag","instance":null}]),
            json!([{"id":"file","instance":"../secrets"}]),
            json!([{"id":"file","instance":"/outside"}]),
            json!([{"id":"file","component":{"kind":"buttons","items":[{"label":"Run","target":"panel"}]}}]),
            json!([{"id":"file","component":{"kind":"input","label":"Edit","id":"edit"}}]),
            json!([{"id":"docs","results":[{"id":"read","title":"A","icon":"unknown"}]}]),
            json!([{"id":"docs","results":[{"id":"read","title":"A","category":"x\ny"}]}]),
            json!([{"id":"docs","results":[{"id":"read","title":"A","category":"x".repeat(CATEGORY_BYTES+1)}]}]),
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
      {"type":"ui","slot":"editor.diagnostics","id":"buttons","scope":"project","title":"Buttons","component":{"kind":"buttons","items":[{"label":"Show","target":"index"}]}},
      {"type":"ui","slot":"editor.diagnostics","id":"diagnostics","scope":"project","title":"Diagnostics"},
      {"type":"ui","slot":"editor.diagnostics","id":"form","scope":"project","title":"Edit","component":{"kind":"input","id":"name","label":"Name"},"action":{"type":"runAction","target":"preview"}},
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
            let files = json!({"items":[
                {"id":"diagnostics","label":"Default"},
                {"id":"diagnostics","instance":"src/lib.rs","label":"Library"},
                {"id":"diagnostics","instance":"src/main.rs","visible":false}
            ]});
            assert!(shell.publish_worker_items("local.search",files.clone()).is_err());
            let replacement=json!({"items":[
                {"id":"docs","results":[{"id":"intro","title":"Overview","category":"Local Manuals","icon":"chartColumn"}]},
                {"id":"hint","visible":false}
            ]});
            assert!(shell.set_live_items(&token,replacement.clone()).is_err());
            shell.desktop_plugins.set_archives(catalog(&[TAKE_UI_ACTION,SET_UI_ITEMS]));
            assert_eq!(shell.set_live_items(&token,files).unwrap(),3);
            let diagnostics = |path: &str| shell.context_actions(UiSlot::EditorDiagnostics,super::ActionTarget::Editor {path:path.into()})
                .into_iter().find(|(_,action,_)|action.source.key.contribution == "diagnostics").map(|(label,_,_)|label);
            assert_eq!(diagnostics("src/lib.rs").as_deref(),Some("Library"));
            assert_eq!(diagnostics("tests/lib.rs").as_deref(),Some("Default"));
            assert!(diagnostics("src/main.rs").is_none());
            assert_eq!(shell.set_live_items(&token,replacement.clone()).unwrap(),2);
            let previous=shell.plugin_search_entries().remove(0);
            assert_eq!(previous.title,"Overview");
            assert_eq!(previous.category.as_deref(),Some("Local Manuals"));
            assert_eq!(previous.glyph(),"chart-column");
            let slots = shell.desktop_plugin_slots(Some("local.search")).unwrap();
            assert_eq!(slots["contributions"][2]["state"],"hiddenByPanel");
            assert!(shell.set_live_items(&token,json!({"items":[{"id":"wrong"}]})).is_err());
            for id in ["buttons", "form"] {
                let invalid = json!({"items":[{"id":id,"component":{"kind":"badge","label":"Override"}}]});
                assert!(shell.set_live_items(&token,invalid).is_err());
            }
            assert!(shell.search_plugin_available(&previous));
            shell.set_live_items(&token,replacement).unwrap();
            assert!(!shell.search_plugin_available(&previous));
            let current=shell.plugin_search_entries().remove(0);
            assert!(!current.same_search_result(&previous));
            assert!(current.same_search_result(&current.clone()));
            shell.open_workbench_search(window,cx);
            shell.plugin_ui.document_for_mut(&token).unwrap().publication.suspend();
            assert!(shell.search_plugin_available(&current));
            shell.search.set_value("local manuals");
            shell.activate_search(true,window,cx);
            assert!(!shell.workbench_search.open);
            let target=shell.plugin_ui.document(UiSlot::FloatingPanel).unwrap().request.clone();
            let action = shell.take_ui_action(&target,cx).unwrap();
            assert_eq!(action["context"],json!({"kind":"search","id":"intro"}));
            assert!(shell.take_ui_action(&target,cx).is_none());
            let original = shell.node.replace(Node::share_test_node(root.path()));
            assert!(!shell.search_plugin_available(&current));
            assert!(shell.set_live_items(&token,json!({"items":[]})).is_err());
            shell.node = original;
            assert!(shell.search_plugin_available(&current));
            shell.desktop_plugins.set_archives(catalog(&[TAKE_UI_ACTION]));
            assert!(!shell.search_plugin_available(&current));
            assert_eq!(shell.plugin_search_entries()[0].title,"Manual");
            shell.plugin_ui.close_dock(slot);
            assert!(shell.set_live_items(&token,json!({"items":[]})).is_err());
        });
    });
}

#[cfg(all(test, feature = "ui-tests"))]
#[gpui::test]
fn scoped_instances_only_override_visible_siblings_on_the_same_connection(
    cx: &mut gpui::TestAppContext,
) {
    use super::{ActionTarget, plugin_tabs_fixture};
    use crate::shell::{desktop_plugins::Store, workbench::Workbench};
    use serde_json::json;
    use work_plugin_api::UiVisibility as Rule;
    let root = tempfile::tempdir().unwrap();
    let cx = plugin_tabs_fixture(cx, false, false);
    let store = Store(serde_json::from_value(json!({"revision":2,"records":[{
        "enabled":true,"sha256":"b".repeat(64),"inspector_grants":[SET_UI_ITEMS],
        "manifest":{"schemaVersion":2,"version":"1.0.0","name":"Rows","id":"local.rows","engines":{"work":"*"},"contributions":[
            {"type":"ui","slot":"workspace.bottom.panels","id":"index","scope":"session","title":"Index"},
            {"type":"ui","slot":"session.row.decorations","id":"flag","scope":"session","title":"Static"},
            {"type":"ui","slot":"conversation.annotations","id":"note","scope":"session","title":"Note"},
            {"type":"ui","slot":"conversation.tool.actions","id":"tool","scope":"session","title":"Tool","action":{"type":"openPanel","target":"index"}}
        ]}
    }]})).unwrap());
    store.records()[0]
        .manifest
        .validate(super::super::HOST_VERSION)
        .unwrap();
    cx.update(|window, cx| {
        let view = Workbench::from_window(window, cx)
            .unwrap()
            .read(cx)
            .active();
        view.update(cx, |shell, cx| {
            shell.project = Some(0);
            shell.session = Some(0);
            shell.node = Some(Node::share_test_node(root.path()));
            shell.desktop_plugins.set_archives(store);
            let panel = shell
                .resolve_panel_target("local.rows".into(), "index".into())
                .unwrap();
            let binding = panel.binding.clone();
            let slot = UiSlot::BottomPanels;
            shell.show_plugin_panel(panel, window, cx);
            shell.sync_plugin_panel(slot, true, true, cx);
            let token = shell.plugin_ui.document(slot).unwrap().request.clone();
            let rows = json!({"items":[
                {"id":"flag","label":"Default"},
                {"id":"flag","instance":"architecture","label":"Exact"},
                {"id":"flag","instance":"rpc","label":"Foreign"},
                {"id":"flag","instance":"unknown","label":"Absent"},
                {"id":"note","instance":"user/question","label":"Annotation"},
                {"id":"tool","instance":"call-1","label":"Trace"}
            ]});
            assert_eq!(shell.set_live_items(&token, rows.clone()).unwrap(), 6);
            let key = |id: &str| Key {
                plugin: "local.rows".into(),
                contribution: id.into(),
            };
            let row = |id: &str| ActionTarget::Session { id: id.into() };
            let flag = UiSlot::SessionRowDecorations;
            assert_eq!(
                shell.context_actions(flag, row("architecture"))[0].0,
                "Exact"
            );
            assert_eq!(shell.context_actions(flag, row("mobile"))[0].0, "Default");
            assert_eq!(shell.context_actions(flag, row("rpc"))[0].0, "Static");
            assert!(shell.context_actions(flag, row("unknown")).is_empty());
            assert_eq!(
                shell
                    .live_presentation(&key("flag"), &binding)
                    .unwrap()
                    .label
                    .as_deref(),
                Some("Default")
            );
            assert!(
                shell
                    .live_item_for(&key("note"), &binding, Some("user/question"))
                    .is_some()
            );
            assert!(
                shell
                    .live_item_for(&key("note"), &binding, Some("user/other"))
                    .is_none()
            );
            assert!(
                shell
                    .live_item_for(&key("tool"), &binding, Some("call-1"))
                    .is_some()
            );
            let sibling = shell
                .session_row_plugin_binding(UiScope::Session, "architecture")
                .unwrap();
            assert!(
                shell
                    .live_item_for(&key("tool"), &sibling, Some("call-1"))
                    .is_none()
            );
            assert!(
                shell
                    .live_item_for(&key("flag"), &sibling, Some("mobile"))
                    .is_none()
            );
            shell.snapshot.sessions[1].archived = true;
            assert_eq!(shell.set_live_items(&token, rows.clone()).unwrap(), 6);
            assert!(
                shell
                    .live_item_for(&key("flag"), &sibling, Some("architecture"))
                    .is_none()
            );
            shell.snapshot.sessions[1].archived = false;
            shell.snapshot.sessions[1].project_id = "pi-rust".into();
            assert!(
                shell
                    .live_item_for(&key("flag"), &sibling, Some("architecture"))
                    .is_none()
            );
            let predicate = Rule::And {
                rules: vec![
                    Rule::Or {
                        rules: vec![
                            Rule::FileExtension {
                                extension: "rs".into(),
                            },
                            Rule::FileExtension {
                                extension: "toml".into(),
                            },
                        ],
                    },
                    Rule::Not {
                        rule: Box::new(Rule::FileExtension {
                            extension: "toml".into(),
                        }),
                    },
                ],
            };
            for (path, expected) in [
                ("src/lib.RS", true),
                ("src/lib.rs#L3-L5", true),
                ("lib.rs#index-new-L3", true),
                ("a.toml", false),
                ("readme.md", false),
            ] {
                let target = ActionTarget::Outlet {
                    instance: Some(path.into()),
                };
                assert_eq!(
                    shell.matches_ui_rule(&predicate, &binding, Some(&target)),
                    expected
                );
            }
            shell.navigation_revision += 1;
            assert!(shell.live_presentation(&key("flag"), &binding).is_none());
            assert!(shell.set_live_items(&token, rows).is_err());
        });
    });
}
