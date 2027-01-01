//! Replay only validated, complete single-file receipts at their recorded line numbers.
//! Unrecorded lines retain their disk bytes. No fuzzy search and no shell commands.
use crate::shell::tool_preview::{MAX_PATCH_BYTES, MAX_PATCH_ROWS};
use work_viewmodel::diff_view;

const MAX_BYTES: usize = 256 * 1024;
const MAX_LINES: usize = 32_768;
const MAX_BLOCKS: usize = 128;
const EOF: &str = "\\ No newline at end of file\n";

#[derive(Clone, Copy)]
struct Line<'a> {
    text: &'a str,
    // The original disk line, when untouched by every reversed edit so far.
    anchor: Option<usize>,
}

fn offset(range: &str) -> Option<usize> {
    let (start, count) = range.split_once(',').unwrap_or((range, "1"));
    let start = start.parse::<usize>().ok()?;
    if count.parse::<usize>().ok()? == 0 {
        Some(start)
    } else {
        start.checked_sub(1)
    }
}

fn reverse<'a>(path: &str, patch: &'a str, disk: &[Line<'a>]) -> Option<Vec<Line<'a>>> {
    if !patch.ends_with('\n') || patch.contains('\0') {
        return None;
    }
    let view = diff_view::present(patch, "");
    let counts = view.line_counts()?;
    if counts.added + counts.removed == 0
        || view
            .rows
            .iter()
            .filter(|row| row.line.kind == "meta")
            .count()
            != 2
    {
        return None;
    }
    let mut lines = patch.split_inclusive('\n').peekable();
    let old = lines.next()?.strip_prefix("--- ")?.strip_suffix('\n')?;
    let new = lines.next()?.strip_prefix("+++ ")?.strip_suffix('\n')?;
    if !(old == path && new == path
        || old.strip_prefix("a/") == Some(path) && new.strip_prefix("b/") == Some(path))
    {
        return None;
    }
    let mut out = Vec::new();
    let mut index = 0;
    let mut anchored = true;
    let mut in_hunk = false;
    while let Some(row) = lines.next() {
        if let Some(header) = row.strip_prefix("@@ -") {
            if !anchored {
                return None;
            }
            let (left, right) = header.split_once(" +")?;
            let target = offset(right.split_once(" @@")?.0)?;
            out.extend_from_slice(disk.get(index..target)?);
            index = target;
            if offset(left)? != out.len() {
                return None;
            }
            in_hunk = true;
            anchored = false;
            continue;
        }
        if !in_hunk {
            return None;
        }
        let mut text = row.get(1..)?;
        if lines.next_if_eq(&EOF).is_some() {
            text = text.strip_suffix('\n')?;
        }
        match row.as_bytes()[0] {
            b' ' | b'+' => {
                let on_disk = *disk.get(index)?;
                if on_disk.text != text {
                    return None;
                }
                if row.starts_with(' ') {
                    out.push(on_disk);
                }
                index += 1;
                anchored = true;
            }
            b'-' => out.push(Line { text, anchor: None }),
            _ => return None,
        }
    }
    if !anchored {
        return None;
    }
    out.extend_from_slice(disk.get(index..)?);
    if out.len() > MAX_LINES
        || out.iter().map(|line| line.text.len()).sum::<usize>() > MAX_BYTES
        || out
            .iter()
            .rev()
            .skip(1)
            .any(|line| !line.text.ends_with('\n'))
    {
        return None;
    }
    Some(out)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Decision {
    Pending,
    Keep,
    Undo,
}
struct Block {
    prefix: String,
    before: String,
    after: String,
    decision: Decision,
}
pub(super) struct Plan {
    blocks: Vec<Block>,
    tail: String,
}
impl Plan {
    pub(super) fn build(
        path: &str,
        disk: &str,
        patches: &[String],
        original: Option<&str>,
    ) -> Option<Self> {
        if patches.is_empty()
            || patches.len() > 32
            || disk.len() > MAX_BYTES
            || disk.contains('\0')
            || patches.iter().map(String::len).sum::<usize>() > MAX_PATCH_BYTES
            || patches
                .iter()
                .flat_map(|s| s.lines())
                .take(MAX_PATCH_ROWS + 1)
                .count()
                > MAX_PATCH_ROWS
        {
            return None;
        }
        let current: Vec<_> = disk
            .split_inclusive('\n')
            .enumerate()
            .map(|(n, text)| Line {
                text,
                anchor: Some(n),
            })
            .collect();
        if current.len() > MAX_LINES {
            return None;
        }
        let mut old = current.clone();
        for (index, patch) in patches.iter().enumerate().rev() {
            old = reverse(path, patch, &old)?;
            // Creating a file and filling an existing empty file can have identical
            // patches. Only a pre-turn read of that file can authorize restoring
            // zero bytes. Never infer absence or delete a file from a patch.
            if old.is_empty() && !(index == 0 && original == Some("")) {
                return None;
            }
        }
        let text = |rows: &[Line<'_>]| rows.iter().map(|line| line.text).collect::<String>();
        let mut blocks = Vec::new();
        let (mut a, mut b) = (0, 0);
        let mut prefix = String::new();
        let anchors = old
            .iter()
            .enumerate()
            .filter_map(|(i, line)| line.anchor.map(|j| (i, j)));
        for (i, j) in anchors.chain([(old.len(), current.len())]) {
            let before = text(old.get(a..i)?);
            let after = text(current.get(b..j)?);
            if before != after {
                if blocks.len() >= MAX_BLOCKS {
                    return None;
                }
                blocks.push(Block {
                    prefix: std::mem::take(&mut prefix),
                    before,
                    after,
                    decision: Decision::Pending,
                });
            } else {
                prefix.push_str(&after);
            }
            if let Some(line) = current.get(j) {
                prefix.push_str(line.text);
            }
            a = i + 1;
            b = j + 1;
        }
        (!blocks.is_empty()).then_some(Self {
            blocks,
            tail: prefix,
        })
    }
    pub(super) fn len(&self) -> usize {
        self.blocks.len()
    }
    pub(super) fn pending(&self) -> Option<usize> {
        self.blocks
            .iter()
            .position(|b| b.decision == Decision::Pending)
    }
    pub(super) fn line(&self, index: usize) -> u32 {
        let mut line = 1;
        for (i, b) in self.blocks.iter().enumerate() {
            line += b.prefix.bytes().filter(|&v| v == b'\n').count() as u32;
            if i == index {
                break;
            }
            let shown = if b.decision == Decision::Undo {
                &b.before
            } else {
                &b.after
            };
            line += shown.bytes().filter(|&v| v == b'\n').count() as u32;
        }
        line
    }
    // None selects all remaining blocks. Never undo one the user already kept.
    pub(super) fn render(&self, undo: Option<usize>, revert: bool) -> String {
        let mut result = String::new();
        for (i, b) in self.blocks.iter().enumerate() {
            result.push_str(&b.prefix);
            let old = b.decision == Decision::Undo
                || (b.decision == Decision::Pending && revert && undo.is_none_or(|n| n == i));
            result.push_str(if old { &b.before } else { &b.after });
        }
        result.push_str(&self.tail);
        result
    }
    pub(super) fn preview(&self, index: Option<usize>) -> String {
        let mut preview = String::new();
        for (i, block) in self.blocks.iter().enumerate() {
            if block.decision != Decision::Pending || index.is_some_and(|n| n != i) {
                continue;
            }
            preview.push_str(&format!("\nL{}\n", self.line(i)));
            for (prefix, body) in [("−", &block.after), ("+", &block.before)] {
                for line in body.split_inclusive('\n') {
                    preview.push_str(prefix);
                    preview.push(' ');
                    for ch in line.chars() {
                        if preview.len() >= 1500 {
                            preview.push('…');
                            return preview;
                        }
                        if ch.is_control() && ch != '\n'
                            || matches!(ch, '\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
                        {
                            preview.extend(ch.escape_default());
                        } else {
                            preview.push(ch);
                        }
                    }
                    if !line.ends_with('\n') {
                        preview.push_str(" ⏎∅\n");
                    }
                }
            }
        }
        preview
    }
    pub(super) fn decide(&mut self, index: Option<usize>, decision: Decision) {
        for (i, b) in self.blocks.iter_mut().enumerate() {
            if b.decision == Decision::Pending && index.is_none_or(|n| n == i) {
                b.decision = decision;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn plan(disk: &str, patches: &[&str]) -> Option<Plan> {
        Plan::build(
            "file",
            disk,
            &patches.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
            None,
        )
    }
    const PATCH: &str = "--- file\n+++ file\n@@ -1,3 +1,4 @@\n-old\n+new\n+two\n same\n-a\n+b\n";
    #[test]
    fn mixed_decisions_preserve_context_and_prior_choices() {
        let disk = "new\ntwo\nsame\nb\ntail\n";
        let mut p = plan(disk, &[PATCH]).unwrap();
        assert_eq!(p.len(), 2);
        assert_eq!(p.preview(Some(0)), "\nL1\n− new\n− two\n+ old\n");
        assert!(p.preview(None).contains("L4\n− b\n+ a"));
        assert_eq!(p.render(None, false), disk);
        assert_eq!(p.render(None, true), "old\nsame\na\ntail\n");
        assert_eq!(p.line(1), 4);
        assert_eq!(p.render(Some(0), true), "old\nsame\nb\ntail\n");
        p.decide(Some(0), Decision::Undo);
        assert_eq!(p.line(1), 3);
        p.decide(None, Decision::Keep);
        assert_eq!(p.pending(), None);
        assert_eq!(p.render(None, true), "old\nsame\nb\ntail\n");
    }
    #[test]
    fn reverse_repeated_edits_and_physical_line_endings() {
        let next = "--- file\n+++ file\n@@ -1,2 +1 @@\n-new\n-two\n+final\n";
        assert_eq!(
            plan("final\nsame\nb\n", &[PATCH, next])
                .unwrap()
                .render(None, true),
            "old\nsame\na\n"
        );
        let crlf = "--- a/file\n+++ b/file\n@@ -1,2 +1,2 @@\n same\r\n-old\n\\ No newline at end of file\n+new\n\\ No newline at end of file\n";
        assert_eq!(
            plan("same\r\nnew", &[crlf]).unwrap().render(None, true),
            "same\r\nold"
        );
    }
    #[test]
    fn rejects_unsafe_stale_and_ambiguous_receipts() {
        let disk = "new\ntwo\nsame\nb\n";
        assert!(plan("new\ntwo\nuser\nb\n", &[PATCH]).is_none());
        assert!(plan(disk, &[]).is_none());
        assert!(
            plan(
                "create\n",
                &["--- file\n+++ file\n@@ -0,0 +1 @@\n+create\n"]
            )
            .is_none()
        );
        for bad in [
            PATCH.replace("+++ file", "+++ other"),
            PATCH.replace("-1,3", "-2,3"),
            PATCH.repeat(2),
            PATCH.trim().into(),
            "--- file\n+++ file\n@@ -1 +0,0 @@\n-delete\n".into(),
            PATCH.repeat(5000),
        ] {
            assert!(plan(disk, &[&bad]).is_none());
        }
    }
}
