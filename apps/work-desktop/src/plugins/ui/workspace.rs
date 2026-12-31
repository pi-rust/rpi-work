//! Extra panel surfaces share the same archive, binding, grant and navigation checks.
use super::{
    AnyElement, Context, Contribution, Div, Input, Shell, State, Surface, UiSlot, Window, div, px,
};
use gpui::prelude::*;

#[derive(Clone)]
pub(in crate::shell) struct PluginCommand {
    pub title: String,
    pub detail: String,
    pub(super) surface: Surface,
    pub(super) slot: UiSlot,
    pub(super) revision: (u64, u64),
    pub(super) context: Option<super::actions::ContextAction>,
    pub(super) publisher: Option<std::sync::Weak<()>>,
}
impl State {
    pub(in crate::shell) fn close_dock(&mut self, slot: UiSlot) {
        self.docks.remove(&slot);
        self.documents.remove(&slot);
    }
    pub(in crate::shell) fn dock_open(&self, slot: UiSlot) -> bool {
        self.docks.contains_key(&slot)
    }
}

impl Shell {
    pub(in crate::shell) fn search_plugin_available(&self, command: &PluginCommand) -> bool {
        if command.revision
            != (
                self.desktop_plugins.archives.revision,
                self.navigation_revision,
            )
        {
            return false;
        }
        let Some(entry) = self.plugin_surface(&command.surface, command.slot) else {
            return false;
        };
        if !self.display_condition(entry.view, &command.surface.binding, None) {
            return false;
        }
        if matches!(
            entry.view,
            Contribution::Ui {
                action: Some(super::UiAction::RunAction { .. }),
                ..
            }
        ) && !self.context_granted(entry.plugin, work_plugin_api::TAKE_UI_ACTION)
        {
            return false;
        }
        command.publisher.as_ref().is_none_or(|publisher| {
            let plugin = entry.plugin;
            self.plugin_ui.workers.get(plugin).is_some_and(|worker| {
                worker.publication.owns(publisher) && worker.presentation_live(self)
            }) || (self.context_granted(plugin, work_plugin_api::SET_UI_ITEMS)
                && UiSlot::PANELS.iter().any(|&slot| {
                    self.plugin_ui.document(slot).is_some_and(|doc| {
                        doc.surface.key.plugin == plugin
                            && doc.surface.binding == command.surface.binding
                            && doc.publication.owns(publisher)
                    })
                }))
        })
    }
    pub(in crate::shell) fn plugin_commands(&self, slot: UiSlot) -> Vec<PluginCommand> {
        self.desktop_plugins
            .entries(slot)
            .filter_map(|entry| {
                let Contribution::Ui {
                    title, scope, text, ..
                } = entry.view
                else {
                    return None;
                };
                let surface = Surface {
                    key: entry.key(),
                    binding: self.plugin_binding(*scope)?,
                };
                let detail = if slot == UiSlot::CommandShortcuts {
                    format!("{} · {title}", entry.plugin)
                } else {
                    entry.plugin.to_owned()
                };
                let title = if slot == UiSlot::CommandShortcuts {
                    text.as_ref().unwrap_or(title)
                } else {
                    title
                };
                Some(PluginCommand {
                    context: None,
                    publisher: None,
                    title: title.clone(),
                    detail,
                    surface,
                    slot,
                    revision: (
                        self.desktop_plugins.archives.revision,
                        self.navigation_revision,
                    ),
                })
            })
            .collect()
    }
    pub(in crate::shell) fn run_plugin_command(
        &mut self,
        command: PluginCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.search_plugin_available(&command) {
            return;
        }
        if let Some(context) = command.context {
            self.run_context_action(context, window, cx);
            return;
        }
        self.invoke_plugin(
            command.surface,
            command.slot,
            command.revision,
            None,
            window,
            cx,
        );
    }
    pub(in crate::shell) fn plugin_shortcut(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if event.is_held
            || !event.keystroke.modifiers.shift
            || self.layout.overlay.is_some()
            || !self.navigation_keyboard_enabled()
            || self.focused_input_is_marked(window)
        {
            return false;
        }
        let key = format!("mod-shift-{}", event.keystroke.key.to_ascii_lowercase());
        let commands = self.plugin_commands(UiSlot::CommandShortcuts);
        let mut matches = commands.into_iter().filter(|cmd| {
            self.plugin_surface(&cmd.surface, cmd.slot)
                .is_some_and(|entry| matches!(entry.view,Contribution::Ui{title,..} if title==&key))
        });
        let Some(command) = matches.next() else {
            return false;
        };
        if matches.next().is_some() {
            return false;
        }
        self.run_plugin_command(command, window, cx);
        true
    }
    pub(in crate::shell) fn workspace_tabs(
        &self,
        slot: UiSlot,
        cx: &Context<Self>,
    ) -> Option<gpui::Stateful<Div>> {
        if self.layout.immersive {
            return None;
        }
        let tabs = self.plugin_items(slot, Input::default(), cx);
        if tabs.is_empty() {
            return None;
        }
        let (key, label) = match slot {
            UiSlot::CenterTabs => ("workspace-center-tabs", self.tr("对话", "Chat")),
            UiSlot::EditorTabs => ("workspace-editor-tabs", self.tr("文件", "Files")),
            UiSlot::BottomPanels => ("workspace-bottom-panels", self.tr("收起", "Collapse")),
            _ => return None,
        };
        let selected = self.plugin_ui.dock_open(slot);
        Some(
            div()
                .id(key)
                .debug_selector(move || key.into())
                .flex()
                .flex_none()
                .min_w_0()
                .overflow_x_scroll()
                .items_center()
                .gap_1()
                .px_2()
                .py_1()
                .border_b_1()
                .border_color(self.palette.line)
                .when(selected, |row| {
                    row.child(
                        self.button((key, 0usize), label)
                            .tab_index(0)
                            .on_click(cx.listener(move |shell, _, window, cx| {
                                shell.plugin_ui.close_dock(slot);
                                shell.focus_composer(window);
                                cx.notify();
                            })),
                    )
                })
                .children(tabs),
        )
    }
    pub(in crate::shell) fn workspace_main(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        body: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) -> AnyElement,
    ) -> AnyElement {
        let top = self.workspace_tabs(UiSlot::CenterTabs, cx);
        let bottom = self.workspace_tabs(UiSlot::BottomPanels, cx);
        let status = self.plugin_group("plugin-workspace-status", UiSlot::StatusItems, cx);
        if top.is_none() && bottom.is_none() && status.is_none() {
            return body(self, window, cx);
        }
        let center = top
            .as_ref()
            .and_then(|_| self.plugin_panel_content(UiSlot::CenterTabs, window, cx));
        let lower = bottom
            .as_ref()
            .and_then(|_| self.plugin_panel_content(UiSlot::BottomPanels, window, cx));
        let height = (f32::from(window.viewport_size().height) * 0.29).min(340.);
        div()
            .id("plugin-workspace")
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .children(top)
            .child(
                div()
                    .id("workspace-primary")
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .overflow_hidden()
                    .child(center.unwrap_or_else(|| body(self, window, cx))),
            )
            .children(bottom)
            .when_some(lower, |area, view| {
                area.child(
                    div()
                        .id("plugin-bottom-body")
                        .flex()
                        .flex_col()
                        .h(px(height))
                        .flex_none()
                        .min_w_0()
                        .overflow_hidden()
                        .child(view),
                )
            })
            .children(status)
            .into_any_element()
    }
    pub(super) fn render_plugin_card(
        &self,
        plugin: &str,
        title: &str,
        template: &str,
        input: Input<'_>,
    ) -> Option<AnyElement> {
        let source = input.message?;
        let body = if template.starts_with("{{table.") || template.starts_with("{{bars.") {
            self.plugin_chart(template, source)?.into_any_element()
        } else {
            self.text(
                card_text(template, source, input.tool.unwrap_or_default())?,
                13.,
                self.palette.text,
            )
            .into_any_element()
        };
        Some(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .min_w_0()
                .p_2()
                .rounded(px(6.))
                .bg(self.palette.subtle)
                .border_l_2()
                .border_color(self.palette.info)
                .child(
                    self.text(format!("{title} · {plugin}"), 12., self.palette.muted)
                        .truncate(),
                )
                .child(body)
                .into_any_element(),
        )
    }
}

