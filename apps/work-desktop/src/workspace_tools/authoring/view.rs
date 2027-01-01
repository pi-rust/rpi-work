use super::{
    Action, Panel, Preview, Shell, Studio, UiSlot,
    catalog::{self, REGIONS},
};
use crate::shell::rich_text::selectable_plain;
use gpui::{AnyElement, ClickEvent, Context, Div, SharedString, Stateful, div, prelude::*, px};
use gpui_component::{Sizable, input::Input};
use work_plugin_api::UiScope;

// Keep a bounded number of focus targets in the narrow developer drawer.
const PAGE_SIZE: usize = 10;
const CODE_HEIGHT: f32 = 260.;

struct Controls<'a> {
    panel: &'a Panel,
    shell: &'a Shell,
    cx: &'a Context<'a, Shell>,
}

impl Controls<'_> {
    fn button(
        &self,
        action: Action,
        id: impl Into<String>,
        label: impl Into<SharedString>,
        selected: bool,
    ) -> Stateful<Div> {
        let instance = self.panel.instance.clone();
        let id = id.into();
        self.shell
            .selectable_button(SharedString::from(id.clone()), selected)
            .tab_index(0)
            .debug_selector(move || crate::frame_probe::selector(id.clone()))
            .child(
                self.shell
                    .text(label, 12., self.shell.palette.text)
                    .truncate(),
            )
            .on_click(self.cx.listener(move |shell, _: &ClickEvent, window, cx| {
                Studio::apply(action, &instance, shell, window, cx);
            }))
    }
}

impl Panel {
    pub(in crate::shell::workbench::tools) fn authoring_button(
        &self,
        shell: &Shell,
        cx: &Context<Shell>,
    ) -> Stateful<Div> {
        Controls {
            panel: self,
            shell,
            cx,
        }
        .button(
            Action::Open,
            "developer-authoring",
            shell.tr("插件开发", "Plugin authoring"),
            false,
        )
    }
}

impl Studio {
    pub(in crate::shell::workbench::tools) fn render(
        &self,
        panel: &Panel,
        shell: &Shell,
        cx: &Context<Shell>,
    ) -> AnyElement {
        let controls = Controls { panel, shell, cx };
        let header = div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_1()
            .child(shell.text(
                shell.tr(
                    "插件开发 · 桌面挂载位置",
                    "Plugin authoring · Desktop slots",
                ),
                14.,
                shell.palette.text,
            ))
            .child(controls.button(
                Action::Exit,
                "author-exit",
                shell.tr("返回调用记录", "Back to calls"),
                false,
            ));
        div()
            .flex()
            .flex_col()
            .min_w_0()
            .gap_2()
            .child(header)
            .child(match &self.preview {
                Some(preview) => preview.render(&controls),
                None => self.directory(&controls),
            })
            .into_any_element()
    }

    fn directory(&self, c: &Controls<'_>) -> Div {
        let shell = c.shell;
        let p = shell.palette;
        let slots = catalog::results(self.region, &self.query.input.read(c.cx).value());
        let pages = slots.len().div_ceil(PAGE_SIZE);
        let page = self.page.min(pages.saturating_sub(1));
        let mut areas = div().flex().flex_wrap().gap_1().child(c.button(
            Action::Region(None),
            "author-all",
            format!("{} {}", shell.tr("全部", "All"), UiSlot::ALL.len()),
            self.region.is_none(),
        ));
        for (i, r) in REGIONS.iter().enumerate() {
            let count = UiSlot::ALL.iter().filter(|&&slot| r.includes(slot)).count();
            areas = areas.child(c.button(
                Action::Region(Some(i)),
                format!("author-area-{}", r.0[0]),
                format!("{} {count}", r.label(shell)),
                self.region == Some(i),
            ));
        }
        let mut pager = div()
            .flex()
            .flex_wrap()
            .gap_1()
            .items_center()
            .child(shell.text(
                format!(
                    "{} {} / {}",
                    shell.tr("匹配位置", "Matches"),
                    slots.len(),
                    UiSlot::ALL.len()
                ),
                12.,
                p.muted,
            ));
        if page > 0 {
            pager = pager.child(c.button(
                Action::Page(page - 1),
                "author-prev",
                shell.tr("上一页", "Previous"),
                false,
            ));
        }
        if pages > 1 {
            pager = pager.child(shell.text(format!("{} / {pages}", page + 1), 12., p.text));
        }
        if page + 1 < pages {
            pager = pager.child(c.button(
                Action::Page(page + 1),
                "author-next",
                shell.tr("下一页", "Next"),
                false,
            ));
        }
        div()
            .flex()
            .flex_col()
            .gap_2()
            .min_w_0()
            .child(
                div()
                    .id("author-query")
                    .debug_selector(|| crate::frame_probe::selector("author-query".into()))
                    .child(Input::new(&self.query.input).cleanable(true).small()),
            )
            .child(areas)
            .child(pager)
            .when(slots.is_empty(), |body| {
                body.child(shell.text(
                    shell.tr(
                        "没有匹配的位置。清除搜索或选择全部区域。",
                        "No matching slots. Clear the search or select All.",
                    ),
                    12.,
                    p.muted,
                ))
            })
            .children(
                slots
                    .into_iter()
                    .skip(page * PAGE_SIZE)
                    .take(PAGE_SIZE)
                    .map(|slot| {
                        let id = slot.wire_name();
                        let region = catalog::region(slot)
                            .map(|i| REGIONS[i].label(shell))
                            .unwrap_or_default();
                        c.button(Action::Select(slot), format!("author-slot-{id}"), id, false)
                            .w_full()
                            .justify_between()
                            .gap_1()
                            .child(shell.text(region, 12., p.muted).truncate())
                    }),
            )
    }
}

