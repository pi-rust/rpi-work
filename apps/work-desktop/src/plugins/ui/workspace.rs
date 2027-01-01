//! Extra panel surfaces share the same archive, binding, grant and navigation checks.
use super::{
    AnyElement, Context, Contribution, Div, Input, Shell, State, Surface, UiSlot, Window, div, px,
};
use gpui::prelude::*;

#[derive(Clone)]
pub(in crate::shell) struct PluginCommand {
    pub title: String,
    pub detail: String,
    pub category: Option<String>,
    pub icon: Option<super::UiIcon>,
    pub(super) surface: Surface,
    pub(super) slot: UiSlot,
    pub(super) revision: (u64, u64),
    pub(super) context: Option<super::actions::ContextAction>,
    pub(super) publisher: Option<std::sync::Weak<()>>,
}
impl PluginCommand {
    pub(in crate::shell) fn glyph(&self) -> &'static str {
        self.icon.map_or("blocks", super::action_icon_path)
    }
}
// Only combine the two existing workspace surfaces. Both retain their original
// slot, capability set and node binding regardless of visual placement.
const MIN_PANE_WIDTH: f32 = 320.;
const LOWER_SHARE: f32 = 0.29;
const MAX_LOWER_HEIGHT: f32 = 340.;
#[derive(Clone, Copy, Default, Eq, PartialEq)]
pub(super) enum DockLayout {
    #[default]
    Stacked,
    Columns,
    Merged(UiSlot),
}

