//! Atomic deltas for one authorized publisher. Legacy replacement remains independent.
use super::{Items, MAX_ITEMS, MAX_RESULTS, Node, Publication, Shell, valid_instance};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::HashSet, sync::Arc};
use work_plugin_api::{CLEAR_UI_ITEMS, GET_UI_REVISION, PATCH_UI_ITEMS, REMOVE_UI_ITEMS};

const MAX_PUBLISHED_ITEMS: usize = 256;
// Each bridge envelope is limited to 16 KiB. Bound the accumulated data as well.
const MAX_PUBLISHED_BYTES: usize = 256 * 1024;
const MAX_SAFE_REVISION: u64 = (1 << 53) - 1;
#[derive(Deserialize, Eq, Hash, PartialEq)]
#[serde(deny_unknown_fields)]
struct Key {
    id: String,
    #[serde(default, deserialize_with = "super::instance_key")]
    instance: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Change {
    expected_revision: u64,
    #[serde(default, deserialize_with = "present")]
    items: Option<Vec<Value>>,
}
fn present<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Vec<Value>>, D::Error> {
    Vec::deserialize(d).map(Some)
}
enum Edit {
    Patch(Items),
    Remove(HashSet<Key>),
    Clear,
}
impl Edit {
    fn parse(
        cap: &str,
        args: Value,
        revision: u64,
        parse: impl FnOnce(Value) -> Result<Items, String>,
    ) -> Result<Self, String> {
        let change: Change = serde_json::from_value(args).map_err(|_| "Invalid UI change")?;
        if change.expected_revision != revision || revision >= MAX_SAFE_REVISION {
            return Err("Stale UI revision".into());
        }
        if cap == CLEAR_UI_ITEMS && change.items.is_none() {
            return Ok(Self::Clear);
        }
        let items = change
            .items
            .filter(|a| !a.is_empty() && a.len() <= MAX_ITEMS)
            .ok_or("Invalid UI change size")?;
        match cap {
            PATCH_UI_ITEMS => Ok(Self::Patch(parse(json!({"items":items}))?)),
            REMOVE_UI_ITEMS => {
                let mut keys = HashSet::new();
                for value in items {
                    let key: Key = serde_json::from_value(value).map_err(|_| "Invalid UI key")?;
                    if !work_plugin_api::is_plugin_id(&key.id)
                        || key.instance.as_deref().is_some_and(|s| !valid_instance(s))
                        || !keys.insert(key)
                    {
                        return Err("Invalid UI key".into());
                    }
                }
                Ok(Self::Remove(keys))
            }
            _ => Err("Unknown UI change".into()),
        }
    }
}
impl Publication {
    // Count the publisher's stored entries, including hidden instances. Never
    // reveal how many host rows match, or read another publisher's fallback.
    fn status(&self, navigation: u64) -> Value {
        let count = self
            .items
            .as_ref()
            .filter(|items| items.navigation == navigation)
            .map_or(0, |items| items.items.len());
        json!({"revision": self.revision, "count": count})
    }

    fn apply(&mut self, edit: Edit, navigation: u64, node: Node) -> Result<Value, String> {
        let mut next = self
            .items
            .as_ref()
            .filter(|items| items.navigation == navigation)
            .cloned()
            .unwrap_or(Items {
                navigation,
                items: Vec::new(),
            });
        let count = match edit {
            Edit::Clear => {
                let count = next.items.len();
                next.items.clear();
                count
            }
            Edit::Remove(keys) => {
                let before = next.items.len();
                next.items.retain(|entry| {
                    !keys.contains(&Key {
                        id: entry.item.id.clone(),
                        instance: entry.item.instance.clone(),
                    })
                });
                before - next.items.len()
            }
            Edit::Patch(patch) => {
                let count = patch.items.len();
                for new in patch.items {
                    if let Some(old) = next.items.iter_mut().find(|other| {
                        other.item.id == new.item.id && other.item.instance == new.item.instance
                    }) {
                        *old = new;
                    } else {
                        next.items.push(new);
                    }
                }
                count
            }
        };
        if next.items.len() > MAX_PUBLISHED_ITEMS
            || next
                .items
                .iter()
                .map(|p| p.item.results.len())
                .sum::<usize>()
                > MAX_RESULTS
            || next.items.iter().map(|p| p.bytes).sum::<usize>() > MAX_PUBLISHED_BYTES
        {
            return Err("UI publication capacity exceeded".into());
        }
        self.replace(next, node);
        Ok(json!({"revision":self.revision,"count":count}))
    }
}
impl Shell {
    pub(in crate::shell::desktop_plugins::ui) fn panel_ui_revision(
        &self,
        token: &Arc<()>,
    ) -> Result<Value, String> {
        let (doc, _) = self.panel_publisher(token, GET_UI_REVISION)?;
        Ok(doc.publication.status(self.navigation_revision))
    }

