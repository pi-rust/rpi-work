//! A panel can request one host prompt per clicked row. Consent never crosses the bridge.
use super::{Context, Shell, UiSlot, Window};
use gpui::{App, PromptButton, PromptLevel};
use serde_json::{Value, json};
use std::sync::Arc;
use work_plugin_api::LOCATE_SEARCH_RESULT;

impl Shell {
    pub(in crate::shell::desktop_plugins::ui) fn locate_search_result(
        &mut self,
        token: &Arc<()>,
        reference: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Value, String> {
        self.request_search_location(token, reference, window, cx, |revision, plugin, hash| {
            work_host::plugins::Store::admit_inspector_call(
                revision,
                plugin,
                hash,
                LOCATE_SEARCH_RESULT,
            )
        })
    }

    fn location_request_current(
        &self,
        token: &Arc<()>,
        reference: &str,
        locating: bool,
        window: &Window,
        cx: &App,
    ) -> bool {
        self.live_inspector(token, window)
            && self
                .plugin_ui
                .document_for(token)
                .and_then(|doc| doc.invocation.as_ref())
                .is_some_and(|pending| {
                    pending.locating == locating
                        && pending.action.slot == UiSlot::WorkspaceSearchResultActions
                        && pending.reference.as_deref() == Some(reference)
                        && pending.action.target.instance() == Some(reference)
                        && self.context_granted(
                            &pending.action.source.key.plugin,
                            LOCATE_SEARCH_RESULT,
                        )
                        && self.invocation_current(token, pending, cx)
                })
    }

    fn request_search_location<G: Send + 'static>(
        &mut self,
        token: &Arc<()>,
        reference: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
        admit: impl FnOnce(u64, &str, &str) -> Result<G, String> + Send + 'static,
    ) -> Result<Value, String> {
        let unavailable = self.tr("搜索结果不可用。", "Search result unavailable.");
        if !self.location_request_current(token, reference, false, window, cx) {
            return Err(unavailable.into());
        }
        // Keep no node handles alive while the user considers the prompt.
        let description = self
            .search_location(reference, window, cx)
            .ok_or(unavailable)?
            .detail;
        let doc = self.plugin_ui.document_for_mut(token).ok_or(unavailable)?;
        let plugin = doc.surface.key.plugin.clone();
        let revision = doc.revision;
        let hash = self
            .desktop_plugins
            .archives
            .records()
            .iter()
            .find(|r| r.enabled && r.manifest.id == plugin)
            .ok_or(unavailable)?
            .sha256
            .clone();
        // Keep the receipt in the document so unmount, timeout or replacement
        // invalidates even a prompt whose answer arrives after a remount.
        doc.invocation.as_mut().ok_or(unavailable)?.locating = true;
        let detail = format!(
            "{} · {plugin}\n{}",
            self.tr("请求插件", "Requesting plugin"),
            description
        );
        let answer = window.prompt(
            PromptLevel::Warning,
            self.tr("定位所选搜索结果？", "Locate the selected search result?"),
            Some(&detail),
            &[
                PromptButton::cancel(self.tr("取消", "Cancel")),
                PromptButton::ok(self.tr("定位", "Locate")),
            ],
            cx,
        );
        let token = token.clone();
        let reference = reference.to_owned();
        let background = cx.background_executor().clone();
        cx.spawn_in(window, async move |this, cx| {
            if answer.await != Ok(1) {
                return;
            }
            let current = |window: &mut Window, cx: &mut App| {
                let view = this.upgrade()?;
                let shell = view.read(cx);
                if !shell.location_request_current(&token, &reference, true, window, cx) {
                    return None;
                }
                shell
                    .search_location(&reference, window, cx)
                    .filter(|fresh| fresh.detail == description)
            };
            let Ok(Some(location)) = cx.update(current) else {
                return;
            };
            if !location.authenticated().await {
                return;
            }
            // The bridge admission ended when the prompt was accepted. Reopen
            // the registry after the wait and hold its read lock through dispatch.
            let Ok(_guard) = background
                .spawn(async move { admit(revision, &plugin, &hash) })
                .await
            else {
                return;
            };
            let _ = cx.update(|window, cx| {
                if let Some(fresh) = current(window, cx) {
                    fresh.show(window, cx);
                }
            });
        })
        .detach();
        Ok(json!({"accepted": true}))
    }
}

