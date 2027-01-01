use super::{Calls, Choose, Panel, Section, Shell};
use gpui::{AnyElement, ClickEvent, Context, Div, SharedString, Stateful, div, prelude::*, px};
use work_plugin_api::UiSlot::*;

const OUTPUT_HEIGHT: f32 = 240.;
const PARAMETER_HEIGHT: f32 = 120.;

impl Section {
    fn title(self, shell: &Shell) -> &'static str {
        match self {
            Self::Terminal => shell.tr("终端", "Terminal"),
            Self::Debug => shell.tr("调试", "Debug"),
            Self::Tests => shell.tr("测试", "Tests"),
        }
    }
    fn empty(self, shell: &Shell) -> &'static str {
        match self {
            Self::Terminal => shell.tr(
                "当前会话没有可查看的终端调用。",
                "No shell calls in this conversation.",
            ),
            Self::Debug => shell.tr(
                "当前会话没有可检查的工具调用。",
                "No tool calls to inspect in this conversation.",
            ),
            Self::Tests => shell.tr(
                "当前会话尚未观察到测试任务。",
                "No test tasks observed in this conversation.",
            ),
        }
    }
}

impl Choose {
    fn id(&self) -> String {
        match self {
            Self::Section(Section::Terminal) => "developer-terminal".into(),
            Self::Section(Section::Debug) => "developer-debug".into(),
            Self::Section(Section::Tests) => "developer-tests".into(),
            Self::Call(i) => format!("developer-call-{i}"),
            Self::Variable(i) => format!("developer-variable-{i}"),
            Self::Line(i) => format!("developer-line-{i}"),
        }
    }
}

impl Panel {
    fn choice(
        &self,
        shell: &Shell,
        cx: &Context<Shell>,
        action: Choose,
        selected: bool,
    ) -> Stateful<Div> {
        let instance = self.instance.clone();
        let id = action.id();
        shell
            .selectable_button(SharedString::from(id.clone()), selected)
            .tab_index(0)
            .debug_selector(move || id.clone())
            .on_click(cx.listener(move |shell, event: &ClickEvent, _, cx| {
                let Some(mut panel) = shell
                    .active_developer_panel()
                    .filter(|panel| panel.instance == instance)
                    .cloned()
                else {
                    return;
                };
                if let Choose::Section(section) = action
                    && !section.available(shell, cx)
                {
                    return;
                }
                panel.choose(&action, event.modifiers().shift, &Calls::new(shell, &panel));
                if let Some(native) = &mut shell.workbench_search.native {
                    native.tools = Some(panel);
                    cx.notify();
                }
            }))
    }

