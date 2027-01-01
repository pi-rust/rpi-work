//! Bounded display data attached to one original message gesture, never a command.
use super::super::{Binding, Key};
use super::{ActionTarget, ContextAction, Invocation, Shell, UiSlot};
use crate::shell::Row;
use gpui::App;
use serde::Deserialize;
use serde_json::Value;
use std::sync::Arc;
use work_plugin_api::PUBLISH_MESSAGE_CARD;
use work_plugin_api::{Contribution, UiComponent, UiScope};

const SLOT: UiSlot = UiSlot::MessageRenderer;
const EXPIRED: &str = "message_card_expired";
const INVALID: &str = "message_card_invalid";
// Each invocation already expires after ACTION_LIFETIME. Bound repaints per gesture as well.
const MAX_UPDATES: u32 = 16;

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Update {
    reference: String,
    id: String,
    expected_revision: u32,
    component: UiComponent,
}

pub(super) struct Lease {
    index: usize,
    revision: u32,
    published: Option<(String, UiComponent)>,
}

fn eligible(row: &Row, role: &str) -> bool {
    row.has_durable_key()
        && matches!(
            (role, row),
            ("user", Row::User { .. })
                | (
                    "assistant",
                    Row::Assistant {
                        streaming: false,
                        ..
                    }
                )
        )
}

impl Shell {
    pub(super) fn message_lease(&self, action: &ContextAction) -> Option<Lease> {
        let ActionTarget::Message { row, role } = action.target.as_ref() else {
            return None;
        };
        if action.sequence != self.transcript.rows_revision
            || !matches!(
                action.slot,
                UiSlot::ConversationMessageHeader | UiSlot::ConversationMessageFooter
            )
            || action.source.binding.scope != UiScope::Session
            || !self.node.as_ref()?.is_local()
            || !self.context_granted(&action.source.key.plugin, PUBLISH_MESSAGE_CARD)
            || self.transcript.user_history.browsing()
            || self.transcript.session != self.session
        {
            return None;
        }
        // Resolve once on a real user gesture. Paint and updates use only this checked index.
        let index = self.transcript.rows.iter().position(|r| r.key() == row)?;
        eligible(&self.transcript.rows[index], role).then_some(Lease {
            index,
            revision: 0,
            published: None,
        })
    }
    fn card_current(&self, token: &Arc<()>, pending: &Invocation, cx: &App) -> bool {
        let Some(lease) = &pending.card else {
            return false;
        };
        let action = &pending.action;
        let ActionTarget::Message { row, role } = action.target.as_ref() else {
            return false;
        };
        action.sequence == self.transcript.rows_revision
            && self.transcript.session == self.session
            && !self.transcript.user_history.browsing()
            && self
                .transcript
                .rows
                .get(lease.index)
                .is_some_and(|r| r.key() == row && eligible(r, role))
            && self.context_granted(&action.source.key.plugin, PUBLISH_MESSAGE_CARD)
            && self.invocation_current(token, pending, cx)
    }
    pub(in crate::shell::desktop_plugins::ui) fn publish_message_card(
        &mut self,
        token: &Arc<()>,
        value: Value,
        cx: &App,
    ) -> Result<u32, String> {
        if !value.is_object() {
            return Err(INVALID.into());
        }
        let update: Update = serde_json::from_value(value).map_err(|_| INVALID)?;
        let doc = self.plugin_ui.document_for(token).ok_or(EXPIRED)?;
        let pending = doc.invocation.as_ref().ok_or(EXPIRED)?;
        let lease = pending.card.as_ref().ok_or(EXPIRED)?;
        if !self.card_current(token, pending, cx)
            || pending.reference.as_deref() != Some(&update.reference)
            || lease.revision != update.expected_revision
            || lease.revision >= MAX_UPDATES
            || lease
                .published
                .as_ref()
                .is_some_and(|(id, _)| *id != update.id)
        {
            return Err(EXPIRED.into());
        }
        let key = Key {
            plugin: doc.surface.key.plugin.clone(),
            contribution: update.id.clone(),
        };
        let entry = self.desktop_plugins.entry(&key, SLOT).ok_or(INVALID)?;
        let Contribution::Ui {
            component: Some(base),
            tool: Some(role),
            scope: UiScope::Session,
            ..
        } = entry.view
        else {
            return Err(INVALID.into());
        };
        if !matches!(pending.action.target.as_ref(),ActionTarget::Message{role:r,..} if r==role)
            || std::mem::discriminant(base.as_ref()) != std::mem::discriminant(&update.component)
            || !update.component.allows_live()
            || !update.component.valid_for(SLOT)
        {
            return Err(INVALID.into());
        }
        let target = self
            .plugin_ui
            .document_for_mut(token)
            .and_then(|d| d.invocation.as_mut())
            .and_then(|i| i.card.as_mut())
            .ok_or(EXPIRED)?;
        target.published = Some((update.id, update.component));
        target.revision += 1;
        Ok(target.revision)
    }
    pub(in crate::shell::desktop_plugins::ui) fn message_card_data(
        &self,
        key: &Key,
        binding: &Binding,
        context: &ActionTarget,
        cx: &App,
    ) -> Option<&UiComponent> {
        UiSlot::PANELS.iter().find_map(|&slot| {
            let doc = self.plugin_ui.document(slot)?;
            if doc.surface.key.plugin != key.plugin || doc.surface.binding != *binding {
                return None;
            }
            let pending = doc.invocation.as_ref()?;
            let (id, view) = pending.card.as_ref()?.published.as_ref()?;
            (id == &key.contribution
                && pending.action.target.instance() == context.instance()
                && self.card_current(&doc.request, pending, cx))
            .then_some(view)
        })
    }
}

