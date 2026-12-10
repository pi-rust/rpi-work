use gpui::{Context, Div, FontWeight, div, prelude::*, px};

use super::{SettingsRow, Shell};
use crate::{icons::icon, shell::desktop_tools::Action};

impl Shell {
    fn set_desktop_actions_enabled(
        &mut self,
        actions: impl IntoIterator<Item = &'static str>,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        let disabled = &mut self.preferences.disabled_desktop_actions;
        let previous = disabled.clone();
        for id in actions {
            if enabled {
                disabled.remove(id);
            } else {
                disabled.insert(id.to_owned());
            }
        }
        if *disabled != previous {
            self.save_device_preferences();
            if self.device_preferences_save_failed() {
                self.preferences.disabled_desktop_actions = previous;
            }
        }
        cx.notify();
    }

    fn tool_check(&self, checked: bool) -> Div {
        let palette = self.palette;
        div()
            .size(px(15.0))
            .flex_none()
            .rounded(px(3.0))
            .border_1()
            .border_color(if checked {
                palette.text
            } else {
                palette.strong_line
            })
            .flex()
            .items_center()
            .justify_center()
            .when(checked, |v| {
                v.bg(palette.text).child(icon("check", 12.0, palette.bg))
            })
    }

    pub(super) fn desktop_tool_rows(&self, width: f32, cx: &Context<Self>) -> Vec<SettingsRow> {
        let palette = self.palette;
        let narrow = width < 560.0;
        Action::ALL
            .iter()
            .copied()
            .map(|action| {
                let id = action.id();
                let (zh, en) = action.description();
                let enabled = !self.preferences.disabled_desktop_actions.contains(id);
                let selected = self.settings.selected_desktop_actions.contains(id);
                let check = self
                    .button((gpui::ElementId::from("select-desktop-action"), id), "")
                    .px_0()
                    .w(px(30.0))
                    .tab_index(0)
                    .focus(|button| button.bg(palette.hover))
                    .child(self.tool_check(selected))
                    .on_click(cx.listener(move |shell, _, _, cx| {
                        let selection = &mut shell.settings.selected_desktop_actions;
                        if !selection.remove(id) {
                            selection.insert(id);
                        }
                        cx.notify();
                    }));
                let description = div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .gap_2()
                    .when(narrow, |cell| cell.flex_col().gap_1())
                    .when(!narrow, |cell| cell.items_center())
                    .child(
                        self.text(id, 13.0, palette.text)
                            .font_weight(FontWeight::MEDIUM)
                            .when(!narrow, |name| name.w(px(166.0)).flex_none()),
                    )
                    .child(self.text(self.tr(zh, en), 12.0, palette.muted).min_w_0());
                let row =
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .border_t_1()
                        .border_color(palette.line)
                        .py_2()
                        .child(self.navigation_tooltip(
                            check,
                            format!("{} {id}", self.tr("选择", "Select")),
                        ))
                        .child(description)
                        .child(self.setting_switch(id, enabled).on_click(cx.listener(
                            move |shell, _, _, cx| {
                                shell.set_desktop_actions_enabled([id], !enabled, cx);
                            },
                        )));
                SettingsRow(None, row.into_any_element())
            })
            .collect()
    }

    pub(super) fn desktop_tool_bulk_controls(&self, cx: &Context<Self>) -> Div {
        let palette = self.palette;
        let selected = self.settings.selected_desktop_actions.len();
        let total = Action::ALL.len();
        let all_selected = selected == total;
        let subset = selected > 0 && !all_selected;
        let enabled_count = Action::ALL
            .iter()
            .filter(|action| {
                !self
                    .preferences
                    .disabled_desktop_actions
                    .contains(action.id())
            })
            .count();
        let summary = if selected == 0 {
            format!("{} {enabled_count}/{total}", self.tr("已启用", "Enabled"))
        } else {
            format!("{} {selected}/{total}", self.tr("已选", "Selected"))
        };
        let select = self
            .setting_choice(
                "desktop-actions-select-all",
                if all_selected {
                    self.tr("取消全选", "Deselect all")
                } else {
                    self.tr("全选", "Select all")
                },
                false,
            )
            .on_click(cx.listener(move |shell, _, _, cx| {
                let selection = &mut shell.settings.selected_desktop_actions;
                if all_selected {
                    selection.clear();
                } else {
                    selection.extend(Action::ALL.iter().map(|action| action.id()));
                }
                cx.notify();
            }));
        let global = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(select)
            .child(self.text(summary, 12.0, palette.muted).flex_1())
            .child(self.desktop_tool_batch_button(true, false, cx))
            .child(self.desktop_tool_batch_button(false, false, cx));
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(global)
            .when(subset, |bar| {
                bar.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .child(
                            self.setting_choice(
                                "desktop-actions-clear",
                                self.tr("取消选择", "Clear selection"),
                                false,
                            )
                            .on_click(cx.listener(
                                |shell, _, _, cx| {
                                    shell.settings.selected_desktop_actions.clear();
                                    cx.notify();
                                },
                            )),
                        )
                        .child(div().flex_1())
                        .child(self.desktop_tool_batch_button(true, true, cx))
                        .child(self.desktop_tool_batch_button(false, true, cx)),
                )
            })
    }

    fn desktop_tool_batch_button(
        &self,
        enable: bool,
        selected_only: bool,
        cx: &Context<Self>,
    ) -> gpui::Stateful<Div> {
        let (id, label) = match (selected_only, enable) {
            (true, true) => (
                "desktop-actions-enable-selected",
                self.tr("启用所选", "Enable selected"),
            ),
            (true, false) => (
                "desktop-actions-disable-selected",
                self.tr("停用所选", "Disable selected"),
            ),
            (false, true) => (
                "desktop-actions-enable-all",
                self.tr("全部启用", "Enable all"),
            ),
            (false, false) => (
                "desktop-actions-disable-all",
                self.tr("全部停用", "Disable all"),
            ),
        };
        self.setting_choice(id, label, false)
            .on_click(cx.listener(move |shell, _, _, cx| {
                if selected_only {
                    let selected = shell.settings.selected_desktop_actions.clone();
                    shell.set_desktop_actions_enabled(selected, enable, cx);
                } else {
                    shell.set_desktop_actions_enabled(
                        Action::ALL.iter().map(|action| action.id()),
                        enable,
                        cx,
                    );
                }
            }))
    }
}
