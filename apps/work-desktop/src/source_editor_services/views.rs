//! Host-owned controls above the input. Provider text can only expand a local preview.
use super::{Document, Shell};
use crate::{
    data::Node,
    icons::icon,
    shell::{navigation::tooltip, settings::Locale},
    theme::Palette,
};
use gpui::{AnyElement, App, Context, Div, SharedString, Window, div, prelude::*, px};
use gpui_component::input::RopeExt;
use std::{ops::Range, rc::Rc};
use work_core::components::editor::{Item, Kind};

#[path = "views/ghost.rs"]
mod ghost;
pub(super) use ghost::Ghost;
#[path = "views/preview.rs"]
mod preview;
#[cfg(test)]
#[path = "views/tests.rs"]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Review,
    Navigate,
}

fn action(kind: Kind) -> Option<Action> {
    use Kind::*;
    match kind {
        Formatting | Completion | InlineCompletion | QuickFix | Rename => Some(Action::Review),
        Definition | References | DocumentSymbol | WorkspaceSymbol | DocumentLink => {
            Some(Action::Navigate)
        }
        Diagnostic | Hover | SemanticToken | InlayHint | CodeLens | Fold | Diff
        | VirtualDocument | FileIcon | Language => None,
    }
}

fn label(item: &Item, locale: Locale) -> &'static str {
    use Kind::*;
    let (zh, en) = match item.kind {
        Formatting => ("格式化", "Format"),
        Completion => ("补全", "Completion"),
        InlineCompletion => ("行内补全", "Inline completion"),
        Hover => ("悬停提示", "Hover"),
        Diagnostic => match item.style.as_deref() {
            Some("error") => ("错误", "Error"),
            Some("warning") => ("警告", "Warning"),
            _ => ("诊断", "Diagnostic"),
        },
        QuickFix => ("快速修复", "Quick fix"),
        Definition => ("定义", "Definition"),
        References => ("引用", "Reference"),
        Rename => ("重命名", "Rename"),
        DocumentSymbol => ("文档符号", "Document symbol"),
        WorkspaceSymbol => ("工作区符号", "Workspace symbol"),
        SemanticToken => ("语义高亮", "Semantic token"),
        InlayHint => ("内嵌提示", "Inlay hint"),
        CodeLens => ("代码透镜", "Code lens"),
        Fold => ("折叠片段", "Fold"),
        DocumentLink => ("文档链接", "Document link"),
        Diff => ("差异预览", "Diff preview"),
        FileIcon => ("文件图标", "File icon"),
        Language => ("语言", "Language"),
        VirtualDocument => ("虚拟文档", "Virtual document"),
    };
    locale.text(zh, en)
}

// Capture one snapshot for all rows. Even an identical title in a later
// connection, document, or plugin installation must not retarget a click.
struct RenderedOffer {
    generation: String,
    plugin: String,
    items: Vec<Item>,
    node: Node,
    input: gpui::EntityId,
    revision: u64,
    cursor: usize,
    selection: Option<Range<usize>>,
    archives: u64,
    navigation: u64,
}

impl RenderedOffer {
    fn current(&self, shell: &Shell, cx: &App) -> bool {
        shell.editor_offer_identity() == Some(self.generation.as_str())
            && shell.project_keyboard_enabled()
            && shell
                .node
                .as_ref()
                .is_some_and(|node| self.node.same_connection(node))
            && self.archives == shell.desktop_plugins.archives.revision
            && self.navigation == shell.navigation_revision
            && shell.plugin_editor().is_some_and(|(doc, _)| {
                doc.input.entity_id() == self.input
                    && doc.edit_revision == self.revision
                    && doc.input.read(cx).cursor() == self.cursor
                    && doc.selection == self.selection
            })
            && shell.current_editor_offer(cx) == Some((self.plugin.as_str(), self.items.as_slice()))
    }
}

pub(super) struct ServiceView {
    pub(super) controls: AnyElement,
    pub(super) ghost: Option<AnyElement>,
}