    pub(in crate::shell::desktop_plugins::ui) fn worker_ui_revision(
        &self,
        plugin: &str,
    ) -> Result<Value, String> {
        let (publication, _) = self.worker_publisher(plugin, GET_UI_REVISION)?;
        Ok(publication.status(self.navigation_revision))
    }

    pub(in crate::shell::desktop_plugins::ui) fn change_panel_items(
        &mut self,
        token: &Arc<()>,
        cap: &str,
        args: Value,
    ) -> Result<Value, String> {
        let (doc, node) = self.panel_publisher(token, cap)?;
        let node = node.clone();
        let plugin = &doc.surface.key.plugin;
        let edit = Edit::parse(cap, args, doc.publication.revision, |value| {
            self.parse_presentation(plugin, Some(&doc.surface.binding), value)
        })?;
        self.plugin_ui
            .document_for_mut(token)
            .ok_or("Panel closed")?
            .publication
            .apply(edit, self.navigation_revision, node)
    }
    pub(in crate::shell::desktop_plugins::ui) fn change_worker_items(
        &mut self,
        plugin: &str,
        cap: &str,
        args: Value,
    ) -> Result<Value, String> {
        let (publication, node) = self.worker_publisher(plugin, cap)?;
        let node = node.clone();
        let edit = Edit::parse(cap, args, publication.revision, |value| {
            self.parse_presentation(plugin, None, value)
        })?;
        self.plugin_ui
            .workers
            .get_mut(plugin)
            .ok_or("Worker stopped")?
            .publication
            .apply(edit, self.navigation_revision, node)
    }
    pub(in crate::shell::desktop_plugins::ui) fn local_group_targets(
        &self,
        token: &Arc<()>,
    ) -> Result<Value, String> {
        let doc = self.plugin_ui.document_for(token).ok_or("Panel inactive")?;
        if !self.local_session_plugins_available()
            || self.local_node_unavailable()
            || !self.panel_owner_current(doc)
            || doc.surface.binding.scope != work_plugin_api::UiScope::Device
            || !self.context_granted(&doc.surface.key.plugin, work_plugin_api::LIST_UI_GROUPS)
        {
            return Err("Local device panel required".into());
        }
        const MAX_IDS: usize = 1024;
        const MAX_BYTES: usize = 48 * 1024;
        let project = self
            .project
            .and_then(|i| self.snapshot.projects.get(i))
            .filter(|p| !p.removed);
        let mut remaining = MAX_IDS;
        let mut truncated = false;
        let mut members = |projects: &[String]| {
            let mut result = Vec::new();
            for s in self
                .snapshot
                .sessions
                .iter()
                .filter(|s| s.visible() && projects.contains(&s.project_id))
            {
                if remaining == 0 || !valid_instance(&s.id) {
                    truncated = true;
                    break;
                }
                remaining -= 1;
                result.push(&s.id);
            }
            result
        };
        let ids = project
            .map(|p| members(std::slice::from_ref(&p.id)))
            .unwrap_or_default();
        let groups = self.plugin_local_groups();
        let items = groups
            .iter()
            .take(MAX_IDS)
            .map(|(id, projects)| json!({"id":id,"sessionIds":members(projects)}))
            .collect::<Vec<_>>();
        let value = json!({"nodeId":super::super::interactive::LOCAL_USAGE_NODE,"groups":items,"sessionIds":ids,"truncated":false});
        if truncated || groups.len() > MAX_IDS || value.to_string().len() > MAX_BYTES {
            return Ok(
                json!({"nodeId":super::super::interactive::LOCAL_USAGE_NODE,"groups":[],"sessionIds":[],"truncated":true}),
            );
        }
        Ok(value)
    }
}

#[cfg(all(test, feature = "ui-tests"))]
#[gpui::test]
fn panel_deltas_preserve_siblings_and_reject_stale_revisions(cx: &mut gpui::TestAppContext) {
    use super::super::{Key as EntryKey, UiSlot};
    use crate::shell::{desktop_plugins::Store, workbench::Workbench};
    let root = tempfile::tempdir().unwrap();
    let cx = super::super::plugin_tabs_fixture(cx, false, false);
    let registry = |grants: &[&str]| {
        Store(serde_json::from_value(json!({"revision":1,"records":[{"enabled":true,"sha256":"d".repeat(64),"inspector_grants":grants,"manifest":{"schemaVersion":2,"id":"test.cost","name":"Demo","version":"1.0.0","engines":{"work":"*"},"contributions":[
    {"type":"ui","id":"usage","title":"Metrics","scope":"device","slot":"inspector.tabs"},
    {"type":"ui","id":"rows","title":"Cost","scope":"device","slot":"session.row.decorations"}]}}]})).unwrap())
    };
    cx.update(|window,cx|{
        let view=Workbench::from_window(window,cx).unwrap().read(cx).active();
        view.update(cx,|shell,cx|{
            shell.node=Some(Node::share_test_node(root.path()));
            shell.desktop_plugins.set_archives(registry(&[PATCH_UI_ITEMS]));
            let panel=shell.resolve_panel_target("test.cost".into(),"usage".into()).unwrap();
            let binding=panel.binding.clone();
            shell.show_plugin_panel(panel,window,cx);
            shell.sync_plugin_panel(UiSlot::InspectorTabs,true,true,cx);
            let token=shell.plugin_ui.document(UiSlot::InspectorTabs).unwrap().request.clone();
            assert!(shell.panel_ui_revision(&token).is_err());
            let clear=json!({"expectedRevision":0});
            assert!(shell.change_panel_items(&token,CLEAR_UI_ITEMS,clear.clone()).is_err());
            assert!(shell.local_group_targets(&token).is_err());
            assert!(shell.set_live_items(&token,json!({"items":[]})).is_err());
            shell.desktop_plugins.set_archives(registry(&[PATCH_UI_ITEMS,CLEAR_UI_ITEMS,REMOVE_UI_ITEMS,GET_UI_REVISION,work_plugin_api::LIST_UI_GROUPS]));
            assert!(shell.panel_ui_revision(&Arc::new(())).is_err());
            assert_eq!(shell.panel_ui_revision(&token).unwrap(),json!({"revision":0,"count":0}));
            let groups=shell.local_group_targets(&token).unwrap();
            assert_eq!(groups["nodeId"],"rpi-work://local");
            assert!(!groups.to_string().contains("title"));
            let id=groups["sessionIds"][0].as_str().unwrap();
            let key=EntryKey{plugin:"test.cost".into(),contribution:"rows".into()};
            for batch in 0..8 {
                let items=(0..MAX_ITEMS).map(|n|{let index=batch*MAX_ITEMS+n;json!({"id":"rows","instance":if index==0{id.to_owned()}else{format!("other-{index}")},"label":format!("row{index}")})}).collect::<Vec<_>>();
                let update=json!({"expectedRevision":batch,"items":items});
                assert_eq!(shell.change_panel_items(&token,PATCH_UI_ITEMS,update.clone()).unwrap(),json!({"revision":batch+1,"count":MAX_ITEMS}));
                assert!(shell.change_panel_items(&token,PATCH_UI_ITEMS,update).is_err());
            }
            for invalid in [json!({"expectedRevision":8,"items":[{"id":"rows","instance":"overflow"}]}),json!({"expectedRevision":8,"items":[{"id":"rows","instance":id,"label":"modified"},{"id":"other"}]})]{assert!(shell.change_panel_items(&token,PATCH_UI_ITEMS,invalid).is_err());}
            assert_eq!(shell.live_item_for(&key,&binding,Some(id)).unwrap().label.as_deref(),Some("row0"));
            assert_eq!(shell.panel_ui_revision(&token).unwrap(),json!({"revision":8,"count":256}));
            let remove=json!({"expectedRevision":8,"items":[{"id":"rows","instance":id}]});
            assert_eq!(shell.change_panel_items(&token,REMOVE_UI_ITEMS,remove).unwrap()["count"],1);
            assert!(shell.live_item_for(&key,&binding,Some(id)).is_none());
            assert_eq!(shell.change_panel_items(&token,CLEAR_UI_ITEMS,json!({"expectedRevision":9})).unwrap(),json!({"count":255,"revision":10}));
            assert_eq!(shell.panel_ui_revision(&token).unwrap(),json!({"revision":10,"count":0}));
            let original = shell.node.replace(Node::share_test_node(root.path()));
            assert!(shell.panel_ui_revision(&token).is_err());
            assert!(shell.change_panel_items(&token,CLEAR_UI_ITEMS,json!({"expectedRevision":10})).is_err());
            shell.node = original;
            shell.desktop_plugins.set_archives(registry(&[work_plugin_api::SET_UI_ITEMS,GET_UI_REVISION,PATCH_UI_ITEMS]));
            assert_eq!(shell.set_live_items(&token,json!({"items":[{"id":"rows","label":"legacy"}]})).unwrap(),1);
            let mut recovery=json!({"expectedRevision":10,"items":[{"id":"rows","label":"updated"}]});
            assert!(shell.change_panel_items(&token,PATCH_UI_ITEMS,recovery.clone()).is_err());
            let status=shell.panel_ui_revision(&token).unwrap();
            assert_eq!(status,json!({"revision":11,"count":1}));
            recovery["expectedRevision"]=status["revision"].clone();
            assert_eq!(shell.change_panel_items(&token,PATCH_UI_ITEMS,recovery).unwrap(),json!({"revision":12,"count":1}));
            shell.desktop_plugins.set_archives(registry(&[PATCH_UI_ITEMS]));
            assert!(shell.panel_ui_revision(&token).is_err());
            shell.desktop_plugins.set_archives(registry(&[]));
            assert!(shell.local_group_targets(&token).is_err());
        });
    });
}
