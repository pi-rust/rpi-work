//! Appearance settings for custom font fallback chains.

use gpui::{
    Context, Div, Entity, FocusHandle, Focusable, FontWeight, Subscription, Window, div,
    prelude::*, px,
};
use gpui_component::input::{Input, InputEvent, InputState};
use work_viewmodel::theme::theme_contract::FontFamily;

use super::{Shell, theme};

#[derive(Default)]
pub(super) struct Controls {
    modal: Option<Modal>,
}

struct Modal {
    focus: FocusHandle,
    body: Entity<InputState>,
    heading: Entity<InputState>,
    code: Entity<InputState>,
    error: Option<String>,
    _events: Vec<Subscription>,
}

impl Controls {
    pub(super) fn is_open(&self) -> bool {
        self.modal.is_some()
    }

    pub(super) fn modal_focus(&self) -> Option<&FocusHandle> {
        self.modal.as_ref().map(|modal| &modal.focus)
    }

    pub(super) fn close(&mut self) {
        self.modal = None;
    }
}

impl Shell {
    pub(super) fn open_typography_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings.typography.is_open() {
            return;
        }
        let design = self.preferences.theme_definition().effective_design();
        let body_placeholder = self.tr(
            "例如 Inter, Noto Sans SC, sans-serif",
            "e.g. Inter, Noto Sans SC, sans-serif",
        );
        let heading_placeholder = self.tr(
            "例如 Inter, Noto Sans SC, sans-serif",
            "e.g. Inter, Noto Sans SC, sans-serif",
        );
        let code_placeholder = self.tr(
            "例如 JetBrains Mono, Consolas, monospace",
            "e.g. JetBrains Mono, Consolas, monospace",
        );
        let body = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(body_placeholder)
                .default_value(editable_stack(&design.typography.body_font))
        });
        let heading = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(heading_placeholder)
                .default_value(editable_stack(&design.typography.heading_font))
        });
        let code = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(code_placeholder)
                .default_value(editable_stack(&design.typography.code_font))
        });
        let focus = cx.focus_handle();
        let events = vec![
            cx.subscribe_in(&body, window, |shell, _, event, _, cx| {
                shell.font_input_changed(event, cx);
            }),
            cx.subscribe_in(&heading, window, |shell, _, event, _, cx| {
                shell.font_input_changed(event, cx);
            }),
            cx.subscribe_in(&code, window, |shell, _, event, _, cx| {
                shell.font_input_changed(event, cx);
            }),
        ];
        body.focus_handle(cx).focus(window);
        self.settings.typography.modal = Some(Modal {
            focus,
            body,
            heading,
            code,
            error: None,
            _events: events,
        });
        cx.notify();
    }

    fn font_input_changed(&mut self, event: &InputEvent, cx: &mut Context<Self>) {
        if matches!(event, InputEvent::Change) {
            if let Some(modal) = &mut self.settings.typography.modal {
                modal.error = None;
            }
            cx.notify();
        }
    }

    pub(super) fn close_typography_modal(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.settings.typography.is_open() {
            return false;
        }
        self.settings.typography.close();
        self.focus_settings_title(window);
        cx.notify();
        true
    }

    pub(super) fn save_typography(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(modal) = self.settings.typography.modal.as_ref() else {
            return;
        };
        let body_text = modal.body.read(cx).value().trim().to_owned();
        let heading_text = modal.heading.read(cx).value().trim().to_owned();
        let code_text = modal.code.read(cx).value().trim().to_owned();
        let Some(body) = FontFamily::custom(&body_text) else {
            self.settings
                .typography
                .modal
                .as_mut()
                .expect("font modal")
                .error = Some(
                self.tr(
                    "正文字体回退链不合法。请填写本机字体名，并用逗号分隔回退字体。",
                    "The body font chain is invalid. Use local font names separated by commas.",
                )
                .to_owned(),
            );
            cx.notify();
            return;
        };
        let Some(heading) = FontFamily::custom(&heading_text) else {
            self.settings
                .typography
                .modal
                .as_mut()
                .expect("font modal")
                .error = Some(
                self.tr(
                    "标题字体回退链不合法。",
                    "The heading font chain is invalid.",
                )
                .to_owned(),
            );
            cx.notify();
            return;
        };
        let Some(code) = FontFamily::custom(&code_text) else {
            self.settings
                .typography
                .modal
                .as_mut()
                .expect("font modal")
                .error = Some(
                self.tr("代码字体回退链不合法。", "The code font chain is invalid.")
                    .to_owned(),
            );
            cx.notify();
            return;
        };

        let previous_theme = self.preferences.theme.clone();
        let previous_custom = self.preferences.custom_themes.clone();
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
            self.settings
                .typography
                .modal
                .as_mut()
                .expect("font modal")
                .error = Some(error);
            cx.notify();
            return;
        }
        self.preferences.theme = id;
        self.save_device_preferences();
        if self.device_preferences_save_failed() {
            self.preferences.theme = previous_theme;
            self.preferences.custom_themes = previous_custom;
            self.settings
                .typography
                .modal
                .as_mut()
                .expect("font modal")
                .error = Some(
                self.tr("字体设置保存失败。", "Could not save the font settings.")
                    .to_owned(),
            );
            cx.notify();
            return;
        }
        self.apply_appearance(window.appearance(), true);
        self.settings.typography.close();
        self.focus_settings_title(window);
        cx.notify();
    }

    pub(super) fn typography_controls(&self, cx: &Context<Self>) -> Div {
        let design = self.preferences.theme_definition().effective_design();
        let font_label = |family: &FontFamily| match family {
            FontFamily::System => self.tr("系统", "System").to_owned(),
            FontFamily::Humanist => "Inter".to_owned(),
            FontFamily::Code => self.tr("等宽", "Monospace").to_owned(),
            FontFamily::Serif => self.tr("衬线", "Serif").to_owned(),
            FontFamily::Custom(value) => value
                .split(',')
                .next()
                .unwrap_or(value)
                .trim()
                .trim_matches('"')
                .to_owned(),
        };
        let summary = format!(
            "{} {} · {} {} · {} {}",
            self.tr("正文", "Body"),
            font_label(&design.typography.body_font),
            self.tr("标题", "Heading"),
            font_label(&design.typography.heading_font),
            self.tr("代码", "Code"),
            font_label(&design.typography.code_font),
        );
        div()
            .flex()
            .flex_col()
            .items_start()
            .gap_2()
            .min_w_0()
            .child(
                self.text(summary, 12.0, self.palette.muted)
                    .min_w_0()
                    .truncate(),
            )
            .child(
                self.setting_choice(
                    "settings-custom-typography",
                    self.tr("编辑字体…", "Edit Fonts…"),
                    false,
                )
                .on_click(cx.listener(|shell, _, window, cx| {
                    shell.open_typography_editor(window, cx);
                })),
            )
    }

    pub(super) fn typography_modal(&self, viewport: (f32, f32), cx: &Context<Self>) -> Option<Div> {
        let modal = self.settings.typography.modal.as_ref()?;
        let palette = self.palette;
        let body_font = preview_font(&modal.body, cx);
        let heading_font = preview_font(&modal.heading, cx);
        let code_font = preview_font(&modal.code, cx);
        let field = |label: &'static str, hint: &'static str, input: &Entity<InputState>| {
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    self.text(label, 13.0, palette.text)
                        .font_weight(FontWeight::MEDIUM),
                )
                .child(Input::new(input))
                .child(self.text(hint, 11.0, palette.muted))
        };
        let body = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(self.text(
                self.tr(
                    "用逗号分隔本机字体名，后面的字体作为中文或缺失字形回退。字体需已安装在本机。",
                    "Separate local font names with commas. Later fonts fill Chinese or missing glyphs, and must be installed locally.",
                ),
                13.0,
                palette.muted,
            ))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .p_3()
                    .rounded(px(10.0))
                    .border_1()
                    .border_color(palette.line)
                    .bg(palette.subtle)
                    .child(
                        self.text(
                            self.tr("标题预览 · WorkrPi", "Heading Preview · WorkrPi"),
                            18.0,
                            palette.text,
                        )
                        .font(heading_font)
                        .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(
                        self.text(
                            self.tr(
                                "正文预览：中英文混排 Aa 123。",
                                "Body preview: The quick brown fox 中文混排 Aa 123.",
                            ),
                            13.0,
                            palette.text,
                        )
                        .font(body_font),
                    )
                    .child(
                        div()
                            .px_2()
                            .py_2()
                            .rounded(px(6.0))
                            .bg(palette.bg)
                            .child(
                                self.text(
                                    "fn main() { println!(\"WorkrPi\"); }",
                                    12.0,
                                    palette.text,
                                )
                                .font(code_font),
                            ),
                    ),
            )
            .child(field(
                self.tr("正文", "Body"),
                self.tr(
                    "例如 Inter, Noto Sans SC, PingFang SC, Microsoft YaHei, sans-serif",
                    "e.g. Inter, Noto Sans SC, PingFang SC, Microsoft YaHei, sans-serif",
                ),
                &modal.body,
            ))
            .child(field(
                self.tr("标题", "Heading"),
                self.tr(
                    "例如 Inter, Noto Sans SC, Microsoft YaHei, sans-serif",
                    "e.g. Inter, Noto Sans SC, Microsoft YaHei, sans-serif",
                ),
                &modal.heading,
            ))
            .child(field(
                self.tr("代码", "Code"),
                self.tr(
                    "例如 JetBrains Mono, Cascadia Code, Consolas, monospace",
                    "e.g. JetBrains Mono, Cascadia Code, Consolas, monospace",
                ),
                &modal.code,
            ))
            .when_some(modal.error.as_ref(), |panel, error| {
                panel.child(self.text(error.clone(), 12.0, palette.danger))
            })
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .pt_2()
                    .child(
                        self.dialog_button(
                            "typography-cancel",
                            self.tr("取消", "Cancel"),
                            true,
                            false,
                        )
                        .tab_index(0)
                        .on_click(cx.listener(|shell, _, window, cx| {
                            shell.close_typography_modal(window, cx);
                        })),
                    )
                    .child(
                        self.dialog_button(
                            "typography-save",
                            self.tr("保存字体", "Save Fonts"),
                            true,
                            true,
                        )
                        .tab_index(0)
                        .on_click(cx.listener(|shell, _, window, cx| {
                            shell.save_typography(window, cx);
                        })),
                    ),
            );
        Some(self.settings_modal(
            (
                "custom-typography-modal",
                self.tr("自定义字体", "Custom Fonts"),
            ),
            &modal.focus,
            viewport,
            body,
            Self::close_typography_modal,
            cx,
        ))
    }
}

fn editable_stack(family: &FontFamily) -> String {
    match family {
        FontFamily::System => r#"system-ui, "PingFang SC", "Microsoft YaHei", sans-serif"#.into(),
        FontFamily::Humanist => {
            r#""Inter", system-ui, "PingFang SC", "Microsoft YaHei", sans-serif"#.into()
        }
        FontFamily::Code => r#""Cascadia Code", Menlo, Consolas, monospace"#.into(),
        FontFamily::Serif => r#"Georgia, "Noto Serif SC", "Songti SC", serif"#.into(),
        FontFamily::Custom(value) => value.clone(),
    }
}

fn preview_font(input: &Entity<InputState>, cx: &Context<Shell>) -> gpui::Font {
    FontFamily::custom(input.read(cx).value().trim()).map_or_else(
        || gpui::font(".SystemUIFont"),
        |family| theme::gpui_font(&family),
    )
}