#[cfg(all(test, feature = "ui-tests"))]
mod tests {
    use super::*;
    use crate::shell::{desktop_plugins::Store, workbench::Workbench};
    use gpui::{Context, Window};
    use serde_json::json;
    use work_plugin_api::TAKE_UI_ACTION;

    fn archive(grants: &[&str]) -> Store {
        let mut manifest: Value = serde_json::from_str(include_str!(
            "../../../../../../examples/work-plugin-live-card/plugin.json"
        ))
        .unwrap();
        manifest["engines"]["work"] = json!(crate::shell::desktop_plugins::HOST_VERSION);
        let store=Store(serde_json::from_value(json!({"revision":1,"records":[{"manifest":manifest,"sha256":"a".repeat(64),"enabled":true,"inspector_grants":grants}]})).unwrap());
        store.records()[0]
            .manifest
            .validate(crate::shell::desktop_plugins::HOST_VERSION)
            .unwrap();
        store
    }
    fn gesture(shell: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) -> Arc<()> {
        let action = shell
            .context_actions(
                UiSlot::ConversationMessageHeader,
                ActionTarget::Message {
                    row: "user/first".into(),
                    role: "user",
                },
            )
            .pop()
            .unwrap()
            .1;
        shell.run_context_action(action, window, cx);
        shell
            .plugin_ui
            .document(UiSlot::BottomPanels)
            .unwrap()
            .request
            .clone()
    }
    #[gpui::test]
    fn dynamic_card_matches_one_gesture_and_expires(cx: &mut gpui::TestAppContext) {
        let root = tempfile::tempdir().unwrap();
        let cx = super::super::super::plugin_tabs_fixture(cx, false, false);
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        let view = cx.update(|window, cx| {
            let view = Workbench::from_window(window, cx)
                .unwrap()
                .read(cx)
                .active();
            view.update(cx, |shell, cx| {
                shell.node = Some(crate::data::Node::share_test_node(root.path()));
                shell.apply_frame(shell.session.unwrap(), frame(), cx);
                check_gesture(shell, window, cx);
            });
            view
        });
        cx.run_until_parked();
        cx.update(|_, cx| assert_eq!(view.read(cx).transcript.rows.len(), 2));
    }
    fn frame() -> crate::data::SessionFrame {
        let mut projection = work_core::RunProjection::new("dark");
        projection.phase = work_core::RunPhase::Settled(work_core::SettlementOutcome::Completed);
        crate::data::SessionFrame {
            session_id: "dark".into(),
            history: Arc::new(vec![
                json!({"role":"user","entryId":"first","content":"private sample"}),
                json!({"role":"user","entryId":"second","content":"other"}),
            ]),
            message_page: Default::default(),
            projection,
            settlement: None,
            access: None,
            dialogs: vec![],
            pending_resume: false,
            event: "agent_settled".into(),
            tool_call_id: None,
            thinking_boundary: None,
            compaction_active: None,
            output_tokens: None,
            observed_at: std::time::Instant::now(),
        }
    }
    fn check_gesture(shell: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) {
        shell
            .desktop_plugins
            .set_archives(archive(&[TAKE_UI_ACTION]));
        let old = gesture(shell, window, cx);
        assert!(
            shell
                .take_ui_action(&old, cx)
                .unwrap()
                .get("cardReference")
                .is_none()
        );
        shell
            .desktop_plugins
            .set_archives(archive(&[TAKE_UI_ACTION, PUBLISH_MESSAGE_CARD]));
        let token = gesture(shell, window, cx);
        let claim = shell.take_ui_action(&token, cx).unwrap();
        assert!(!claim.to_string().contains("private sample"));
        assert!(shell.take_ui_action(&token, cx).is_none());
        let mut update = json!({"reference":claim["cardReference"],"id":"input","expectedRevision":0,"component":{"kind":"table","columns":["Task"],"rows":[["One"],["Two"]]}});
        for patch in [
            json!({"id":"output"}),
            json!({"reference":"bad"}),
            json!({"row":"user/second"}),
            json!({"component":{"kind":"list","items":["wrong shape"]}}),
            json!({"component":{"kind":"buttons","items":[{"label":"Run","target":"review"}]}}),
        ] {
            let mut bad = update.clone();
            bad.as_object_mut()
                .unwrap()
                .extend(patch.as_object().unwrap().clone());
            assert!(shell.publish_message_card(&token, bad, cx).is_err());
        }
        assert!(
            shell
                .publish_message_card(&old, update.clone(), cx)
                .is_err()
        );
        assert_eq!(
            shell
                .publish_message_card(&token, update.clone(), cx)
                .unwrap(),
            1
        );
        assert!(
            shell
                .publish_message_card(&token, update.clone(), cx)
                .is_err()
        );
        let doc = shell.plugin_ui.document_for(&token).unwrap();
        let key = Key {
            plugin: "example.live-card".into(),
            contribution: "input".into(),
        };
        let get = |row: &str| {
            shell
                .message_card_data(
                    &key,
                    &doc.surface.binding,
                    &ActionTarget::Message {
                        row: row.into(),
                        role: "user",
                    },
                    cx,
                )
                .is_some()
        };
        assert!(get("user/first"));
        assert!(!get("user/second"));
        for revision in 1..MAX_UPDATES {
            update["expectedRevision"] = json!(revision);
            assert_eq!(
                shell
                    .publish_message_card(&token, update.clone(), cx)
                    .unwrap(),
                revision + 1
            );
        }
        update["expectedRevision"] = json!(MAX_UPDATES);
        assert!(
            shell
                .publish_message_card(&token, update.clone(), cx)
                .is_err()
        );
        shell
            .plugin_ui
            .document_for_mut(&token)
            .unwrap()
            .sync_mount(false);
        assert!(
            shell
                .publish_message_card(&token, update.clone(), cx)
                .is_err()
        );
        for mode in ["suspended", "expired", "navigated", "changed", "revoked"] {
            let token = gesture(shell, window, cx);
            update["expectedRevision"] = json!(0);
            update["reference"] =
                shell.take_ui_action(&token, cx).unwrap()["cardReference"].clone();
            assert_eq!(
                shell
                    .publish_message_card(&token, update.clone(), cx)
                    .unwrap(),
                1
            );
            update["expectedRevision"] = json!(1);
            let doc = shell.plugin_ui.document_for_mut(&token).unwrap();
            match mode {
                "suspended" => doc.sync_mount(false),
                "expired" => doc.invocation.as_mut().unwrap().expires = std::time::Instant::now(),
                "navigated" => shell.navigation_revision += 1,
                "changed" => shell.transcript.rows_revision += 1,
                "revoked" => shell
                    .desktop_plugins
                    .set_archives(archive(&[TAKE_UI_ACTION])),
                _ => unreachable!(),
            }
            assert!(
                shell
                    .publish_message_card(&token, update.clone(), cx)
                    .is_err(),
                "{mode}"
            );
        }
    }