    pub(in crate::shell::workbench) fn render(
        &self,
        shell: &Shell,
        cx: &Context<Shell>,
    ) -> Option<AnyElement> {
        if !self.current(shell) || !self.section.available(shell, cx) {
            return None;
        }
        if let Some(studio) = &self.authoring {
            return Some(studio.render(self, shell, cx));
        }
        let calls = Calls::new(shell, self);
        let palette = shell.palette;
        let outlet = |slot| {
            if !self.applies(slot, &calls) {
                return None;
            }
            shell.plugin_outlet(slot, Some(&self.instance), cx)
        };
        let mut body = div()
            .flex()
            .flex_col()
            .w_full()
            .min_w_0()
            .gap_2()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .children(
                        Section::ALL
                            .into_iter()
                            .filter(|s| s.available(shell, cx))
                            .map(|section| {
                                self.choice(
                                    shell,
                                    cx,
                                    Choose::Section(section),
                                    self.section == section,
                                )
                                .child(shell.text(
                                    section.title(shell),
                                    13.,
                                    palette.text,
                                ))
                            }),
                    )
                    .child(self.authoring_button(shell, cx)),
            )
            .child(shell.text(
                shell.tr(
                    "只读 · 当前会话中已观察到的工具调用",
                    "Read only · Observed calls in this conversation",
                ),
                12.,
                palette.muted,
            ))
            .children(outlet(TerminalToolbarActions))
            .children(outlet(TerminalProfileProviders))
            .children(outlet(TestExplorerProviders));
        if !calls.tabs.is_empty() {
            body = body.child(
                div()
                    .id("developer-calls")
                    .w_full()
                    .flex()
                    .gap_1()
                    .overflow_x_scroll()
                    .children(calls.tabs.iter().enumerate().map(|(i, tool)| {
                        self.choice(shell, cx, Choose::Call(i), calls.selected == Some(i))
                            .gap_1()
                            .child(shell.tool_state_icon(tool.status, false))
                            .child(shell.text(
                                format!("#{}", calls.tabs.len() - i),
                                12.,
                                palette.text,
                            ))
                    })),
            );
        }
        let Some(active) = calls.active() else {
            let message = if calls.tabs.is_empty() {
                self.section.empty(shell)
            } else {
                shell.tr(
                    "所选调用已不可用，请重新选择。",
                    "Selected call unavailable. Select another call.",
                )
            };
            return Some(
                body.child(shell.text(message, 12., palette.muted))
                    .into_any_element(),
            );
        };
        let status = match active.status {
            "running" => shell.tr("运行中", "Running"),
            "completed" => shell.tr("已完成", "Completed"),
            "failed" => shell.tr("失败", "Failed"),
            "cancelled" => shell.tr("已取消", "Cancelled"),
            _ => shell.tr("结果未观察", "Result unavailable"),
        };
        body = body
            .child(shell.text(status, 13., palette.text))
            .children(outlet(TerminalTabActions))
            .children(outlet(TerminalStatusItems))
            .children(outlet(DebugToolbarActions))
            .children(outlet(TestResultActions))
            .children(outlet(TestCoverageItems));
        match self.section {
            Section::Terminal if !calls.lines.is_empty() => {
                body = body
                    .children(outlet(TerminalOutputActions))
                    .child(shell.text(
                        shell.tr(
                            "点击行号选择，按住 Shift 扩选。",
                            "Select a line number. Shift-click to extend.",
                        ),
                        12.,
                        palette.muted,
                    ))
                    .child(self.output(shell, &calls, cx))
                    .when(calls.truncated, |body| {
                        body.child(shell.text(
                            shell.tr(
                                "预览已截断，完整记录见会话。",
                                "Preview truncated. See the conversation for the full record.",
                            ),
                            12.,
                            palette.muted,
                        ))
                    })
                    .children(outlet(TerminalSelectionActions));
            }
            Section::Debug => {
                let label = if calls.parameters.is_empty() {
                    shell.tr("没有可显示的参数名。", "No parameter names available.")
                } else {
                    shell.tr("选择参数名", "Select a parameter name")
                };
                body = body
                    .child(shell.text(label, 12., palette.muted))
                    .child(
                        div()
                            .id("developer-parameters")
                            .flex()
                            .flex_wrap()
                            .gap_1()
                            .max_h(px(PARAMETER_HEIGHT))
                            .overflow_y_scroll()
                            .children(calls.parameters.iter().enumerate().map(|(i, name)| {
                                self.choice(
                                    shell,
                                    cx,
                                    Choose::Variable(i),
                                    self.variable == Some(i),
                                )
                                .max_w_full()
                                .child(shell.text(name.clone(), 12., palette.text).truncate())
                            })),
                    )
                    .children(outlet(DebugVariableActions));
            }
            _ => {}
        }
        Some(body.into_any_element())
    }

    fn output(&self, shell: &Shell, calls: &Calls<'_>, cx: &Context<Shell>) -> Stateful<Div> {
        let palette = shell.palette;
        div()
            .id("developer-output")
            .max_h(px(OUTPUT_HEIGHT))
            .overflow_y_scroll()
            .bg(palette.subtle)
            .rounded_md()
            .children(calls.lines.iter().enumerate().map(|(i, line)| {
                let selected = self
                    .selection
                    .is_some_and(|(a, b)| (a.min(b)..=a.max(b)).contains(&i));
                div()
                    .id(("developer-output-row", i))
                    .flex()
                    .items_start()
                    .gap_1()
                    .min_w_0()
                    .when(selected, |row| row.bg(palette.selected_bg))
                    .child(
                        self.choice(shell, cx, Choose::Line(i), selected)
                            .child(shell.text((i + 1).to_string(), 12., palette.muted)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(crate::shell::rich_text::selectable_plain(line, palette)),
                    )
            }))
    }
}