#[cfg(all(test, feature = "ui-tests"))]
#[gpui::test]
fn only_the_confirmed_live_search_click_can_navigate(cx: &mut gpui::TestAppContext) {
    use crate::shell::{desktop_plugins::Store, workbench::Workbench};
    use work_plugin_api::TAKE_UI_ACTION;
    let root = tempfile::tempdir().unwrap();
    let cx = super::super::plugin_tabs_fixture(cx, false, false);
    let catalog = |grants: &[&str]| {
        Store(serde_json::from_value(json!({"revision":2,"records":[{"enabled":true,"inspector_grants":grants,"sha256":"a".repeat(64),"manifest":{"schemaVersion":2,"version":"1.0.0","id":"lookup","name":"Lookup","engines":{"work":"*"},"contributions":[
            {"type":"ui","slot":"workspace.bottom.panels","scope":"project","id":"details","title":"Details"},
            {"type":"ui","slot":"workspace.search.result.actions","scope":"project","id":"inspect","title":"Inspect","action":{"type":"runAction","target":"details"}}
        ]}}]})).unwrap())
    };
    let view = cx.update(|window, cx| {
        window.activate_window();
        let view = Workbench::from_window(window, cx)
            .unwrap()
            .read(cx)
            .active();
        view.update(cx, |shell, _| {
            shell.project = Some(0);
            shell.session = Some(0);
            shell.node = Some(crate::data::Node::share_test_node(root.path()));
            shell
                .snapshot
                .sessions
                .retain(|s| s.project_id == "rpi-work");
            shell.snapshot.projects[1].name = "private-project-result".into();
        });
        view
    });
    for scenario in [
        "cancel",
        "revoked",
        "registry",
        "retired",
        "navigation",
        "expired",
        "confirmed",
    ] {
        cx.update(|window, cx| {
            view.update(cx, |shell, cx| {
                shell
                    .desktop_plugins
                    .set_archives(catalog(&[TAKE_UI_ACTION, LOCATE_SEARCH_RESULT]));
                shell.open_workbench_search(window, cx);
                shell.search.set_value("private-project-result");
                cx.notify();
            })
        });
        cx.run_until_parked();
        let bounds = cx
            .debug_bounds("plugin-action/workspace.search.result.actions/lookup/inspect")
            .unwrap();
        cx.simulate_click(bounds.center(), Default::default());
        cx.run_until_parked();
        let answer = cx.update(|window, cx| {
            view.update(cx, |shell, cx| {
                let token = shell
                    .plugin_ui
                    .document(UiSlot::BottomPanels)
                    .unwrap()
                    .request
                    .clone();
                let action = shell.take_ui_action(&token, cx).unwrap();
                assert!(!action.to_string().contains("private-project-result"));
                let reference = action["context"]["instance"].as_str().unwrap();
                assert!(
                    shell
                        .locate_search_result(&Arc::new(()), reference, window, cx)
                        .is_err()
                );
                assert!(
                    shell
                        .locate_search_result(&token, "wrong", window, cx)
                        .is_err()
                );
                assert!(shell.take_search_result(&token, reference, cx).is_none());
                let accepted = shell
                    .request_search_location(
                        &token,
                        reference,
                        window,
                        cx,
                        move |revision, plugin, hash| {
                            assert_eq!(revision, 2);
                            assert_eq!(plugin, "lookup");
                            assert_eq!(hash, "a".repeat(64));
                            if scenario == "registry" {
                                Err("revoked".into())
                            } else {
                                Ok(())
                            }
                        },
                    )
                    .unwrap();
                assert_eq!(accepted, json!({"accepted":true}));
                assert!(
                    shell
                        .locate_search_result(&token, reference, window, cx)
                        .is_err()
                );
                assert_eq!(shell.project, Some(0));
                match scenario {
                    "revoked" => shell
                        .desktop_plugins
                        .set_archives(catalog(&[TAKE_UI_ACTION])),
                    "retired" => shell.plugin_ui.close_dock(UiSlot::BottomPanels),
                    "navigation" => shell.navigation_revision += 1,
                    "expired" => {
                        shell
                            .plugin_ui
                            .document_for_mut(&token)
                            .unwrap()
                            .invocation
                            .as_mut()
                            .unwrap()
                            .expires = std::time::Instant::now()
                    }
                    _ => {}
                }
                if scenario == "cancel" {
                    shell.tr("取消", "Cancel")
                } else {
                    shell.tr("定位", "Locate")
                }
            })
        });
        assert!(cx.has_pending_prompt());
        cx.simulate_prompt_answer(answer);
        cx.run_until_parked();
        cx.update(|_, cx| {
            assert_eq!(
                view.read(cx).project,
                Some(usize::from(scenario == "confirmed")),
                "{scenario}"
            );
        });
    }
}