    #[gpui::test]
    fn dynamic_card_paints_only_the_selected_table_and_restores_the_manifest(
        cx: &mut gpui::TestAppContext,
    ) {
        use crate::frame_probe::{bounds, painted};
        let root = tempfile::tempdir().unwrap();
        let cx = super::super::super::plugin_tabs_fixture(cx, false, false);
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        let view = cx.update(|window, cx| {
            let view = Workbench::from_window(window, cx)
                .unwrap()
                .read(cx)
                .active();
            view.update(cx, |shell, cx| {
                shell.node = Some(crate::data::Node::share_test_node(root.path()));
                shell.apply_frame(shell.session.unwrap(), frame(), cx);
                shell
                    .desktop_plugins
                    .set_archives(archive(&[TAKE_UI_ACTION, PUBLISH_MESSAGE_CARD]));
                shell.repaint_transcript(cx);
                cx.notify();
            });
            view
        });
        cx.run_until_parked();
        let first = bounds(cx, "message-card/example.live-card/input/user/first").unwrap();
        cx.simulate_click(first.center(), Default::default());
        cx.run_until_parked();
        assert!(painted(cx, "plugin-grid-row-0"));
        assert!(!painted(cx, "plugin-grid-row-1"));
        let token = cx.update(|window, cx| {
            view.update(cx, |shell, cx| {
                let token = gesture(shell, window, cx);
                let claim = shell.take_ui_action(&token, cx).unwrap();
                let update = json!({
                    "reference":claim["cardReference"],"id":"input","expectedRevision":0,
                    "component":{"kind":"table","columns":["Task"],"rows":[["One"],["Two"]]}
                });
                assert_eq!(shell.publish_message_card(&token, update, cx).unwrap(), 1);
                shell.repaint_transcript(cx);
                cx.notify();
                token
            })
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            let shell = view.read(cx);
            let doc = shell
                .plugin_ui
                .document_for(&token)
                .expect("original document");
            assert!(shell.live_inspector(&token, window), "inactive");
            let pending = doc.invocation.as_ref().expect("retained invocation");
            assert!(shell.card_current(&token, pending, cx), "stale");
            assert!(shell.message_card_expanded(0), "collapsed");
        });
        assert!(painted(cx, "plugin-grid-row-0"));
        assert!(painted(cx, "plugin-grid-row-1"));
        cx.update(|_, cx| {
            view.update(cx, |shell, cx| {
                shell
                    .plugin_ui
                    .document_for_mut(&token)
                    .unwrap()
                    .sync_mount(false);
                cx.notify();
            })
        });
        cx.run_until_parked();
        assert!(painted(cx, "plugin-grid-row-0"));
        assert!(!painted(cx, "plugin-grid-row-1"));
    }
}
