//! Byte ranges refer to the same original buffer. Produce one undoable splice
//! per editor and render only the lines touched by the changes.
use super::{PROJECT_TEXT_MAX_BYTES, Range, ServiceEdit};
use std::fmt::Write;

pub(super) struct Patch {
    pub bytes: Range<usize>,
    pub replacement: Range<usize>,
    pub after: String,
}

// GPUI's native alerts have no scrolling on macOS. Keep pages small, including
// wrapped content, and never offer Apply until the last page.
const PAGE_LINES: usize = 12;
const LINE_CHARS: usize = 40;

pub(super) fn pages(preview: &str) -> Vec<String> {
    let mut result = Vec::new();
    let mut page = String::new();
    let mut rows = 0;
    for line in preview.lines() {
        for (i, ch) in line.chars().enumerate() {
            if i.is_multiple_of(LINE_CHARS) {
                if rows == PAGE_LINES {
                    result.push(std::mem::take(&mut page));
                    rows = 0;
                }
                if rows != 0 {
                    page.push('\n');
                }
                rows += 1;
            }
            page.push(ch);
        }
    }
    if !page.is_empty() {
        result.push(page);
    }
    result
}

fn lines(preview: &mut String, sign: char, text: &str, number: &mut usize) -> Option<()> {
    for line in text.split_inclusive('\n') {
        // Quote paths and lines so tabs, CR/LF, bidi controls and missing
        // terminal newlines cannot masquerade as host headings or diff rows.
        writeln!(preview, "{sign} {number} {line:?}").ok()?;
        *number += 1;
        if preview.len() > PROJECT_TEXT_MAX_BYTES {
            return None;
        }
    }
    Some(())
}

pub(super) fn prepare(
    before: &str,
    crlf: bool,
    edits: &mut [&ServiceEdit],
    preview: &mut String,
) -> Option<Patch> {
    edits.sort_unstable_by_key(|e| e.range.start);
    let start = edits.first()?.range.start as usize;
    let end = edits.last()?.range.end as usize;
    let mut after = String::with_capacity(before.len());
    let mut previous = 0;
    let mut previous_start = None;
    let mut old_line = 1;
    let mut new_line = 1;
    let mut old_from = 0;
    let mut new_from = 0;
    for edit in edits {
        let a = edit.range.start as usize;
        let b = edit.range.end as usize;
        // get checks ordering, overlap, bounds and UTF-8 boundaries. Two
        // insertions at one offset are ambiguous even across path aliases.
        let gap = before.get(previous..a)?;
        if previous_start == Some(a) || before.get(a..b)? != edit.expected {
            return None;
        }
        if let Some(last) = gap.rfind('\n') {
            let first = gap.find('\n')? + 1;
            if previous_start.is_some() {
                lines(
                    preview,
                    '-',
                    &before[old_from..previous + first],
                    &mut old_line,
                )?;
                after.push_str(&gap[..first]);
                lines(preview, '+', &after[new_from..], &mut new_line)?;
                after.push_str(&gap[first..]);
            } else {
                after.push_str(gap);
            }
            let skipped =
                gap.bytes().filter(|&b| b == b'\n').count() - usize::from(previous_start.is_some());
            old_line += skipped;
            new_line += skipped;
            old_from = previous + last + 1;
            new_from = after.len() - (gap.len() - last - 1);
        } else {
            after.push_str(gap);
        }
        after.push_str(&edit.text);
        previous = b;
        previous_start = Some(a);
    }
    let replacement = start..after.len();
    let tail = &before[end..];
    after.push_str(tail);
    let size = if crlf {
        after.replace("\r\n", "\n").replace('\n', "\r\n").len()
    } else {
        after.len()
    };
    if size > PROJECT_TEXT_MAX_BYTES || after.contains('\0') || after == before {
        return None;
    }
    let tail_len = tail.find('\n').map_or(tail.len(), |i| i + 1);
    lines(
        preview,
        '-',
        &before[old_from..end + tail_len],
        &mut old_line,
    )?;
    lines(
        preview,
        '+',
        &after[new_from..replacement.end + tail_len],
        &mut new_line,
    )?;
    Some(Patch {
        bytes: start..end,
        replacement,
        after,
    })
}
