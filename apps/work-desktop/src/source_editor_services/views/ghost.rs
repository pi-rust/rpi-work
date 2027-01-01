//! gpui-component 0.5.1 keeps the input's scroll offset private and its IME
//! bounds omit that offset. Render real rows in the editor slot only on request.
use super::{Document, Item, Kind, RenderedOffer, ServiceView, Shell};
use gpui::{
    Context, Focusable, Pixels, ScrollHandle, ScrollStrategy, UniformListScrollHandle, div, point,
    prelude::*, px, uniform_list,
};
use gpui_component::input::RopeExt;
use std::rc::Rc;

const ROW_HEIGHT: f32 = 21.;
const GUTTER_WIDTH: f32 = 60.;

// Keep no provider text here. Each frame must recover it from the live offer.
pub(in crate::shell::project_files::source_editor) struct Ghost {
    generation: String,
    index: usize,
    rows: UniformListScrollHandle,
    tail: ScrollHandle,
}

// The gray run must be the entire change. A replacement can be shown only
// when it keeps every byte of the original prefix intact.
pub(super) fn suffix<'a>(
    item: &'a Item,
    path: &str,
    source: &str,
    cursor: usize,
) -> Option<&'a str> {
    let [edit] = item.edits.as_slice() else {
        return None;
    };
    if !matches!(item.kind, Kind::Completion | Kind::InlineCompletion)
        || item.path.is_some()
        || edit.path.as_deref().is_some_and(|p| p != path)
        || edit.range.end as usize != cursor
        || source.get(edit.range.start as usize..cursor)? != edit.expected
        || (cursor != source.len() && source.as_bytes().get(cursor) != Some(&b'\n'))
        || source[..cursor].ends_with('\r')
        || edit.text.contains(['\r', '\n', '\u{2028}', '\u{2029}'])
    {
        return None;
    }
    let tail = edit.text.strip_prefix(&edit.expected)?;
    (!tail.trim().is_empty() && !tail.contains(char::is_control)).then_some(tail)
}

pub(super) fn button(
    shell: &Shell,
    offer: Rc<RenderedOffer>,
    index: usize,
    cx: &Context<Shell>,
) -> impl IntoElement + use<> {
    shell
        .selectable_button(("editor-ghost-open", index), false)
        .debug_selector(move || crate::frame_probe::selector(format!("editor-ghost-open-{index}")))
        .tab_index(0)
        .tab_stop(shell.project_keyboard_enabled())
        .child(shell.text(shell.tr("行尾预览", "Show inline"), 12., shell.palette.info))
        .on_click(cx.listener(move |shell, _, window, cx| {
            cx.stop_propagation();
            if !offer.current(shell, cx) {
                return;
            }
            let Some((doc, id)) = shell.plugin_editor() else {
                return;
            };
            if !shell.source_writable(&id, cx)
                || suffix(&offer.items[index], &id.path, &doc.value, offer.cursor).is_none()
            {
                return;
            }
            let row = doc.input.read(cx).text().offset_to_point(offer.cursor).row;
            let rows = UniformListScrollHandle::new();
            rows.scroll_to_item_strict(row, ScrollStrategy::Center);
            let tail = ScrollHandle::new();
            // GPUI clamps this once at layout to reveal the end of a long line.
            tail.set_offset(point(-Pixels::MAX, px(0.)));
            let Some(doc) = shell.files.documents.get_mut(&id) else {
                return;
            };
            doc.menu = None;
            doc.ghost = Some(Ghost {
                generation: offer.generation.clone(),
                index,
                rows,
                tail,
            });
            doc.input.focus_handle(cx).focus(window);
            cx.notify();
        }))
}

