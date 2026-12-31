use super::*;
use crate::{
    data::{
        Node, SessionFrame,
        sharing_invitations::{Request, Response},
    },
    shell::resource_settings::outlet_tests::{fixture, plugin},
};
use gpui::{TestAppContext, px};
use serde_json::json;
use work_core::{
    AgentDescriptor, CapabilitySet, ConnectionState, RunProjection, TransportIdentity,
};

fn synced_frame(shell: &Shell) -> SessionFrame {
    let id = shell.snapshot.sessions[shell.session.unwrap()].id.clone();
    SessionFrame {
        projection: RunProjection::new(&id),
        session_id: id,
        history: Default::default(),
        message_page: Default::default(),
        settlement: None,
        access: Some(work_client::SessionAccess {
            descriptor: AgentDescriptor {
                identity: TransportIdentity::new("rpi", None, "rpc"),
                capabilities: CapabilitySet::http_default(),
            },
            supported_commands: vec!["get_state".into()],
            snapshot_limit: true,
            dialog_reply: false,
            prompt_content: None,
        }),
        dialogs: vec![],
        pending_resume: false,
        event: String::new(),
        tool_call_id: None,
        thinking_boundary: None,
        compaction_active: None,
        output_tokens: None,
        observed_at: std::time::Instant::now(),
    }
}

