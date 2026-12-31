//! Read only the same rows as the conversation. No terminal, debugger or test runner is started.
use std::borrow::Cow;

use super::{Panel, Section, Shell};
use crate::shell::Row;
use serde_json::Value;
use work_viewmodel::conversation::{
    tool_display,
    transcript_view::{ActivityItem, ToolView},
};

// Limits apply only to this secondary view. Full results remain in the transcript.
const MAX_TABS: usize = 64;
const MAX_CALL_ID_BYTES: usize = 1024;
const MAX_ARGUMENT_BYTES: usize = 64 * 1024;
const MAX_PARAMETERS: usize = 32;
const MAX_NAME_BYTES: usize = 96;
const MAX_LINES: usize = 64;
const MAX_LINE_CHARS: usize = 512;
const MAX_OUTPUT_BYTES: usize = 32 * 1024;

fn arguments<'a>(block: &'a ToolView, history: &'a [Value]) -> Option<Cow<'a, Value>> {
    let raw = match block.historical_arguments(history) {
        Some(value @ Value::Object(_)) => return Some(Cow::Borrowed(value)),
        Some(Value::String(text)) => text,
        Some(_) => return None,
        None => &block.arguments,
    };
    if raw.len() > MAX_ARGUMENT_BYTES {
        return None;
    }
    serde_json::from_str(raw).ok().map(Cow::Owned)
}

// Match an observed runner, never search arbitrary command text for the word "test".
fn test_command(command: &str) -> bool {
    if command.len() > MAX_ARGUMENT_BYTES
        || command.contains(['\r', '\n', ';', '|', '&', '`', '$', '>', '<'])
    {
        return false;
    }
    let mut words = command.split_ascii_whitespace();
    matches!(
        (words.next(), words.next(), words.next()),
        (
            Some(
                "cargo"
                    | "go"
                    | "flutter"
                    | "dart"
                    | "npm"
                    | "yarn"
                    | "pnpm"
                    | "dotnet"
                    | "bun"
                    | "deno"
                    | "gradle"
                    | "./gradlew"
                    | "mvn"
            ),
            Some("test"),
            _
        ) | (Some("npm" | "pnpm" | "yarn"), Some("run"), Some("test"))
            | (
                Some("python" | "python3"),
                Some("-m"),
                Some("pytest" | "unittest")
            )
            | (Some("node"), Some("--test"), _)
            | (Some("pytest" | "vitest" | "jest"), _, _)
    )
}

fn is_test(block: &ToolView, history: &[Value]) -> bool {
    let name = block.name.strip_prefix("functions.").unwrap_or(&block.name);
    if matches!(name, "run_tests" | "run_test" | "test") {
        return true;
    }
    if !tool_display::is_shell(name) {
        return false;
    }
    let Some(args) = arguments(block, history) else {
        return false;
    };
    ["command", "cmd", "script"]
        .into_iter()
        .find_map(|key| args.get(key))
        .and_then(Value::as_str)
        .is_some_and(test_command)
}

fn safe_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= MAX_NAME_BYTES
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.'))
}

pub(super) struct Calls<'a> {
    pub tabs: Vec<&'a ToolView>,
    pub selected: Option<usize>,
    pub parameters: Vec<String>,
    pub lines: Vec<String>,
    pub truncated: bool,
}

impl<'a> Calls<'a> {
    pub fn active(&self) -> Option<&'a ToolView> {
        self.tabs.get(self.selected?).copied()
    }

    pub fn new(shell: &'a Shell, panel: &Panel) -> Self {
        let transcript = &shell.transcript;
        let mut calls = Self {
            tabs: vec![],
            selected: None,
            parameters: vec![],
            lines: vec![],
            truncated: false,
        };
        if shell.session.is_none()
            || shell.session != transcript.session
            || transcript.user_history.context.is_some()
        {
            return calls;
        }
        let running = shell.runtime.frame.as_ref().is_some_and(|frame| {
            Some(&frame.session_id) == panel.owner.session.as_ref()
                && frame.projection.connection == work_core::ConnectionState::Online
                && !matches!(
                    frame.projection.phase,
                    work_core::RunPhase::Ready | work_core::RunPhase::Settled(_)
                )
        });
        calls.tabs = transcript
            .rows
            .iter()
            .rev()
            .flat_map(|row| {
                match row {
                    Row::Activity { items, .. } => items.as_slice(),
                    _ => &[],
                }
                .iter()
                .rev()
            })
            .filter_map(|item| {
                let ActivityItem::Tool { block, .. } = item else {
                    return None;
                };
                if block.id.is_empty()
                    || block.id.len() > MAX_CALL_ID_BYTES
                    || (block.status == "running" && !running)
                {
                    return None;
                }
                match panel.section {
                    Section::Terminal => tool_display::is_shell(&block.name),
                    Section::Debug => true,
                    Section::Tests => is_test(block, &transcript.history),
                }
                .then_some(block)
            })
            .take(MAX_TABS)
            .collect();
        calls.selected = match &panel.call {
            Some(id) => calls.tabs.iter().position(|tool| tool.id == *id),
            None => (!calls.tabs.is_empty()).then_some(0),
        };
        let Some(call) = calls.active() else {
            return calls;
        };
        match panel.section {
            Section::Terminal => (calls.lines, calls.truncated) = output_lines(&call.output),
            Section::Debug => {
                if let Some(args) = arguments(call, &transcript.history)
                    && let Some(object) = args.as_object()
                {
                    calls.parameters = object
                        .keys()
                        .filter(|k| safe_name(k))
                        .take(MAX_PARAMETERS)
                        .cloned()
                        .collect();
                }
            }
            Section::Tests => {}
        }
        calls
    }
}

fn output_lines(output: &str) -> (Vec<String>, bool) {
    let end = output.floor_char_boundary(MAX_OUTPUT_BYTES.min(output.len()));
    let mut truncated = end < output.len();
    let mut lines = output[..end].lines();
    let text = lines
        .by_ref()
        .take(MAX_LINES)
        .map(|line| {
            let mut chars = line.chars().filter(|c| !c.is_control() || *c == '\t');
            let mut text: String = chars.by_ref().take(MAX_LINE_CHARS).collect();
            if chars.next().is_some() {
                text.push('…');
                truncated = true;
            }
            text
        })
        .collect();
    (text, truncated || lines.next().is_some())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_observed_runner_prefixes_and_safe_argument_names() {
        for command in [
            "cargo test --locked",
            "npm run test",
            "python3 -m pytest",
            "node --test",
            "pytest",
        ] {
            assert!(test_command(command));
        }
        for command in [
            "echo cargo test",
            "cargo testing",
            "npm install test",
            "cargo test && false",
            "pytest\necho ok",
            "cat /tmp/test",
        ] {
            assert!(!test_command(command));
        }
        for name in ["value\nspoof", "../foo", "a\u{202e}b", ""] {
            assert!(!safe_name(name));
        }
        assert!(safe_name("working_directory"));
    }
    #[test]
    fn output_is_plain_bounded_and_utf8_safe() {
        assert_eq!(
            output_lines("第一行\r\n\x1bsecond"),
            (vec!["第一行".to_string(), "second".to_string()], false)
        );
        assert!(output_lines(&"字".repeat(MAX_OUTPUT_BYTES)).1);
        let (lines, cut) = output_lines(&"x\n".repeat(MAX_LINES + 1));
        assert_eq!(lines.len(), MAX_LINES);
        assert!(cut);
    }
}