impl Preview {
    fn render(&self, c: &Controls<'_>) -> Div {
        let shell = c.shell;
        let p = shell.palette;
        let slot = self.slot;
        let yes_no = |enabled| {
            if enabled {
                shell.tr("支持", "yes")
            } else {
                shell.tr("不支持", "no")
            }
        };
        let mut body = div()
            .flex()
            .flex_col()
            .gap_2()
            .min_w_0()
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .gap_1()
                    .child(c.button(
                        Action::Back,
                        "author-back",
                        shell.tr("位置目录", "Slot directory"),
                        false,
                    ))
                    .child(shell.text(slot.wire_name(), 13., p.text)),
            )
            .child(shell.text(catalog::purpose(shell, slot), 12., p.text))
            .child(shell.text(
                format!(
                    "{} {} · {} {} · {} {}",
                    shell.tr("原生组件", "Components"),
                    yes_no(slot.supports_component()),
                    shell.tr("动态更新", "Live items"),
                    yes_no(slot.supports_live_items()),
                    shell.tr("上下文动作", "Context actions"),
                    yes_no(slot.is_contextual())
                ),
                12.,
                p.muted,
            ))
            .child(shell.text(
                shell.tr(
                    "插件名称 · 修改后自动校验",
                    "Plugin name · Validated as you type",
                ),
                12.,
                p.muted,
            ))
            .child(
                div()
                    .id("author-name")
                    .debug_selector(|| crate::frame_probe::selector("author-name".into()))
                    .child(Input::new(&self.name.input).cleanable(true).small()),
            );
        let Some(draft) = &self.draft else {
            return body.child(shell.text(
                shell.tr(
                    "清单校验失败。请填写名称，最多 120 个 UTF-8 字节。",
                    "Manifest validation failed. Enter a name of up to 120 UTF-8 bytes.",
                ),
                12.,
                p.danger,
            ));
        };
        let scope = match draft.scope {
            UiScope::Device => shell.tr("设备", "Device"),
            UiScope::Project => shell.tr("当前项目", "Project"),
            UiScope::Session => shell.tr("当前会话", "Session"),
            UiScope::SessionMaybe => shell.tr("可选会话", "Optional session"),
        };
        let mode = if draft.opens_panel {
            shell.tr("打开同插件检查器面板", "Opens own inspector panel")
        } else {
            shell.tr("静态内容", "Static content")
        };
        let preview = div()
            .bg(p.subtle)
            .rounded_md()
            .p_2()
            .flex()
            .flex_col()
            .gap_1()
            .min_w_0()
            .child(shell.text(
                format!(
                    "{} · {scope} · {mode}",
                    shell.tr("只读预览", "Read-only preview")
                ),
                12.,
                p.muted,
            ))
            .child(shell.text(draft.title.clone(), 14., p.text).truncate())
            .child(shell.text(
                shell.tr(
                    "无额外权限。预览不会安装、执行或写入文件。",
                    "No extra permissions. Preview never installs, executes or writes files.",
                ),
                12.,
                p.muted,
            ));
        let copy = c.button(
            Action::Copy,
            "author-copy",
            shell.tr("复制 plugin.json", "Copy plugin.json"),
            true,
        );
        let status = if self.copied {
            shell.tr("已复制", "Copied")
        } else {
            shell.tr("校验通过", "Validated")
        };
        let probe_label = if self.probe.is_some() {
            shell.tr("撤销模拟授权", "Revoke simulation")
        } else {
            shell.tr("模拟允许只读查询", "Simulate read access")
        };
        let probe = c.button(
            Action::ToggleProbe,
            "author-probe",
            probe_label,
            self.probe.is_some(),
        );
        body = body
            .child(preview)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .items_center()
                    .child(copy)
                    .child(shell.text(status, 12., p.success)),
            )
            .child(shell.text(
                shell.tr(
                    "手动保存到新目录，发布前更换示例 ID。",
                    "Save in a new folder and replace the sample ID before publishing.",
                ),
                12.,
                p.muted,
            ))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .items_center()
                    .child(probe)
                    .child(shell.text("plugins.slots {}", 12., p.muted)),
            );
        if let Some(result) = &self.probe {
            body = match result {
                Ok(row) => body
                    .child(shell.text(
                        shell.tr(
                            "本机注册表响应节选 · 不更改实际授权",
                            "Local registry excerpt · Actual grants unchanged",
                        ),
                        12.,
                        p.muted,
                    ))
                    .child(
                        div()
                            .id("author-response")
                            .debug_selector(|| {
                                crate::frame_probe::selector("author-response".into())
                            })
                            .child(selectable_plain(row, p)),
                    ),
                Err(()) => body.child(shell.text(
                    shell.tr(
                        "没有可验证的注册记录。",
                        "No verified registration available.",
                    ),
                    12.,
                    p.danger,
                )),
            };
        }
        body.child(
            div()
                .id("author-manifest")
                .max_h(px(CODE_HEIGHT))
                .overflow_y_scroll()
                .bg(p.subtle)
                .rounded_md()
                .p_2()
                .child(selectable_plain(&draft.json, p)),
        )
    }
}
