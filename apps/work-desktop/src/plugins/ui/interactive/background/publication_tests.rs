//! Exercise the same Active binding and publication as the request loop with an
//! in-memory event channel. No JavaScript runtime, network or registry is required.
use super::*;
use crate::shell::{desktop_plugins, workbench::Workbench};
use work_plugin_api::{GET_UI_REVISION, PATCH_UI_ITEMS, SET_UI_ITEMS, host_permission};

#[gpui::test]
fn worker_publication_survives_its_panel_but_not_its_authority(cx: &mut gpui::TestAppContext) {
    use super::super::super::{Key, plugin_tabs_fixture};
    let root = tempfile::tempdir().unwrap();
    let cx = plugin_tabs_fixture(cx, false, false);
    let plugin = "project.status";
    let permissions = [
        SET_UI_ITEMS,
        PATCH_UI_ITEMS,
        GET_UI_REVISION,
        RECEIVE_UI_ACTION,
        REPORT_UI_ACTION,
    ]
    .map(|name| host_permission(name).unwrap());
    let registry = |generation: u64, revoked: bool| {
        let mut worker = vec!["background.run".to_string()];
        worker.extend(permissions.iter().cloned());
        let mut grants = worker.clone();
        if revoked {
            grants.retain(|p| p != &permissions[2] && p != &permissions[4]);
        }
        grants.extend([SET_UI_ITEMS.to_owned(), GET_UI_REVISION.to_owned()]);
        desktop_plugins::Store(serde_json::from_value(json!({"revision":1,"records":[{
            "enabled":true,"sha256":"a".repeat(64),"inspector_grants":grants,"worker_revision":generation,
            "manifest":{"schemaVersion":2,"id":plugin,"name":"Status","version":"1.0.0","engines":{"work":"*"},
            "background":{"activation":"project","permissions":worker},"contributions":[
                {"type":"ui","id":"panel","title":"Status","scope":"project","slot":"workspace.bottom.panels"},
                {"type":"ui","id":"hint","title":"Hint","scope":"project","slot":"composer.above"}
            ]}}]})).unwrap())
    };
    cx.update(|window, cx| {
        let view = Workbench::from_window(window, cx)
            .unwrap()
            .read(cx)
            .active();
        view.update(cx, |shell, cx| {
            let node = Node::share_test_node(root.path());
            shell.node = Some(node.clone());
            shell.desktop_plugins.set_archives(registry(1, false));
            let panel = shell
                .resolve_panel_target(plugin.into(), "panel".into())
                .unwrap();
            let scope = panel.binding.clone();
            shell.show_plugin_panel(panel, window, cx);
            let slot = UiSlot::BottomPanels;
            shell.sync_plugin_panel(slot, true, true, cx);
            let token = shell.plugin_ui.document(slot).unwrap().request.clone();
            let mut receiver = shell.test_publication_worker(plugin);
            assert_eq!(shell.worker_action_state(plugin), "workerNotSubscribed");
            let run = shell.plugin_ui.workers.get_mut(plugin).unwrap();
            let subscription = json!({"subscribe":true,"track":true});
            let mut legacy = (*run.binding.record).clone();
            legacy.inspector_grants.remove(&permissions[4]);
            assert!(Actions::subscribe(subscription.clone(), &legacy).is_err());
            assert!(
                Actions::subscribe(json!({"subscribe":false,"track":true}), &run.binding.record)
                    .is_err()
            );
            assert!(
                Actions::subscribe(json!({"subscribe":true,"track":null}), &run.binding.record)
                    .is_err()
            );
            run.actions = Actions::subscribe(json!({"subscribe":true}), &legacy).unwrap();
            let action_slot = UiSlot::WorkspaceTitlebarActions;
            assert_eq!(
                run.actions
                    .as_mut()
                    .unwrap()
                    .enqueue(&run.binding, "test", action_slot, None, cx),
                Receipt::Queued
            );
            assert_eq!(
                receiver.try_recv().unwrap()["value"],
                json!({"action":"test","slot":action_slot,"instance":null})
            );
            run.actions = Actions::subscribe(subscription, &run.binding.record).unwrap();
            let sender = run.binding.events.clone();
            assert_eq!(shell.worker_action_state(plugin), "eligible");
            let permit = sender.try_reserve().unwrap();
            assert_eq!(shell.worker_action_state(plugin), "workerQueueFull");
            assert!(shell.worker_action_available(plugin));
            let enqueue = |shell: &mut Shell, cx: &mut Context<Shell>| {
                let run = shell.plugin_ui.workers.get_mut(plugin).unwrap();
                run.actions
                    .as_mut()
                    .unwrap()
                    .enqueue(&run.binding, "test", action_slot, None, cx)
            };
            assert_eq!(enqueue(shell, cx), Receipt::Full);
            assert!(shell.pending_worker_action(plugin).is_none());
            drop(permit);
            assert_eq!(shell.worker_action_state(plugin), "eligible");
            assert_eq!(enqueue(shell, cx), Receipt::Queued);
            let (id, progress) = shell.pending_worker_action(plugin).unwrap();
            assert_eq!(progress, None);
            assert_eq!(receiver.try_recv().unwrap()["value"]["invocationId"], id);
            let key = Key {
                plugin: plugin.into(),
                contribution: "hint".into(),
            };
            let label = |shell: &Shell| {
                shell
                    .live_presentation(&key, &scope)
                    .and_then(|item| item.label.clone())
            };
            let items = |text: &str| json!({"items":[{"id":"hint","label":text}]});
            assert_eq!(shell.set_live_items(&token, items("panel")).unwrap(), 1);
            assert_eq!(
                shell.worker_ui_revision(plugin).unwrap(),
                json!({"revision":0,"count":0})
            );
            assert!(shell.worker_ui_revision("another.worker").is_err());
            assert_eq!(
                shell.publish_worker_items(plugin, items("worker")).unwrap(),
                1
            );
            assert_eq!(label(shell).as_deref(), Some("panel"));
            shell.plugin_ui.close_dock(slot);
            assert!(shell.panel_ui_revision(&token).is_err());
            assert_eq!(label(shell).as_deref(), Some("worker"));
            let mut patch = items("continued");
            patch["expectedRevision"] = json!(0);
            assert!(
                shell
                    .change_worker_items(plugin, PATCH_UI_ITEMS, patch.clone())
                    .is_err()
            );
            let state = shell.worker_ui_revision(plugin).unwrap();
            assert_eq!(state, json!({"revision":1,"count":1}));
            patch["expectedRevision"] = state["revision"].clone();
            assert_eq!(
                shell
                    .change_worker_items(plugin, PATCH_UI_ITEMS, patch)
                    .unwrap(),
                json!({"revision":2,"count":1})
            );
            assert_eq!(label(shell).as_deref(), Some("continued"));
            let expired = |shell: &mut Shell| {
                assert!(label(shell).is_none());
                assert!(shell.pending_worker_action(plugin).is_none());
                assert!(shell.worker_ui_revision(plugin).is_err());
                assert!(shell.publish_worker_items(plugin, items("late")).is_err());
            };
            shell.navigation_revision += 1;
            expired(shell);
            shell.navigation_revision -= 1;
            shell.node = Some(Node::share_test_node(root.path()));
            expired(shell);
            shell.node = Some(node);
            shell.desktop_plugins.set_archives(registry(2, false));
            expired(shell);
            shell.desktop_plugins.set_archives(registry(1, true));
            expired(shell);
            shell.desktop_plugins.set_archives(registry(1, false));
            assert_eq!(label(shell).as_deref(), Some("continued"));
            assert_eq!(shell.pending_worker_action(plugin), Some((id, None)));
            drop(receiver);
            expired(shell);
            shell.desktop_plugins.set_preferences(
                serde_json::from_value(json!({"market":{"safe_mode":true}})).unwrap(),
            );
            assert!(
                shell
                    .resolve_panel_target(plugin.into(), "panel".into())
                    .is_none()
            );
            shell.reconcile_plugin_surfaces();
            assert!(!shell.plugin_ui.workers.contains_key(plugin));
            shell.desktop_plugins.set_preferences(Default::default());
            assert!(
                shell
                    .resolve_panel_target(plugin.into(), "panel".into())
                    .is_some()
            );
            expired(shell);
            shell.desktop_plugins.set_archives(registry(2, true));
            shell.reconcile_plugin_surfaces();
            assert!(!shell.plugin_ui.workers.contains_key(plugin));
        });
    });
}

impl Shell {
    pub(in crate::shell::desktop_plugins::ui) fn test_publication_worker(
        &mut self,
        plugin: &str,
    ) -> mpsc::Receiver<Value> {
        let shell = self;
        let record = shell.desktop_plugins.archives.records()[0].clone();
        let project = &shell.snapshot.projects[shell.project.unwrap()];
        let owner = ProjectPanel {
            plugin: plugin.into(),
            digest: record.sha256.clone(),
            revision: shell.desktop_plugins.archives.revision,
            project: project.id.clone(),
            root: project.path.clone(),
        };
        let (events, receiver) = mpsc::channel(1);
        let (lifetime, changed) = tokio::sync::watch::channel(());
        let binding = Binding {
            record: Arc::new(record),
            owner,
            node: shell.node.clone().unwrap(),
            navigation: shell.navigation_revision,
            events,
            stream: Default::default(),
            feed_generation: None,
            changed,
        };
        shell.plugin_ui.workers.insert(
            plugin.into(),
            Active {
                activity: None,
                actions: None,
                publication: Default::default(),
                binding,
                token: Arc::new(()),
                logs: Default::default(),
                _lifetime: lifetime,
                _task: Task::ready(()),
            },
        );
        receiver
    }
}
