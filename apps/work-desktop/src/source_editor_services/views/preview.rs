//! Bounded, read-only text. No provider markup, URIs, file reads or input events.
use super::{App, Div, Item, Kind, Palette, div, px};
use gpui::{HighlightStyle, Hsla, StyledText, prelude::*};
use gpui_component::Theme;
use std::ops::Range;

// Limit the additional local buffer materialized for each annotation. Provider
// documents have their own wire limits and are shown in full.
const MAX_EXCERPT_BYTES: usize = 4096;
const CONTEXT_BYTES: usize = 96;
const PREVIEW_HEIGHT: f32 = 88.;

pub(super) fn accent(item: &Item, p: Palette) -> Hsla {
    match (item.kind, item.style.as_deref()) {
        (Kind::Diagnostic, Some("error")) => p.danger,
        (Kind::Diagnostic, Some("warning")) => p.warning,
        (Kind::SemanticToken, Some("keyword")) => p.keyword,
        (Kind::SemanticToken, Some("string")) => p.string,
        (Kind::SemanticToken, Some("comment")) => p.comment,
        (Kind::SemanticToken, Some("number")) => p.number,
        (Kind::SemanticToken, Some("type" | "function")) => p.function,
        (Kind::InlineCompletion | Kind::Completion, _) => p.success,
        _ => p.info,
    }
}

fn target(item: &Item) -> (Option<&str>, Option<Range<usize>>) {
    let (path, span) = match item.edits.first() {
        Some(edit) => (edit.path.as_deref(), Some(edit.range)),
        None => (item.path.as_deref(), item.range),
    };
    (
        path,
        span.map(|span| span.start as usize..span.end as usize),
    )
}

pub(super) fn local_span(item: &Item, path: &str) -> Option<Range<usize>> {
    let (file, range) = target(item);
    if file.is_some_and(|file| file != path) {
        return None;
    }
    range
}

fn clipped(text: &str) -> String {
    let end = text.floor_char_boundary(MAX_EXCERPT_BYTES);
    if end == text.len() {
        text.to_owned()
    } else {
        format!("{}…", &text[..end])
    }
}

// Return offsets in the preview string, including any leading truncation mark.
pub(super) fn excerpt(item: &Item, source: &str) -> Option<(String, Range<usize>)> {
    let range = target(item).1?;
    let original = source.get(range.clone())?;
    if item.kind == Kind::Fold {
        return Some((clipped(original), 0..0));
    }
    let left = &source[..range.start];
    let right = &source[range.end..];
    let start = left.ceil_char_boundary(left.len().saturating_sub(CONTEXT_BYTES));
    let before = &left[start..];
    let after = &right[..right.floor_char_boundary(CONTEXT_BYTES)];
    let mut text = match before.rsplit_once('\n') {
        Some((_, line)) => line.to_owned(),
        None if start > 0 => format!("…{before}"),
        None => before.to_owned(),
    };
    let mark = match item.kind {
        Kind::InlineCompletion | Kind::Completion => {
            let edit = item.edits.first()?;
            if edit.expected != original {
                return None;
            }
            clipped(&edit.text)
        }
        Kind::InlayHint => {
            text.push_str(&clipped(original));
            format!(" {}", item.title)
        }
        _ => clipped(original),
    };
    let from = text.len();
    text.push_str(&mark);
    let highlight = from..text.len();
    if let Some((line, _)) = after.split_once('\n') {
        text.push_str(line);
    } else {
        text.push_str(after);
        if after.len() < right.len() {
            text.push('…');
        }
    }
    Some((text, highlight))
}

pub(super) fn diff_highlights(text: &str, p: Palette) -> Vec<(Range<usize>, HighlightStyle)> {
    let mut offset = 0;
    let mut highlights = Vec::new();
    for line in text.split_inclusive('\n') {
        let start = offset;
        offset += line.len();
        let background =
            if line.starts_with("+++ ") || line.starts_with("--- ") || line.starts_with("@@") {
                p.selected_bg
            } else if line.starts_with('+') {
                p.diff_add_bg
            } else if line.starts_with('-') {
                p.diff_remove_bg
            } else {
                continue;
            };
        highlights.push((
            start..start + line.trim_end_matches('\n').len(),
            HighlightStyle {
                background_color: Some(background),
                ..Default::default()
            },
        ));
    }
    highlights
}

fn code(item: &Item, source: &str, local: bool, p: Palette) -> Option<StyledText> {
    if matches!(item.kind, Kind::Diff | Kind::VirtualDocument) {
        let text = item.text.as_deref()?;
        let highlights = if item.kind == Kind::Diff {
            diff_highlights(text, p)
        } else {
            Vec::new()
        };
        return Some(StyledText::new(text.to_owned()).with_highlights(highlights));
    }
    if !local {
        return None;
    }
    let (text, range) = excerpt(item, source)?;
    let mut block = StyledText::new(text);
    if !range.is_empty() {
        let style = HighlightStyle {
            color: Some(accent(item, p)),
            background_color: Some(match item.kind {
                Kind::InlineCompletion | Kind::Completion => p.diff_add_bg,
                Kind::Diagnostic => p.warning_bg,
                _ => p.selected_bg,
            }),
            ..Default::default()
        };
        block = block.with_highlights([(range, style)]);
    }
    Some(block)
}

pub(super) fn body(
    item: &Item,
    source: &str,
    local: bool,
    p: Palette,
    index: usize,
    cx: &App,
) -> Div {
    let (path, range) = target(item);
    let location = match (path, range) {
        (Some(path), Some(range)) => Some(format!("{path} · {}..{}", range.start, range.end)),
        (Some(path), None) => Some(path.to_owned()),
        _ => None,
    };
    let attributes = match item.kind {
        Kind::Language | Kind::FileIcon => item
            .language
            .iter()
            .chain(item.style.iter())
            .cloned()
            .collect::<Vec<_>>(),
        _ => Vec::new(),
    };
    div()
        .debug_selector(move || format!("editor-service-body-{index}"))
        .flex()
        .flex_col()
        .gap_1()
        .min_w_0()
        .px_2()
        .pb_1()
        .overflow_hidden()
        .children(location)
        .children(attributes)
        .children(item.detail.clone())
        .when_some(code(item, source, local, p), |body, code| {
            body.child(
                div()
                    .id(("editor-service-code", index))
                    .debug_selector(move || format!("editor-service-code-{index}"))
                    .max_h(px(PREVIEW_HEIGHT))
                    .min_w_0()
                    .flex_none()
                    .overflow_scroll()
                    .bg(p.bg)
                    .font_family(Theme::global(cx).mono_font_family.clone())
                    .whitespace_nowrap()
                    .p_1()
                    .child(code),
            )
        })
}
