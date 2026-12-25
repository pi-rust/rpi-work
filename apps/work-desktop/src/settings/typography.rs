//! Visual controls for custom theme font fallback chains.

use gpui::{Context, Div, Entity, Focusable, Window, div, prelude::*, px};
use gpui_component::input::{Input, InputState};
use work_viewmodel::theme::theme_contract::FontFamily;

use super::{SaveStatus, Shell, theme};

#[derive(Default)]
pub(super) struct Controls {
    body: Option<Entity<InputState>>,
    heading: Option<Entity<InputState>>,
    code: Option<Entity<InputState>>,
    error: Option<String>,
}

impl Controls {
    pub(super) fn close(&mut self) {
        *self = Self::default();
    }
}

impl Shell {
    pub(super) fn open_typography_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let theme = self.preferences.theme_definition();
        let design = theme.effective_design();
        let body = cx.new(|cx| {
            InputState::new(window, cx).default_value(design.typography.body_font.stack())
        });
        let heading = cx.new(|cx| {
            InputState::new(window, cx).default_value(design.typography.heading_font.stack())
        });
        let code = cx.new(|cx| {
            InputState::new(window, cx).default_value(design.typography.code_font.stack())
        });
        self.settings.typography = Controls {
            body: Some(body.clone()),
            heading: Some(heading),
            code: Some(code),
            error: None,
        };
        body.focus_handle(cx).focus(window);
        cx.notify();
    }

    pub(super) fn save_typography(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(body) = self
            .settings
            .typography
            .body
            .as_ref()
            .map(|input| input.read(cx).value().to_string())
        else {
            return;
        };
        let Some(heading) = self
            .settings
            .typography
            .heading
            .as_ref()
            .map(|input| input.read(cx).value().to_string())
        else {
            return;
        };
        let Some(code) = self
            .settings
            .typography
            .code
            .as_ref()
            .map(|input| input.read(cx).value().to_string())
        else {
            return;
        };
        let Some(body) = FontFamily::custom(body.trim()) else {
            self.settings.typography.error = Some(
                self.tr(
                    "正文字体回退链不合法。请填写本机字体名，并用逗号分隔回退字体。",
                    "The body font chain is invalid. Use local font names separated by commas.",
                )
                .into(),
            );
            cx.notify();
            return;
        };
        let Some(heading) = FontFamily::custom(heading.trim()) else {
            self.settings.typography.error = Some(
                self.tr(
                    "标题字体回退链不合法。",
                    "The heading font chain is invalid.",
                )
                .into(),
            );
            cx.notify();
            return;
        };
        let Some(code) = FontFamily::custom(code.trim()) else {
            self.settings.typography.error = Some(
                self.tr("代码字体回退链不合法。", "The code font chain is invalid.")
                    .into(),
            );
            cx.notify();
            return;
        };

        let current = self.preferences.theme_definition().clone();
        let mut updated = current.clone();
        let existing_custom = theme::preset(&current.id).is_none();
        if !existing_custom {
            let base = format!("{}-fonts", current.id);
            let mut id = base.clone();
            let mut suffix = 2;
            while theme::preset(&id).is_some() || self.preferences.custom_themes.get(&id).is_some()
            {
                id = format!("{base}-{suffix}");
                suffix += 1;
            }
            updated.id = id;
            updated.name = format!(
                "{} · {}",
                current.name,
                self.tr("自定义字体", "Custom Fonts")
            );
            updated.description = self
                .tr(
                    "基于内置主题调整字体回退链。",
                    "Built-in theme with a custom font fallback chain.",
                )
                .into();
        }
        let mut design = updated.effective_design();
        design.typography.body_font = body;
        design.typography.heading_font = heading;
        design.typography.code_font = code;
        updated.design = Some(design);
        let id = updated.id.clone();
        let result = if existing_custom {
            self.preferences.custom_themes.replace(updated)
        } else {
            self.preferences.custom_themes.insert(updated)
        };
        if let Err(error) = result {
            self.settings.typography.error = Some(error);
            cx.notify();
            return;
        }
        self.preferences.theme = id;
        self.save_preferences(window, cx);
        if matches!(self.settings.save_status, SaveStatus::Failed) {
            self.settings.typography.error = Some(
                self.tr("字体设置保存失败。", "Could not save the font settings.")
                    .into(),
            );
        } else {
            self.settings.typography.close();
        }
        cx.notify();
    }

    pub(super) fn typography_controls(&self, cx: &Context<Self>) -> Div {
        let palette = self.palette;
        let controls = &self.settings.typography;
        let Some(body) = controls.body.as_ref() else {
            return div().child(
                self.setting_choice(
                    "settings-custom-typography",
                    self.tr("自定义字体", "Customize Fonts"),
                    false,
                )
                .on_click(cx.listener(|shell, _, window, cx| {
                    shell.open_typography_editor(window, cx);
                })),
            );
        };
        let heading = controls.heading.as_ref().expect("heading input");
        let code = controls.code.as_ref().expect("code input");
        div()
            .flex()
            .flex_col()
            .gap_2()
            .p_2()
            .bg(palette.subtle)
            .rounded(px(8.))
            .child(self.text(
                self.tr("自定义字体回退链", "Custom Font Fallback Chains"),
                12.,
                palette.text,
            ))
            .child(font_input_row(self, self.tr("正文", "Body"), body))
            .child(font_input_row(self, self.tr("标题", "Heading"), heading))
            .child(font_input_row(self, self.tr("代码", "Code"), code))
            .when_some(controls.error.as_ref(), |panel, error| {
                panel.child(self.text(error.clone(), 11., palette.danger))
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        self.setting_choice(
                            "settings-custom-typography-save",
                            self.tr("保存字体", "Save Fonts"),
                            false,
                        )
                        .on_click(cx.listener(|shell, _, window, cx| {
                            shell.save_typography(window, cx);
                        })),
                    )
                    .child(
                        self.setting_choice(
                            "settings-custom-typography-cancel",
                            self.tr("取消", "Cancel"),
                            false,
                        )
                        .on_click(cx.listener(|shell, _, _, cx| {
                            shell.settings.typography.close();
                            cx.notify();
                        })),
                    ),
            )
    }
}

fn font_input_row(
    shell: &Shell,
    label: impl Into<gpui::SharedString>,
    input: &Entity<InputState>,
) -> Div {
    div()
        .flex()
        .items_center()
        .gap_2()
        .child(shell.text(label, 11., shell.palette.muted).w(px(64.)))
        .child(div().flex_1().child(Input::new(input)))
}