impl Shell {
    pub(super) fn editor_service_view(&self, cx: &Context<Self>) -> Option<ServiceView> {
        let (plugin, items) = self.current_editor_offer(cx)?;
        if items.is_empty() {
            return None;
        }
        let node = self.node.as_ref().filter(|node| node.is_local())?;
        let (doc, id) = self.plugin_editor()?;
        let offer = Rc::new(RenderedOffer {
            generation: self.editor_offer_identity()?.to_owned(),
            plugin: plugin.to_owned(),
            items: items.to_vec(),
            node: node.clone(),
            input: doc.input.entity_id(),
            revision: doc.edit_revision,
            cursor: doc.input.read(cx).cursor(),
            selection: doc.selection.clone(),
            archives: self.desktop_plugins.archives.revision,
            navigation: self.navigation_revision,
        });
        let keyboard = self.project_keyboard_enabled();
        let writable = doc.saving.is_none() && self.source_writable(&id, cx);
        if writable && let Some(view) = ghost::view(self, doc, &id.path, &offer, cx) {
            return Some(view);
        }
        let p = self.palette;
        let rows = items.iter().enumerate().map(|(index, item)| {
            let appearance = matches!(item.kind, Kind::Language | Kind::FileIcon)
                && item.path.as_ref().is_none_or(|p| p == &id.path);
            let button = if appearance {
                let approved = offer.clone();
                Some(
                    self.selectable_button(("editor-appearance", index), false)
                        .tab_index(0)
                        .tab_stop(keyboard)
                        .debug_selector(move || format!("editor-appearance-{index}"))
                        .child(self.text(self.tr("本页使用", "Use in tab"), 12., p.info))
                        .on_click(cx.listener(move |shell, _, _, cx| {
                            cx.stop_propagation();
                            if approved.current(shell, cx) {
                                shell.use_service_appearance(
                                    &approved.plugin,
                                    &approved.items[index],
                                    cx,
                                );
                            }
                        }))
                        .into_any_element(),
                )
            } else {
                action(item.kind)
                    .filter(|target| *target != Action::Review || writable)
                    .map(|target| {
                        let offer = offer.clone();
                        let caption = match target {
                            Action::Review => self.tr("审核…", "Review…"),
                            Action::Navigate => self.tr("跳转", "Go to"),
                        };
                        self.selectable_button(("editor-service-action", index), false)
                            .debug_selector(move || format!("editor-service-action-{index}"))
                            .tab_index(0)
                            .tab_stop(keyboard)
                            .child(self.text(caption, 12., p.info))
                            .on_click(cx.listener(move |shell, _, window, cx| {
                                cx.stop_propagation();
                                let item = &offer.items[index];
                                if !offer.current(shell, cx)
                                    || !shell.editor_item_current(&offer.plugin, item, cx)
                                {
                                    return;
                                }
                                match target {
                                    Action::Review => {
                                        shell.review_service_edits(&offer.plugin, item, window, cx)
                                    }
                                    Action::Navigate => {
                                        shell.navigate_editor_item(&offer.plugin, item, window, cx)
                                    }
                                }
                            }))
                            .into_any_element()
                    })
            };
            let button =
                if writable && ghost::suffix(item, &id.path, &doc.value, offer.cursor).is_some() {
                    Some(
                        div()
                            .flex()
                            .items_center()
                            .child(ghost::button(self, offer.clone(), index, cx))
                            .children(button)
                            .into_any_element(),
                    )
                } else {
                    button
                };
            let line = source_line(doc, &id.path, item, cx);
            div()
                .id(("editor-service-entry", index))
                .flex_none()
                .min_w_0()
                .child(Suggestion {
                    index,
                    item: item.clone(),
                    source: doc.value.clone(),
                    line,
                    locale: self.preferences.locale,
                    palette: p,
                    keyboard,
                    button,
                })
        });
        let list = div()
            .id(SharedString::from(format!(
                "editor-service-list/{}",
                offer.generation
            )))
            .flex()
            .flex_col()
            .min_w_0()
            .min_h_0()
            .max_h(px(super::super::plugin_slots::SECTION_MAX_HEIGHT))
            .overflow_y_scroll()
            .children(rows);
        let heading = format!("{} · {plugin}", self.tr("插件建议", "Plugin suggestions"));
        Some(ServiceView {
            ghost: None,
            controls: div()
                .id("editor-services")
                .debug_selector(|| "editor-services".into())
                .flex()
                .flex_col()
                .min_h_0()
                .min_w_0()
                .overflow_hidden()
                .bg(p.subtle)
                .border_b_1()
                .border_color(p.line)
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .min_w_0()
                        .pl_2()
                        .child(
                            self.text(heading, 12., p.text)
                                .flex_1()
                                .min_w_0()
                                .truncate(),
                        )
                        .when(self.can_mark(doc, items, cx), |heading| {
                            let snapshot = offer.clone();
                            let marked = self.files.service_marks.is_some();
                            let label = if marked {
                                self.tr("隐藏标记", "Hide marks")
                            } else {
                                self.tr("标记诊断", "Mark issues")
                            };
                            heading.child(
                                self.selectable_button("editor-service-mark", marked)
                                    .debug_selector(|| "editor-service-mark".into())
                                    .tab_index(0)
                                    .tab_stop(keyboard)
                                    .child(self.text(label, 12., p.info))
                                    .on_click(cx.listener(move |shell, _, _, cx| {
                                        cx.stop_propagation();
                                        if marked == shell.files.service_marks.is_some()
                                            && snapshot.current(shell, cx)
                                        {
                                            shell.toggle_marks(cx);
                                        }
                                    })),
                            )
                        })
                        .child(
                            self.selectable_button("editor-service-close", false)
                                .debug_selector(|| "editor-service-close".into())
                                .tab_index(0)
                                .tab_stop(keyboard)
                                .child(self.text(self.tr("关闭", "Dismiss"), 12., p.muted))
                                .on_click(cx.listener(move |shell, _, _, cx| {
                                    cx.stop_propagation();
                                    if offer.current(shell, cx) {
                                        shell.clear_editor_offer(cx);
                                    }
                                })),
                        ),
                )
                .child(list)
                .into_any_element(),
        })
    }
}

