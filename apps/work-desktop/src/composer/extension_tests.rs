use super::*;

fn choices() -> Value {
    json!({"items":[
        {"id":"first", "title":"Item 1", "text":"first"},
        {"id":"second", "title":"Item 2", "text":"示例\nsecond", "tokens":5}
    ]})
}

#[test]
fn context_is_strict_bounded_plain_text() {
    let items = parse_offer(&choices()).unwrap();
    assert_eq!(items[1].tokens, Some(5));
    assert_eq!(items[1].text, "示例\nsecond");
    let item = choices()["items"][0].clone();
    for invalid in [
        json!({}),
        json!({"items":[]}),
        json!({"items":[item,item]}),
        json!({"items":[item],"auto":true}),
        json!({"items":vec![item.clone();MAX_ITEMS+1]}),
    ] {
        assert!(parse_offer(&invalid).is_none());
    }
    for (field, bad) in [
        ("id", json!("../private")),
        ("id", json!("a".repeat(MAX_ID + 1))),
        ("title", json!("x\ny")),
        ("title", json!("\u{202e}ab")),
        ("title", json!("a".repeat(MAX_TITLE + 1))),
        ("text", json!(" ")),
        ("text", json!("\0")),
        ("text", json!("x".repeat(MAX_TEXT + 1))),
        ("tokens", json!(-1)),
        ("tokens", json!(1.25)),
        ("tokens", json!(null)),
        ("tokens", json!(u64::MAX)),
        ("send", json!(true)),
    ] {
        let mut value = choices();
        value["items"][0][field] = bad;
        assert!(parse_offer(&value).is_none(), "{field}");
    }
    let mut large = (0..MAX_TOTAL / MAX_TEXT)
        .map(|i| json!({"id":i.to_string(),"title":"a","text":"x".repeat(MAX_TEXT)}))
        .collect::<Vec<_>>();
    assert!(parse_offer(&json!({"items":large})).is_none());
    large.pop();
    assert!(parse_offer(&json!({"items":large})).is_some());
}

#[cfg(feature = "ui-tests")]
mod ui {
    use super::*;
    use crate::shell::{
        desktop_plugins::{HOST_VERSION, Store},
        workbench::Workbench,
    };
    use gpui::{Entity, VisualTestContext, size};

    const PLUGIN: &str = "composer-kit";
    const SLOTS: [UiSlot; 8] = [
        UiSlot::ComposerSendMenu,
        UiSlot::ComposerPreflightSections,
        UiSlot::ComposerPasteActions,
        UiSlot::ComposerVoiceActions,
        UiSlot::ComposerDraftActions,
        UiSlot::ComposerContextProviders,
        UiSlot::ComposerTokenBudget,
        UiSlot::ComposerDropHandlers,
    ];

    fn store(revision: u64, granted: bool, provider: bool) -> Store {
        let mut contributions = vec![
            json!({"type":"ui","id":"panel","slot":"inspector.tabs","scope":"session","title":"Tools"}),
        ];
        for (index, slot) in SLOTS.into_iter().enumerate() {
            if !provider && slot == UiSlot::ComposerContextProviders {
                continue;
            }
            contributions.push(json!({"type":"ui","id":format!("item-{index}"),"slot":slot,"scope":"session","title":"Open",
                "action":{"type":"openPanel","target":"panel"}}));
        }
        archive(revision, granted, true, contributions)
    }

    fn archive(revision: u64, granted: bool, enabled: bool, contributions: Vec<Value>) -> Store {
        let grants = if granted { vec![OFFER_CONTEXT] } else { vec![] };
        let store = Store(serde_json::from_value(json!({"revision":revision,"records":[{
            "manifest":{"schemaVersion":2,"id":PLUGIN,"name":"Composer Kit","version":"1.0.0","engines":{"work":"*"},"contributions":contributions},
            "enabled":enabled,"sha256":"d".repeat(64),"inspector_grants":grants
        }]})).unwrap());
        store.records()[0].manifest.validate(HOST_VERSION).unwrap();
        store
    }