pub(super) fn view(
    shell: &Shell,
    doc: &Document,
    path: &str,
    offer: &Rc<RenderedOffer>,
    cx: &Context<Shell>,
) -> Option<ServiceView> {
    let ghost = doc
        .ghost
        .as_ref()
        .filter(|g| g.generation == offer.generation)?;
    let index = ghost.index;
    let item = offer.items.get(index)?;
    let tail = suffix(item, path, &doc.value, offer.cursor)?.to_owned();
    let text = doc.input.read(cx).text().clone();
    let row = text.offset_to_point(offer.cursor).row;
    let p = shell.palette;
    let keyboard = shell.project_keyboard_enabled();
    let action = |review: bool| {
        let snapshot = offer.clone();
        let (id, label) = if review {
            ("editor-ghost-review", shell.tr("审核…", "Review…"))
        } else {
            ("editor-ghost-back", shell.tr("返回编辑", "Back to editor"))
        };
        shell
            .selectable_button(id, false)
            .debug_selector(move || id.into())
            .tab_index(0)
            .tab_stop(keyboard)
            .child(shell.text(label, 12., p.info))
            .on_click(cx.listener(move |shell, _, window, cx| {
                cx.stop_propagation();
                if !snapshot.current(shell, cx) {
                    return;
                }
                let Some(id) = shell.active_document_id() else {
                    return;
                };
                let Some(doc) = shell.files.documents.get_mut(&id) else {
                    return;
                };
                if !doc.ghost.as_ref().is_some_and(|active| {
                    active.generation == snapshot.generation && active.index == index
                }) {
                    return;
                }
                doc.ghost = None;
                doc.input.focus_handle(cx).focus(window);
                cx.notify();
                if review {
                    shell.review_service_edits(
                        &snapshot.plugin,
                        &snapshot.items[index],
                        window,
                        cx,
                    );
                }
            }))
    };
    let title = format!(
        "{} · L{} · {} · {}",
        shell.tr("只读行尾预览", "Read-only inline preview"),
        row + 1,
        offer.plugin,
        item.title
    );
    let controls = div()
        .flex()
        .items_center()
        .flex_none()
        .min_w_0()
        .pl_2()
        .bg(p.subtle)
        .child(shell.text(title, 12., p.text).min_w_0().flex_1().truncate())
        .child(action(false))
        .child(action(true));
    let horizontal = ghost.tail.clone();
    let gray = gpui::Hsla { s: 0., ..p.muted };
    let rows = uniform_list("editor-ghost-rows", text.lines_len(), move |range, _, _| {
        range
            .map(|line| {
                let target = line == row;
                let source = text.slice_line(line).to_string();
                div()
                    .id(("editor-ghost-line", line))
                    .debug_selector(move || {
                        crate::frame_probe::selector(format!("editor-ghost-line-{line}"))
                    })
                    .flex()
                    .items_center()
                    .h(px(ROW_HEIGHT))
                    .w_full()
                    .whitespace_nowrap()
                    .when(target, |row| row.bg(p.selected_bg))
                    .child(
                        div()
                            .flex_none()
                            .w(px(GUTTER_WIDTH))
                            .pr_2()
                            .text_right()
                            .text_color(p.muted)
                            .child((line + 1).to_string()),
                    )
                    .child(
                        div()
                            .id(("editor-ghost-code", line))
                            .flex()
                            .min_w_0()
                            .flex_1()
                            .overflow_x_scroll()
                            .child(div().flex_none().child(source))
                            .when(target, |code| {
                                code.track_scroll(&horizontal).child(
                                    div()
                                        .id("editor-ghost-text")
                                        .debug_selector(|| {
                                            crate::frame_probe::selector("editor-ghost-text".into())
                                        })
                                        .flex_none()
                                        .text_color(gray)
                                        .child(tail.clone()),
                                )
                            }),
                    )
            })
            .collect()
    })
    .track_scroll(ghost.rows.clone())
    .size_full();
    // Reuse only the focus handle. No Input element, edit actions, or IME
    // handler are mounted while looking at the read-only source.
    let body = div()
        .id("editor-ghost-source")
        .debug_selector(|| crate::frame_probe::selector("editor-ghost-source".into()))
        .track_focus(&doc.input.focus_handle(cx))
        .size_full()
        .overflow_hidden()
        .child(rows);
    Some(ServiceView {
        controls: controls.into_any_element(),
        ghost: Some(body.into_any_element()),
    })
}