// Templates render as native text. No untrusted HTML, code execution or bridge access.
fn card_text(template: &str, source: &str, kind: &str) -> Option<String> {
    let mut output = String::new();
    let mut rest = template;
    let data = if template.contains("{{json.") && source.len() <= 32768 {
        serde_json::from_str::<serde_json::Value>(source).ok()
    } else {
        None
    };
    while let Some((literal, next)) = rest.split_once("{{") {
        let (name, tail) = next.split_once("}}")?;
        output.push_str(literal);
        let text = match name {
            "text" => source,
            "kind" => kind,
            _ => {
                let value = data.as_ref()?.get(name.strip_prefix("json.")?)?;
                if !value.is_string() {
                    if value.is_object() || value.is_array() {
                        return None;
                    }
                    output.push_str(&value.to_string());
                    ""
                } else {
                    value.as_str()?
                }
            }
        };
        output.push_str(&text[..text.floor_char_boundary(2048.min(text.len()))]);
        if output.len() > 4096 {
            return None;
        }
        rest = tail;
    }
    output.push_str(rest);
    (output.len() <= 4096).then_some(output)
}

#[cfg(test)]
mod tests {
    use super::card_text;
    #[test]
    fn card_renderer_substitutes_plain_text_once_and_rejects_missing_fields() {
        assert_eq!(
            card_text("{{kind}} {{json.value}}", r#"{"value":42}"#, "sum").as_deref(),
            Some("sum 42")
        );
        assert_eq!(
            card_text("{{text}}", "{{kind}}", "user").as_deref(),
            Some("{{kind}}")
        );
        assert!(card_text("{{json.missing}}", "{}", "tool").is_none());
    }
}

#[cfg(all(test, feature = "ui-tests"))]
#[gpui::test]
fn workspace_plugin_panels_are_independent_and_retired_with_their_owner(
    cx: &mut gpui::TestAppContext,
) {
    use crate::shell::{desktop_plugins::Store, workbench::Workbench};
    let cx = super::plugin_tabs_fixture(cx, true, true);
    let view = cx.update(|window, cx| {
        Workbench::from_window(window, cx)
            .unwrap()
            .read(cx)
            .active()
    });
    assert!(cx.debug_bounds("workspace-center-tabs").is_some());
    cx.update(|window, cx| {
        view.update(cx, |shell, cx| {
            let before = shell.session;
            let command = shell.plugin_commands(UiSlot::CommandPalette).pop().unwrap();
            shell.run_plugin_command(command, window, cx);
            assert!(shell.plugin_ui.dock_open(UiSlot::CenterTabs));
            let editor = shell
                .resolve_panel_target("workspace-demo".into(), "editor".into())
                .unwrap();
            shell.show_plugin_panel(editor, window, cx);
            assert!(shell.plugin_ui.dock_open(UiSlot::EditorTabs));
            let key = if cfg!(target_os = "macos") {
                "cmd-shift-j"
            } else {
                "ctrl-shift-j"
            };
            let mut event = gpui::KeyDownEvent {
                keystroke: gpui::Keystroke::parse(key).unwrap(),
                is_held: true,
            };
            assert!(!shell.handle_workbench_shortcut(&event, window, cx));
            event.is_held = false;
            assert!(shell.handle_workbench_shortcut(&event, window, cx));
            assert_eq!(before, shell.session);
            let floating = shell
                .resolve_panel_target("workspace-demo".into(), "float".into())
                .unwrap();
            shell.show_plugin_panel(floating, window, cx);
        })
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("workspace-bottom-panels").is_some());
    assert!(cx.debug_bounds("floating-plugin").is_some());
    assert!(cx.debug_bounds("workspace-editor-tabs").is_some());
    cx.update(|_, cx| {
        view.update(cx, |shell, cx| {
            for slot in UiSlot::WORKSPACE {
                assert!(shell.plugin_ui.document(slot).is_some(), "{slot:?}");
            }
            shell.plugin_ui.close_dock(UiSlot::BottomPanels);
            assert!(shell.plugin_ui.document(UiSlot::CenterTabs).is_some());
            shell.desktop_plugins.set_archives(Store::default());
            shell.reconcile_plugin_surfaces();
            cx.notify();
            for slot in UiSlot::WORKSPACE {
                assert!(shell.plugin_ui.document(slot).is_none());
            }
        })
    });
}