    fn fixture(
        cx: &mut gpui::TestAppContext,
        node: Node,
    ) -> (&mut VisualTestContext, Entity<Shell>) {
        cx.update(|cx| {
            gpui_component::init(cx);
            crate::updates::Updates::initialize(vec![], cx);
        });
        let (_, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| {
                Shell::new(
                    crate::data::Snapshot::fixture(),
                    None,
                    window.appearance(),
                    cx,
                )
            });
            crate::prepare_node_view(&view, window, cx, false);
            Workbench::root(view, window, cx)
        });
        let view = cx.update(|window, cx| {
            let view = Workbench::from_window(window, cx)
                .unwrap()
                .read(cx)
                .active();
            view.update(cx, |shell, cx| {
                shell.set_test_goal_frame(work_core::RunPhase::Ready);
                shell.node = Some(node);
                shell
                    .drafts
                    .edit(shell.draft_key())
                    .input
                    .replace(None, "draft");
                assert!(shell.composer_extensions(true, cx).is_none());
                assert!(shell.send_menu(cx).is_none());
                for slot in CONTEXT_SLOTS {
                    assert!(shell.context_controls(slot, "", cx).is_none());
                }
                shell.desktop_plugins.set_archives(store(1, true, true));
                cx.notify();
            });
            view
        });
        cx.simulate_resize(size(px(1200.), px(920.)));
        cx.run_until_parked();
        (cx, view)
    }

    fn click(cx: &mut VisualTestContext, selector: &'static str) {
        let bounds = cx.debug_bounds(selector).expect(selector);
        cx.simulate_click(bounds.center(), Default::default());
        cx.run_until_parked();
    }

    #[gpui::test]
    fn all_outlets_mount_and_only_host_confirmation_edits(cx: &mut gpui::TestAppContext) {
        let root = tempfile::tempdir().unwrap();
        let (cx, view) = fixture(cx, Node::share_test_node(root.path()));
        click(cx, "composer-send-menu");
        cx.update(|_, cx| {
            view.update(cx, |shell, cx| {
                assert!(shell.suggest_drop_handlers(&[root.path().join("unread.txt")], cx));
                assert!(!shell.drafts.loading_attachments(shell.draft_key()));
            })
        });
        cx.run_until_parked();
        for (index, slot) in SLOTS.into_iter().enumerate() {
            let id = format!("plugin-action/{}/{PLUGIN}/item-{index}", slot.wire_name());
            let id: &'static str = id.leak();
            let bounds = cx.debug_bounds(id).expect(id);
            assert!(
                bounds.size.width > px(0.) && bounds.size.height > px(0.),
                "{id}"
            );
        }
        click(cx, "composer-drop-cancel");
        click(
            cx,
            "plugin-action/composer.context.providers/composer-kit/item-5",
        );
        cx.update(|_, cx| {
            view.update(cx, |shell, cx| {
                assert!(shell.composer.extensions.drop.is_none());
                assert!(
                    shell.desktop_plugin_panels()["panels"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|p| p["plugin"] == PLUGIN && p["selected"] == true)
                );
                assert_eq!(
                    shell.offer_plugin_context(PLUGIN, choices(), cx).unwrap(),
                    json!({"offered":2})
                );
                assert!(
                    shell
                        .composer
                        .extensions
                        .offer
                        .as_ref()
                        .unwrap()
                        .selected
                        .is_none()
                );
            })
        });
        cx.run_until_parked();
        // In drawer mode the panel covers the draft until the user dismisses it.
        if cx.update(|_, cx| view.read(cx).layout.overlay.is_some()) {
            cx.simulate_keystrokes("escape");
            cx.run_until_parked();
        }
        cx.update(|_, cx| assert!(view.read(cx).draft_context_available()));
        click(cx, "context-choice-1");
        cx.update(|_, cx| {
            let shell = view.read(cx);
            let draft = shell.drafts.get(&shell.draft_key()).unwrap();
            assert_eq!(draft.input.text, "draft");
            assert!(draft.attachments.is_empty());
            assert!(draft.attachment_notice.is_none());
            assert_eq!(
                shell.composer.extensions.offer.as_ref().unwrap().selected,
                Some(1)
            );
        });
        click(cx, "context-confirm");
        cx.update(|window, cx| {
            let shell = view.read(cx);
            let draft = shell.drafts.get(&shell.draft_key()).unwrap();
            assert_eq!(draft.input.text, "draft\n\n示例\nsecond");
            assert!(!draft.pending().submitting);
            assert!(shell.composer.extensions.offer.is_none());
            assert!(shell.composer.inputs.focus.is_focused(window));
        });
    }

    #[gpui::test]
    fn file_read_waits_for_the_host_add_button(cx: &mut gpui::TestAppContext) {
        let root = tempfile::tempdir().unwrap();
        let (cx, view) = fixture(cx, Node::share_test_node(root.path()));
        let path = root.path().join("selection.txt");
        cx.update(|_, cx| {
            view.update(cx, |shell, cx| {
                shell
                    .runtime
                    .frame
                    .as_mut()
                    .unwrap()
                    .access
                    .as_mut()
                    .unwrap()
                    .prompt_content = Some(crate::shell::editor::test_prompt_content());
                assert!(shell.suggest_drop_handlers(std::slice::from_ref(&path), cx));
            })
        });
        cx.run_until_parked();
        cx.update(|_, cx| {
            let shell = view.read(cx);
            let draft = shell.drafts.get(&shell.draft_key()).unwrap();
            assert!(draft.attachment_notice.is_none() && draft.attachments.is_empty());
        });
        // The file intentionally does not exist until after the suggestion was rendered.
        std::fs::write(&path, "local selection").unwrap();
        click(cx, "composer-drop-add");
        cx.update(|_, cx| {
            let shell = view.read(cx);
            let draft = shell.drafts.get(&shell.draft_key()).unwrap();
            assert_eq!(draft.attachments.len(), 1);
            assert_eq!(draft.attachments[0].name, "selection.txt");
            assert_eq!(draft.input.text, "draft");
            assert!(!draft.pending().submitting);
            assert!(shell.composer.extensions.drop.is_none());
        });
    }

    #[gpui::test]
    fn stale_or_unprivileged_offers_never_append(cx: &mut gpui::TestAppContext) {
        let root = tempfile::tempdir().unwrap();
        let (cx, view) = fixture(cx, Node::share_test_node(root.path()));
        cx.update(|window, cx| {
            view.update(cx, |shell, cx| {
                let publish = |shell: &mut Shell, cx: &mut Context<Shell>| {
                    shell.offer_plugin_context(PLUGIN, choices(), cx).unwrap();
                    let id = shell
                        .composer
                        .extensions
                        .offer
                        .as_ref()
                        .unwrap()
                        .identity
                        .clone();
                    shell.choose_context(&id, Some(0), cx);
                    assert_eq!(
                        shell.composer.extensions.offer.as_ref().unwrap().selected,
                        Some(0)
                    );
                    id
                };
                assert!(shell.offer_plugin_context("other", choices(), cx).is_err());
                let old = publish(shell, cx);
                let current = publish(shell, cx);
                shell.confirm_context(&old, 0, window, cx);
                shell.confirm_context(&current, 1, window, cx);
                shell.navigation_revision += 1;
                shell.confirm_context(&current, 0, window, cx);
                assert!(shell.composer.extensions.offer.is_none());
                let id = publish(shell, cx);
                shell.desktop_plugins.set_archives(store(2, true, true));
                shell.confirm_context(&id, 0, window, cx);
                assert!(shell.composer.extensions.offer.is_none());
                let id = publish(shell, cx);
                shell.desktop_plugins.set_archives(store(2, false, true));
                shell.confirm_context(&id, 0, window, cx);
                assert!(shell.offer_plugin_context(PLUGIN, choices(), cx).is_err());
                shell.desktop_plugins.set_archives(store(3, true, false));
                assert!(shell.offer_plugin_context(PLUGIN, choices(), cx).is_err());
                shell.desktop_plugins.set_archives(store(4, true, true));
                let id = publish(shell, cx);
                shell.node = Some(Node::share_test_node(root.path()));
                shell.confirm_context(&id, 0, window, cx);
                assert!(shell.composer.extensions.offer.is_none());
                let id = publish(shell, cx);
                shell
                    .drafts
                    .edit(shell.draft_key())
                    .input
                    .replace(None, "!");
                shell.confirm_context(&id, 0, window, cx);
                assert!(shell.composer.extensions.offer.is_none());
                let id = publish(shell, cx);
                shell.runtime.frame.as_mut().unwrap().access = None;
                shell.confirm_context(&id, 0, window, cx);
                assert!(shell.composer.extensions.offer.is_none());
                assert_eq!(
                    shell.drafts.get(&shell.draft_key()).unwrap().input.text,
                    "draft!"
                );
            })
        });
    }

    const CONTEXT_SLOTS: [UiSlot; 6] = [
        UiSlot::ContextSourceProviders,
        UiSlot::ContextItemActions,
        UiSlot::ContextMemorySections,
        UiSlot::ContextBudgetItems,
        UiSlot::ContextCompressionActions,
        UiSlot::ContextReferenceActions,
    ];

    // No legacy provider in this registration. Each click has a distinct destination.
    fn context_store(revision: u64, granted: bool, enabled: bool) -> Store {
        let mut contributions = Vec::new();
        for (index, slot) in CONTEXT_SLOTS.into_iter().enumerate() {
            let panel = format!("panel-{index}");
            contributions.push(json!({"type":"ui","id":panel,"slot":"inspector.tabs","scope":"session","title":panel}));
            let mut entry = json!({"type":"ui","id":format!("context-{index}"),"slot":slot,
                "scope":"session","title":"Open","action":{"type":"openPanel","target":panel}});
            if slot.supports_component() {
                entry["component"] = json!({"kind":"metric","label":"Example","value":"1"});
            }
            contributions.push(entry);
        }
        archive(revision, granted, enabled, contributions)
    }

    fn context_action(index: usize) -> &'static str {
        let slot = CONTEXT_SLOTS[index].wire_name();
        format!("plugin-action/{slot}/{PLUGIN}/context-{index}").leak()
    }

    fn click_context_action(cx: &mut VisualTestContext, view: &Entity<Shell>, index: usize) {
        click(cx, context_action(index));
        let drawer = cx.update(|_, cx| {
            let shell = view.read(cx);
            let panel = format!("panel-{index}");
            assert!(
                shell.desktop_plugin_panels()["panels"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|p| p["plugin"] == PLUGIN && p["panel"] == panel && p["selected"] == true),
                "{panel}"
            );
            shell.layout.overlay.is_some()
        });
        if drawer {
            cx.simulate_keystrokes("escape");
            cx.run_until_parked();
        }
    }

    #[gpui::test]
    fn context_slots_open_their_panels_only_at_live_composer_locations(
        cx: &mut gpui::TestAppContext,
    ) {
        let root = tempfile::tempdir().unwrap();
        let (cx, view) = fixture(cx, Node::share_test_node(root.path()));
        cx.simulate_resize(size(px(1600.), px(1100.)));
        cx.update(|_, cx| {
            view.update(cx, |shell, cx| {
                shell
                    .desktop_plugins
                    .set_archives(context_store(2, true, true));
                shell.preferences.show_context = true;
                cx.notify();
            })
        });
        cx.run_until_parked();
        for index in [1, 4, 5] {
            assert!(cx.debug_bounds(context_action(index)).is_none());
        }
        for index in [0, 2, 3] {
            let id: &'static str = format!("plugin-component/{PLUGIN}/context-{index}").leak();
            assert!(cx.debug_bounds(id).is_some());
        }
        for index in [2, 3, 0] {
            click_context_action(cx, &view, index);
        }
        cx.update(|_, cx| {
            view.update(cx, |shell, cx| {
                shell
                    .runtime
                    .frame
                    .as_mut()
                    .unwrap()
                    .access
                    .as_mut()
                    .unwrap()
                    .supported_commands
                    .push("compact".into());
                assert!(
                    shell
                        .drafts
                        .edit(shell.draft_key())
                        .add_file_reference("example.rs")
                );
                assert_eq!(
                    shell.offer_plugin_context(PLUGIN, choices(), cx).unwrap(),
                    json!({"offered":2})
                );
            })
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds(context_action(1)).is_none());
        click(cx, "context-choice-1");
        for index in [1, 4, 5] {
            click_context_action(cx, &view, index);
        }
        cx.update(|_, cx| {
            let shell = view.read(cx);
            let draft = shell.drafts.get(&shell.draft_key()).unwrap();
            assert_eq!(draft.input.text, "draft");
            assert_eq!(draft.references.len(), 1);
            assert!(!draft.pending().submitting && !shell.session_is_compacting());
        });
        click(cx, "context-confirm");
        // GPUI retains previous frame coordinates. Check the actual rendered
        // contribution factory, not a selector from before confirmation.
        cx.update(|_, cx| {
            view.update(cx, |shell, cx| {
                assert!(shell.composer.extensions.offer.is_none());
                assert!(
                    shell
                        .context_controls(UiSlot::ContextItemActions, "item", cx)
                        .is_none()
                );
            })
        });
        cx.update(|_, cx| {
            view.update(cx, |shell, cx| {
                let draft = shell.drafts.get(&shell.draft_key()).unwrap();
                assert_eq!(draft.input.text, "draft\n\n示例\nsecond");
                assert!(!draft.pending().submitting);
                shell
                    .desktop_plugins
                    .set_archives(context_store(3, true, false));
                cx.notify();
            })
        });
        cx.run_until_parked();
        cx.update(|_, cx| {
            view.update(cx, |shell, cx| {
                for slot in CONTEXT_SLOTS {
                    assert!(!shell.has_plugin_slot(slot));
                    assert!(shell.context_controls(slot, "disabled", cx).is_none());
                }
            })
        });
    }

    #[gpui::test]
    fn context_slots_reject_replaced_selections_grants_and_sessions(cx: &mut gpui::TestAppContext) {
        let root = tempfile::tempdir().unwrap();
        let (cx, view) = fixture(cx, Node::share_test_node(root.path()));
        cx.update(|window, cx| {
            view.update(cx, |shell, cx| {
                let publish = |shell: &mut Shell, cx: &mut Context<Shell>| {
                    shell.offer_plugin_context(PLUGIN, choices(), cx).unwrap();
                    let identity = shell
                        .composer
                        .extensions
                        .offer
                        .as_ref()
                        .unwrap()
                        .identity
                        .clone();
                    shell.choose_context(&identity, Some(0), cx);
                    identity
                };
                shell
                    .desktop_plugins
                    .set_archives(context_store(2, true, true));
                let mut unsafe_offer = choices();
                unsafe_offer["items"][0]["send"] = json!(true);
                assert!(
                    shell
                        .offer_plugin_context(PLUGIN, unsafe_offer, cx)
                        .is_err()
                );
                let identity = publish(shell, cx);
                let first = shell
                    .composer
                    .extensions
                    .offer
                    .as_ref()
                    .unwrap()
                    .selection_key
                    .clone();
                assert_eq!(first.len(), 32);
                assert!(first.bytes().all(|c| c.is_ascii_hexdigit()));
                let item = UiSlot::ContextItemActions;
                assert!(shell.context_outlet_current(item, Some(&first)));
                shell.project_form.open = true;
                assert!(!shell.context_outlet_current(item, Some(&first)));
                shell.project_form.open = false;
                assert!(!shell.context_outlet_current(item, None));
                shell.choose_context(&identity, Some(1), cx);
                assert!(!shell.context_outlet_current(item, Some(&first)));
                shell
                    .desktop_plugins
                    .set_archives(context_store(3, true, true));
                shell.confirm_context(&identity, 1, window, cx);
                assert!(shell.composer.extensions.offer.is_none());
                let identity = publish(shell, cx);
                shell
                    .desktop_plugins
                    .set_archives(context_store(3, false, true));
                shell.confirm_context(&identity, 0, window, cx);
                assert!(shell.composer.extensions.offer.is_none());
                assert!(shell.offer_plugin_context(PLUGIN, choices(), cx).is_err());
                assert_eq!(
                    shell.drafts.get(&shell.draft_key()).unwrap().input.text,
                    "draft"
                );
                let key = shell.draft_key();
                let references = UiSlot::ContextReferenceActions;
                assert!(
                    shell
                        .drafts
                        .edit(key)
                        .add_file_reference("private/example.rs")
                );
                let group = shell.reference_group_key().unwrap();
                assert_eq!(group.len(), 16);
                assert!(group.bytes().all(|c| c.is_ascii_hexdigit()));
                assert!(shell.context_outlet_current(references, Some(&group)));
                assert!(!shell.context_outlet_current(references, Some("private/example.rs")));
                shell.drafts.edit(key).references[0].path = "restored.rs".into();
                assert!(!shell.context_outlet_current(references, Some(&group)));
                let replacement = shell.reference_group_key().unwrap();
                shell.drafts.edit(key).references.clear();
                assert!(!shell.context_outlet_current(references, Some(&replacement)));
                assert!(shell.context_controls(references, "", cx).is_none());
                shell.preferences.show_context = false;
                assert!(!shell.context_outlet_current(UiSlot::ContextBudgetItems, None));
                assert!(
                    !shell
                        .context_outlet_current(UiSlot::ContextMemorySections, Some("unexpected"))
                );
                shell
                    .desktop_plugins
                    .set_archives(context_store(4, true, true));
                shell
                    .runtime
                    .frame
                    .as_mut()
                    .unwrap()
                    .access
                    .as_mut()
                    .unwrap()
                    .descriptor
                    .capabilities
                    .prompt = false;
                assert!(shell.offer_plugin_context(PLUGIN, choices(), cx).is_err());
                assert!(!shell.context_outlet_current(UiSlot::ContextSourceProviders, None));
                shell
                    .runtime
                    .frame
                    .as_mut()
                    .unwrap()
                    .access
                    .as_mut()
                    .unwrap()
                    .descriptor
                    .capabilities
                    .prompt = true;
                assert!(shell.context_outlet_current(UiSlot::ContextSourceProviders, None));
                shell.runtime.frame.as_mut().unwrap().session_id = "other".into();
                for slot in CONTEXT_SLOTS {
                    assert!(shell.context_controls(slot, "", cx).is_none());
                }
            })
        });
    }
}