fn source_line(doc: &Document, path: &str, item: &Item, cx: &App) -> Option<usize> {
    let span = preview::local_span(item, path)?;
    doc.value.get(span.clone())?;
    let text = doc.input.read(cx).text();
    (span.end <= text.len()).then(|| text.offset_to_point(span.start).row + 1)
}

#[derive(IntoElement)]
struct Suggestion {
    index: usize,
    item: Item,
    source: SharedString,
    line: Option<usize>,
    locale: Locale,
    palette: Palette,
    keyboard: bool,
    button: Option<AnyElement>,
}

impl RenderOnce for Suggestion {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let index = self.index;
        let p = self.palette;
        let item = &self.item;
        let expanded = window.use_keyed_state(("editor-disclosure", index), cx, |_, _| {
            matches!(
                item.kind,
                Kind::Diagnostic | Kind::SemanticToken | Kind::InlayHint
            )
        });
        let open = *expanded.read(cx);
        let tint = preview::accent(item, p);
        let category = label(item, self.locale);
        let location = self.line.map_or_else(
            || match item.path.as_deref() {
                Some(path) => format!("{category} · {path}"),
                None => category.to_owned(),
            },
            |line| format!("{category} · L{line}"),
        );
        let summary = div()
            .id(("editor-service-toggle", index))
            .debug_selector(move || format!("editor-service-toggle-{index}"))
            .flex()
            .flex_1()
            .items_center()
            .min_w_0()
            .py_1()
            .gap_1()
            .cursor_pointer()
            .tab_index(0)
            .tab_stop(self.keyboard)
            .border_1()
            .border_color(gpui::transparent_black())
            .focus(|style| style.border_color(p.focus))
            .hover(|style| style.bg(p.hover))
            .child(
                icon(
                    if open {
                        "chevron-down"
                    } else {
                        "chevron-right"
                    },
                    14.,
                    p.muted,
                )
                .flex_none(),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .flex_1()
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(tint)
                            .truncate()
                            .child(location),
                    )
                    .child(
                        div()
                            .text_color(p.text)
                            .truncate()
                            .child(item.title.clone()),
                    ),
            )
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                expanded.update(cx, |open, cx| {
                    *open = !*open;
                    cx.notify();
                });
            });
        let summary = if item.kind == Kind::Hover {
            // A long multiline description belongs in the scrollable details.
            let detail = item
                .detail
                .as_deref()
                .and_then(|s| s.lines().next())
                .unwrap_or(&item.title);
            const TOOLTIP_CHARS: usize = 160;
            let detail: String = detail.chars().take(TOOLTIP_CHARS).collect();
            tooltip(summary, format!("{category} · {detail}"), p)
        } else if let Some(path) = &item.path {
            tooltip(summary, format!("{category} · {path}"), p)
        } else {
            summary
        };
        let body =
            open.then(|| preview::body(item, &self.source, self.line.is_some(), p, index, cx));
        div()
            .flex()
            .flex_col()
            .min_w_0()
            .text_size(px(12.))
            .text_color(p.text)
            .border_l_2()
            .border_color(tint)
            .child(
                div()
                    .flex()
                    .items_center()
                    .min_w_0()
                    .child(summary)
                    .children(self.button),
            )
            .children(body)
    }
}