impl State {
    pub(in crate::shell) fn close_dock(&mut self, slot: UiSlot) {
        if matches!(slot, UiSlot::CenterTabs | UiSlot::BottomPanels) {
            self.dock_layout = DockLayout::Stacked;
        }
        self.docks.remove(&slot);
        self.documents.remove(&slot);
    }
    pub(super) fn select_dock(&mut self, slot: UiSlot) {
        if matches!(self.dock_layout, DockLayout::Merged(_))
            && matches!(slot, UiSlot::CenterTabs | UiSlot::BottomPanels)
        {
            self.dock_layout = DockLayout::Merged(slot);
            // Remove the previous navigation token immediately, before the next frame.
            let hidden = if slot == UiSlot::CenterTabs {
                UiSlot::BottomPanels
            } else {
                UiSlot::CenterTabs
            };
            self.documents.remove(&hidden);
        }
    }
    pub(in crate::shell) fn dock_displayed(&self, slot: UiSlot) -> bool {
        match self.dock_layout {
            DockLayout::Merged(current)
                if matches!(slot, UiSlot::CenterTabs | UiSlot::BottomPanels) =>
            {
                current == slot
            }
            _ => true,
        }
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
        match &command.publisher {
            Some(publisher) => self.search_publisher_current(&command.surface, publisher),
            None => {
                command.slot != UiSlot::SearchProviders
                    || self
                        .live_presentation(&command.surface.key, &command.surface.binding)
                        .is_none()
            }
        }
    }
    pub(in crate::shell) fn plugin_commands(&self, slot: UiSlot) -> Vec<PluginCommand> {
        self.desktop_plugins
            .entries(slot)
            .filter_map(|entry| {
                let Contribution::Ui {
                    id,
                    title,
                    scope,
                    text,
                    ..
                } = entry.view
                else {
                    return None;
                };
                let surface = Surface {
                    key: entry.key(),
                    binding: self.plugin_binding(*scope)?,
                };
                let detail = if slot == UiSlot::CommandShortcuts {
                    let key = self
                        .desktop_plugins
                        .preferences
                        .shortcut(&self.desktop_plugins.archives, entry.plugin, id)
                        .unwrap_or(title);
                    format!("{} · {key}", entry.plugin)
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
                    category: None,
                    icon: None,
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
                .is_some_and(|entry| matches!(entry.view,Contribution::Ui{id,title,..} if self.desktop_plugins.preferences.shortcut(&self.desktop_plugins.archives,entry.plugin,id).unwrap_or(title)==key))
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
    fn pair_controls(&self, wide: bool, cx: &Context<Self>) -> Option<Div> {
        let center = self.plugin_ui.docks.get(&UiSlot::CenterTabs)?;
        let lower = self.plugin_ui.docks.get(&UiSlot::BottomPanels)?;
        let current = self.plugin_ui.dock_layout;
        let revision = (
            self.desktop_plugins.archives.revision,
            self.navigation_revision,
        );
        let buttons = [
            (
                "dock-merge",
                self.tr("合并标签", "Merge tabs"),
                DockLayout::Merged(UiSlot::CenterTabs),
            ),
            (
                "dock-side",
                self.tr("左右分栏", "Side by side"),
                DockLayout::Columns,
            ),
            (
                "dock-stack",
                self.tr("上下停靠", "Stack"),
                DockLayout::Stacked,
            ),
        ];
        let mut controls = div().flex().flex_none().gap_1();
        for (id, label, layout) in buttons {
            if std::mem::discriminant(&layout) == std::mem::discriminant(&current)
                || (layout == DockLayout::Columns && !wide)
            {
                continue;
            }
            let (center, lower) = (center.clone(), lower.clone());
            controls = controls.child(
                self.button(id, label)
                    .debug_selector(move || id.into())
                    .tab_index(0)
                    .on_click(cx.listener(move |shell, _, _, cx| {
                        if (
                            shell.desktop_plugins.archives.revision,
                            shell.navigation_revision,
                        ) != revision
                            || shell.plugin_ui.dock_layout != current
                            || shell.plugin_ui.docks.get(&UiSlot::CenterTabs) != Some(&center)
                            || shell.plugin_ui.docks.get(&UiSlot::BottomPanels) != Some(&lower)
                            || shell.plugin_surface(&center, UiSlot::CenterTabs).is_none()
                            || shell.plugin_surface(&lower, UiSlot::BottomPanels).is_none()
                        {
                            return;
                        }
                        shell.plugin_ui.dock_layout = layout;
                        if let DockLayout::Merged(slot) = layout {
                            shell.plugin_ui.select_dock(slot);
                        }
                        cx.notify();
                    })),
            );
        }
        Some(controls)
    }

    pub(in crate::shell) fn workspace_main(
        &mut self,
        width: f32,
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
        let wide = width >= 2. * MIN_PANE_WIDTH;
        let pair = if top.is_some() && bottom.is_some() {
            self.pair_controls(wide, cx)
        } else {
            None
        };
        let layout = if pair.is_some() {
            self.plugin_ui.dock_layout
        } else {
            DockLayout::Stacked
        };
        let center = top
            .as_ref()
            .filter(|_| self.plugin_ui.dock_displayed(UiSlot::CenterTabs))
            .and_then(|_| self.plugin_panel_content(UiSlot::CenterTabs, window, cx));
        let lower = bottom
            .as_ref()
            .filter(|_| self.plugin_ui.dock_displayed(UiSlot::BottomPanels))
            .and_then(|_| self.plugin_panel_content(UiSlot::BottomPanels, window, cx));
        let pane = || {
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .overflow_hidden()
        };
        let primary = |view| {
            div()
                .id("workspace-primary")
                .flex()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .overflow_hidden()
                .child(view)
        };
        let area = pane().id("plugin-workspace");
        let top = top.map(|row| row.children(pair));
        let area = match layout {
            DockLayout::Columns if wide => area.child(
                div()
                    .id("dock-columns")
                    .debug_selector(|| "dock-columns".into())
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .child(pane().children(top).children(center))
                    .child(
                        pane()
                            .border_l_1()
                            .border_color(self.palette.line)
                            .children(bottom)
                            .children(lower),
                    ),
            ),
            DockLayout::Merged(_) => area
                .child(
                    div()
                        .id("dock-merged")
                        .debug_selector(|| "dock-merged".into())
                        .flex()
                        .flex_none()
                        .min_w_0()
                        .children(top.map(|v| v.flex_1()))
                        .children(bottom.map(|v| v.flex_1())),
                )
                .child(primary(
                    center.or(lower).unwrap_or_else(|| body(self, window, cx)),
                )),
            _ => {
                let height =
                    (f32::from(window.viewport_size().height) * LOWER_SHARE).min(MAX_LOWER_HEIGHT);
                area.children(top)
                    .child(primary(center.unwrap_or_else(|| body(self, window, cx))))
                    .children(bottom)
                    .when_some(lower, |area, view| {
                        area.child(
                            div()
                                .id("plugin-bottom-body")
                                .debug_selector(|| "dock-stacked".into())
                                .flex()
                                .flex_col()
                                .h(px(height))
                                .flex_none()
                                .min_w_0()
                                .overflow_hidden()
                                .child(view),
                        )
                    })
            }
        };
        area.children(status).into_any_element()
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

#[cfg(all(test, feature = "ui-tests"))]
#[gpui::test]
fn dock_pair_merges_retires_hidden_ports_and_splits_without_rebinding(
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
    cx.simulate_resize(gpui::size(px(2100.), px(1000.)));
    let click = |id: &'static str, cx: &mut gpui::VisualTestContext| {
        let button = cx.debug_bounds(id).expect(id);
        cx.simulate_click(button.center(), Default::default());
        cx.run_until_parked();
    };
    assert!(cx.debug_bounds("dock-merge").is_none());
    click("plugin/workspace-demo/center/", cx);
    assert!(cx.debug_bounds("dock-merge").is_none());
    click("plugin/workspace-demo/dock-status/", cx);
    let token = |slot, cx: &mut gpui::VisualTestContext| {
        cx.update(|_, cx| {
            view.read(cx)
                .plugin_ui
                .document(slot)
                .unwrap()
                .request
                .clone()
        })
    };
    let center = token(UiSlot::CenterTabs, cx);
    let lower = token(UiSlot::BottomPanels, cx);
    click("dock-merge", cx);
    cx.update(|window, cx| {
        let shell = view.read(cx);
        assert!(!shell.live_inspector(&lower, window));
        assert!(shell.plugin_ui.document(UiSlot::BottomPanels).is_none());
        assert!(shell.plugin_ui.document_for(&center).is_some());
    });
    click("plugin/workspace-demo/bottom/", cx);
    cx.update(|window, cx| {
        let shell = view.read(cx);
        assert!(!shell.live_inspector(&center, window));
        assert!(shell.plugin_ui.document(UiSlot::CenterTabs).is_none());
    });
    let new_lower = token(UiSlot::BottomPanels, cx);
    assert!(!std::sync::Arc::ptr_eq(&new_lower, &lower));
    click("dock-side", cx);
    assert!(cx.debug_bounds("dock-columns").is_some());
    assert!(std::sync::Arc::ptr_eq(
        &new_lower,
        &token(UiSlot::BottomPanels, cx)
    ));
    assert!(!std::sync::Arc::ptr_eq(
        &center,
        &token(UiSlot::CenterTabs, cx)
    ));
    cx.simulate_resize(gpui::size(px(530.), px(800.)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("dock-stacked").is_some());
    cx.simulate_resize(gpui::size(px(2100.), px(1000.)));
    cx.run_until_parked();
    click("dock-stack", cx);
    assert!(cx.debug_bounds("dock-stacked").is_some());
    let stale = cx.debug_bounds("dock-merge").unwrap();
    cx.update(|_, cx| {
        view.update(cx, |shell, cx| {
            shell.desktop_plugins.set_archives(Store::default());
            shell.reconcile_plugin_surfaces();
            cx.notify();
        })
    });
    cx.run_until_parked();
    cx.simulate_click(stale.center(), Default::default());
    cx.run_until_parked();
    cx.update(|_, cx| {
        let shell = view.read(cx);
        assert!(!shell.plugin_ui.dock_open(UiSlot::CenterTabs));
        assert!(!shell.plugin_ui.dock_open(UiSlot::BottomPanels));
    });
}