#[gpui::test]
fn node_tools_require_current_access_and_open_the_device_panel(cx: &mut TestAppContext) {
    const DIAGNOSTIC: &str = "plugin-action/node.connection.sections/test.resources/entry-0";
    const HEALTH: &str = "plugin-action/node.health.sections/test.resources/entry-1";
    const MONITOR: &str = "plugin-action/node.monitor.items/test.resources/entry-2";
    const RESOURCES: &str = "plugin-action/node.resource.actions/test.resources/entry-3";
    const PRESENCE: &str = "plugin-action/collaboration.presence.items/test.resources/entry-4";
    let (view, cx) = fixture(cx);
    cx.update(|window, cx| {
        view.update(cx, |shell, cx| {
            // Enter settings before attaching the synthetic remote to avoid discovery.
            shell.open_settings(window, cx);
            shell.open_collaboration_settings(window, cx);
            shell.desktop_plugins.set_archives(plugin(&[
                UiSlot::NodeConnectionSections,
                UiSlot::NodeHealthSections,
                UiSlot::NodeMonitorItems,
                UiSlot::NodeResourceActions,
                UiSlot::CollaborationPresenceItems,
            ]));
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds(DIAGNOSTIC).is_none());
    cx.update(|_, cx| {
        view.update(cx, |shell, cx| {
            shell.node = Some(Node::column_test_node());
            shell.snapshot.node = "https://example.invalid".into();
            shell.observe_remote_health(true, shell.remote_health_revision(), cx);
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds(DIAGNOSTIC).is_some());
    assert!(cx.debug_bounds(HEALTH).is_some());
    for selector in [MONITOR, RESOURCES, PRESENCE] {
        assert!(cx.debug_bounds(selector).is_none());
    }
    cx.update(|_, cx| {
        view.update(cx, |shell, cx| {
            let mut frame = synced_frame(shell);
            frame.session_id = "stale".into();
            shell.runtime.frame = Some(frame);
            assert!(!shell.collaboration_session_ready());
            shell.runtime.frame = Some(synced_frame(shell));
            assert!(shell.collaboration_session_ready());
            let alias = shell.collaboration_outlet_key("node");
            assert!(alias.bytes().all(|ch| ch.is_ascii_hexdigit()));
            assert!(shell.collaboration_outlet_current(UiSlot::NodeResourceActions, Some(&alias)));
            shell.observe_remote_health(false, shell.remote_health_revision(), cx);
            assert!(!shell.collaboration_session_ready());
            assert_ne!(alias, shell.collaboration_outlet_key("node"));
            assert!(!shell.collaboration_outlet_current(UiSlot::NodeResourceActions, Some(&alias)));
            shell.observe_remote_health(true, shell.remote_health_revision(), cx);
            assert!(
                !shell.collaboration_session_ready(),
                "catalog alone cannot verify recovery"
            );
            shell.collaboration = Default::default();
            shell.observe_remote_health(true, shell.remote_health_revision(), cx);
            cx.notify();
        })
    });
    cx.run_until_parked();
    let monitor = cx.debug_bounds(MONITOR).unwrap();
    let action = cx.debug_bounds(RESOURCES).unwrap();
    let presence = cx.debug_bounds(PRESENCE).unwrap();
    assert!(
        action.size.width > px(0.)
            && monitor.bottom() <= action.top()
            && action.bottom() <= presence.top()
    );
    cx.simulate_click(action.center(), Default::default());
    cx.run_until_parked();
    cx.update(|_, cx| {
        let shell = view.read(cx);
        assert!(!shell.settings_plugin_open());
        assert!(shell.plugin_ui.dock_open(UiSlot::FloatingPanel));
    });
}

fn device(id: &str, target: serde_json::Value) -> IssuedDevice {
    serde_json::from_value(json!({"id":id,"revision":1,"deviceName":"Private device",
        "scope":{"target":target,"readOnly":true}}))
    .unwrap()
}

#[test]
fn only_current_scoped_grants_can_prove_a_shared_session() {
    let snapshot = crate::data::Snapshot::fixture();
    let session = &snapshot.sessions[0];
    let mut grant = device("private-id", json!({"sessions":[session.id]}));
    assert!(current_member(&grant, 42) && shares_session(&grant, session));
    assert!(!shares_session(&grant, &snapshot.sessions[1]));
    grant.expires_at = Some(42);
    assert!(!current_member(&grant, 42));
    grant.scope = None;
    assert!(!shares_session(&grant, session));
    assert!(!current_member(&device("", json!("all")), 42));
    assert!(!current_member(&device("id", json!({"projects":[]})), 42));
    assert!(shares_session(
        &device("id", json!({"projects":[session.project_id]})),
        session
    ));
}

#[gpui::test]
fn issued_members_and_shared_activity_are_isolated_from_the_editor(cx: &mut TestAppContext) {
    const MEMBER: &str = "plugin-action/collaboration.member.actions/test.resources/entry-0";
    const SESSION: &str = "plugin-action/collaboration.session.actions/test.resources/entry-1";
    const ACTIVITY: &str = "plugin-action/collaboration.activity.items/test.resources/entry-2";
    let root = tempfile::tempdir().unwrap();
    let (view, cx) = fixture(cx);
    cx.simulate_resize(gpui::size(px(1100.), px(1500.)));
    cx.update(|window, cx| {
        view.update(cx, |shell, cx| {
            shell.open_settings(window, cx);
            shell.open_collaboration_settings(window, cx);
            shell.node = Some(Node::share_test_node(root.path()));
            shell.snapshot.node = "rpi-work://local".into();
            shell.runtime.frame = Some(synced_frame(shell));
            shell.open_share_invitations(window, cx);
            let id = &shell.snapshot.sessions[shell.session.unwrap()].id;
            let list = super::super::InvitationList {
                invitations: Vec::new(),
                devices: vec![device("opaque-private-id", json!({"sessions":[id]}))],
            };
            shell.finish_share_invitation_request(
                Request::List,
                Ok(Some(Response::List(list))),
                cx,
            );
            let inv = shell.node_share.invitations.as_ref().unwrap();
            assert!(shell.share_outlets(inv, cx).is_none());
            shell.desktop_plugins.set_archives(plugin(&[
                UiSlot::CollaborationMemberActions,
                UiSlot::CollaborationSessionActions,
                UiSlot::CollaborationActivityItems,
            ]));
            let key = shell.collaboration_outlet_key(("member", "opaque-private-id", Some(1u64)));
            assert!(key.bytes().all(|b| b.is_ascii_hexdigit()));
            let slot = UiSlot::CollaborationMemberActions;
            assert!(shell.collaboration_outlet_current(slot, Some(&key)));
            assert!(!shell.collaboration_outlet_current(slot, Some("opaque-private-id")));
            let grant = |shell: &mut Shell, expiry| {
                shell
                    .node_share
                    .invitations
                    .as_mut()
                    .unwrap()
                    .list
                    .as_mut()
                    .unwrap()
                    .devices[0]
                    .expires_at = expiry;
            };
            grant(shell, Some(0));
            assert!(!shell.collaboration_outlet_current(slot, Some(&key)));
            grant(shell, None);
            shell.navigation_revision += 1;
            assert!(!shell.collaboration_outlet_current(slot, Some(&key)));
            assert_ne!(
                key,
                shell.collaboration_outlet_key(("member", "opaque-private-id", Some(1u64)))
            );
            shell.runtime.frame.as_mut().unwrap().projection.connection =
                ConnectionState::Resyncing;
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds(MEMBER).is_some());
    assert!(cx.debug_bounds(SESSION).is_none() && cx.debug_bounds(ACTIVITY).is_none());
    cx.update(|_, cx| {
        view.update(cx, |shell, cx| {
            shell.runtime.frame = Some(synced_frame(shell));
            let owner = shell.node.replace(Node::share_test_node(root.path()));
            assert!(
                shell
                    .share_outlets(shell.node_share.invitations.as_ref().unwrap(), cx)
                    .is_none()
            );
            shell.node = owner;
            let inv = shell.node_share.invitations.as_mut().unwrap();
            inv.editor.device = Some(("opaque-private-id".into(), 1));
            assert!(
                shell
                    .share_outlets(shell.node_share.invitations.as_ref().unwrap(), cx)
                    .is_none()
            );
            shell.node_share.invitations.as_mut().unwrap().editor.device = None;
            cx.notify();
        })
    });
    cx.run_until_parked();
    let member = cx.debug_bounds(MEMBER).unwrap();
    let session = cx.debug_bounds(SESSION).unwrap();
    let activity = cx.debug_bounds(ACTIVITY).unwrap();
    assert!(member.bottom() <= session.top() && session.bottom() <= activity.top());
    assert!(cx.debug_bounds("issued-device-0").unwrap().bottom() < member.top());
    cx.simulate_click(session.center(), Default::default());
    cx.run_until_parked();
    cx.update(|_, cx| {
        let shell = view.read(cx);
        assert!(shell.plugin_ui.dock_open(UiSlot::FloatingPanel));
        assert!(!shell.node_share.open && !shell.settings_plugin_open());
    });
}
