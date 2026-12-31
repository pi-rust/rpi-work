//! Inert editor suggestions for a single host-issued editor reference.
//! Only the desktop can resolve a reference, validate document boundaries or apply an edit.
use serde::{Deserialize, Serialize};
use serde_json::Value;

const MAX_OFFER_BYTES: usize = 64 * 1024;
const MAX_ITEMS: usize = 32;
const MAX_TITLE_BYTES: usize = 120;
const MAX_DETAIL_BYTES: usize = 2048;
const MAX_TEXT_BYTES: usize = 32 * 1024;
const INVALID: &str = "invalidEditorOffer";

/// One alternative per item. The host consumes the reference once for the whole batch.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Offer {
    pub reference: String,
    pub items: Vec<Item>,
}

/// The complete protocol 1 service set. No kind represents an executable command.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Formatting,
    Completion,
    InlineCompletion,
    Hover,
    Diagnostic,
    QuickFix,
    Definition,
    References,
    Rename,
    DocumentSymbol,
    WorkspaceSymbol,
    SemanticToken,
    InlayHint,
    CodeLens,
    Fold,
    DocumentLink,
    Diff,
    FileIcon,
    Language,
    VirtualDocument,
}

/// A half-open UTF-8 byte interval in the original document. Equal endpoints denote a position.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Span {
    pub start: u32,
    pub end: u32,
}

/// A conditional replacement. Omit `path` to use the document bound to the reference.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Edit {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    pub range: Span,
    pub expected: String,
    pub text: String,
}

/// Plain data for a host-rendered suggestion. Paths are relative to the bound project.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Item {
    pub kind: Kind,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub range: Option<Span>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub edits: Vec<Edit>,
}

impl Offer {
    /// Parse a panel request without echoing untrusted fields into errors. The caller must
    /// separately check the reference, grants and resolved paths against live host state.
    pub fn parse(value: Value) -> Result<Self, String> {
        // Derived serde structs also accept positional arrays. Only named objects are on the wire.
        let items = value
            .get("items")
            .and_then(Value::as_array)
            .ok_or(INVALID)?;
        if !(1..=MAX_ITEMS).contains(&items.len()) || !items.iter().all(item_shape) {
            return Err(INVALID.into());
        }
        let offer = Self::deserialize(&value).map_err(|_| INVALID)?;
        if serde_json::to_writer(crate::BundleBudget(MAX_OFFER_BYTES), &value).is_err()
            || offer.reference.is_empty()
            || offer.reference.contains(char::is_whitespace)
            || !clean(&offer.reference, false)
            || offer
                .items
                .iter()
                .enumerate()
                .any(|(i, item)| !item.valid() || offer.items[..i].contains(item))
        {
            return Err(INVALID.into());
        }
        Ok(offer)
    }
}

fn item_shape(value: &Value) -> bool {
    value.get("kind").is_some_and(Value::is_string)
        && value.get("range").is_none_or(Value::is_object)
        && value.get("edits").is_none_or(|edits| {
            edits.as_array().is_some_and(|rows| {
                rows.iter()
                    .all(|row| row.get("range").is_some_and(Value::is_object))
            })
        })
}

fn clean(text: &str, multiline: bool) -> bool {
    // Unicode Bidi_Control characters can reverse apparent names and replacements.
    text.chars().all(|ch| match ch {
        '\u{061c}'
        | '\u{200e}'
        | '\u{200f}'
        | '\u{202a}'..='\u{202e}'
        | '\u{2066}'..='\u{2069}' => false,
        '\t' | '\r' | '\n' => multiline,
        _ => !ch.is_control(),
    })
}

fn valid_path(path: &str) -> bool {
    !path.starts_with('~')
        && !path.contains([':', '\\'])
        && clean(path, false)
        && path.split('/').all(|part| !matches!(part, "" | "." | ".."))
}

fn valid_text(text: &str) -> bool {
    text.len() <= MAX_TEXT_BYTES && clean(text, true)
}

impl Item {
    fn valid(&self) -> bool {
        use Kind::*;
        if self.title.trim().is_empty()
            || self.title.len() > MAX_TITLE_BYTES
            || !clean(&self.title, false)
            || self
                .detail
                .as_ref()
                .is_some_and(|s| s.len() > MAX_DETAIL_BYTES || !clean(s, true))
            || self.text.as_deref().is_some_and(|s| !valid_text(s))
            || self.range.is_some_and(|span| span.start > span.end)
            || self.path.as_deref().is_some_and(|s| !valid_path(s))
            || self.language.as_deref().is_some_and(|s| {
                !matches!(
                    s,
                    "rust" | "python" | "javascript" | "typescript" | "json" | "markdown" | "text"
                )
            })
        {
            return false;
        }
        if let Some(style) = self.style.as_deref() {
            let allowed = match self.kind {
                FileIcon => matches!(
                    style,
                    "file" | "code" | "book" | "test" | "image" | "config"
                ),
                Language => matches!(style, "spaces2" | "spaces4" | "tabs"),
                SemanticToken => matches!(
                    style,
                    "keyword" | "string" | "comment" | "number" | "type" | "function"
                ),
                Diagnostic => matches!(style, "error" | "warning" | "info"),
                _ => false,
            };
            if !allowed {
                return false;
            }
        }
        if matches!(
            self.kind,
            Formatting | Completion | InlineCompletion | QuickFix | Rename
        ) {
            return self.path.is_none() && self.valid_edits();
        }
        if !self.edits.is_empty() {
            return false;
        }
        match self.kind {
            Diagnostic | SemanticToken | Hover | InlayHint | CodeLens | Fold => {
                self.range.is_some() && self.path.is_none()
            }
            Definition | References | DocumentSymbol | WorkspaceSymbol | DocumentLink => {
                self.range.is_some()
            }
            Diff | VirtualDocument => self.text.is_some(),
            FileIcon => self.path.is_some() && self.style.is_some(),
            Language => self.language.is_some(),
            _ => false,
        }
    }

    fn valid_edits(&self) -> bool {
        let Some(first) = self.edits.first() else {
            return false;
        };
        let mut ordered = Vec::with_capacity(self.edits.len());
        for edit in &self.edits {
            if (self.kind != Kind::Rename && edit.path != first.path)
                || edit.path.as_deref().is_some_and(|s| !valid_path(s))
                || !valid_text(&edit.expected)
                || !valid_text(&edit.text)
                || edit.range.end.checked_sub(edit.range.start) != Some(edit.expected.len() as u32)
            {
                return false;
            }
            ordered.push((&edit.path, edit.range.start, edit.range.end));
        }
        // Preserve the provider's order. The host repeats this check after resolving aliases
        // (including an omitted path and an explicit name for the current document).
        ordered.sort_unstable();
        ordered.windows(2).all(|pair| {
            let (a, start, end) = pair[0];
            let (b, next, _) = pair[1];
            a != b || (start != next && end <= next)
        })
    }
}
