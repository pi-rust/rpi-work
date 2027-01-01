//! Owner-only mobile contributions. The node resolves an exact catalog item
//! without forwarding any client content to component code.
use crate::{valid_id, Bundle};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub(crate) const FILE: &str = "mobile.json";
const PREFIX: &str = "node.mobile.";
pub(crate) const SCHEMA_VERSION: u32 = 1;
pub(crate) const MAX_ITEMS: usize = 64;
const MAX_TITLE_BYTES: usize = 120;
const MAX_TEXT_BYTES: usize = 4096;
/// Independently approved IDs for the built-in installation audit.
pub const AUDIT_STATUS: &str = "audit.status";
/// Permission to start the node's bounded metadata checks.
pub const AUDIT_START: &str = "audit.start";
/// Permission to stop an audit owned by this login.
pub const AUDIT_CANCEL: &str = "audit.cancel";
/// Grant for a native project activity view. No project data goes to a component.
pub const TASK_BOARD: &str = "tasks.board";
const BOARD_SLOT: &str = "mobile.workspace.cards";
const AUDIT_SLOT: &str = "mobile.settings.sections";
const CONTEXT_SLOT: &str = "mobile.composer.context.items";
const SLOTS: &[&str] = &[
    "mobile.composer.actions",
    CONTEXT_SLOT,
    "mobile.message.actions",
    "mobile.message.footer",
    "mobile.session.actions",
    "mobile.session.decorations",
    BOARD_SLOT,
    "mobile.notification.items",
    AUDIT_SLOT,
    "mobile.bottom.sheet",
];

// A derived struct also accepts positional arrays. Only JSON objects are valid
// here, including inside the bundle. Keep duplicate-field checks by feeding the
// original map directly to serde's generated visitor.
macro_rules! object {
    (
        $(#[$attr:meta])*
        $vis:vis struct $name:ident {
            $($(#[$field_attr:meta])* $field_vis:vis $field:ident: $ty:ty,)*
        }
    ) => {
        $(#[$attr])*
        #[derive(Clone, Debug, PartialEq, Eq, Serialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        $vis struct $name { $($field_vis $field: $ty,)* }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                struct Visitor;
                impl<'de> serde::de::Visitor<'de> for Visitor {
                    type Value = $name;
                    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        f.write_str("a mobile component object")
                    }
                    fn visit_map<M: serde::de::MapAccess<'de>>(self, map: M) -> Result<Self::Value, M::Error> {
                        #[derive(Deserialize)]
                        #[serde(rename_all = "camelCase", deny_unknown_fields)]
                        struct Fields { $($(#[$field_attr])* $field: $ty,)* }
                        let fields = Fields::deserialize(serde::de::value::MapAccessDeserializer::new(map))?;
                        Ok($name { $($field: fields.$field,)* })
                    }
                }
                deserializer.deserialize_map(Visitor)
            }
        }
    };
}

object! {
    /// A snapshot of the node's explicitly granted mobile items.
    pub struct Catalog {
        pub schema_version: u32,
        pub items: Vec<Item>,
    }
}
object! {
    /// Exact invocation request. Generation is a freshness marker, never a credential.
    pub struct Item {
        pub plugin: String,
        pub id: String,
        pub slot: String,
        pub title: String,
        pub sha256: String,
        pub generation: String,
        pub operation: String,
    }
}
object! {
    /// Host-controlled plain text tied to the accepted catalog item.
    pub struct Reply {
        pub item: Item,
        pub text: String,
    }
}
object! {
    struct Document {
        schema_version: u32,
        items: Vec<Declaration>,
    }
}
object! {
    pub(crate) struct Declaration {
        pub(crate) id: String,
        slot: String,
        title: String,
        operation: String,
        #[serde(default)] text: String,
    }
}

pub(crate) fn reserved(capability: &str) -> bool {
    capability.starts_with(PREFIX)
}

fn audit_slot(id: &str, slot: &str) -> bool {
    slot == AUDIT_SLOT && matches!(id, AUDIT_STATUS | AUDIT_START | AUDIT_CANCEL)
}

fn plain(text: &str, multiline: bool) -> bool {
    !text.trim().is_empty() && !text.chars().any(|ch| {
        matches!(ch, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
            || (ch.is_control() && !(multiline && matches!(ch, '\n' | '\t')))
    })
}

pub(crate) fn declarations(bundle: &Bundle, settings: bool) -> Result<Vec<Declaration>, String> {
    let actions = &bundle.manifest.actions;
    let requested = actions.values().filter(|a| reserved(&a.capability)).count();
    let Some(source) = bundle.files.get(FILE) else {
        return if requested == 0 {
            Ok(Vec::new())
        } else {
            Err("mobile_manifest_required".into())
        };
    };
    if !settings || requested == 0 {
        return Err("mobile_actions_required".into());
    }
    let doc: Document = serde_json::from_str(source).map_err(|_| "mobile_manifest_invalid")?;
    if doc.schema_version != SCHEMA_VERSION || doc.items.len() != requested || requested > MAX_ITEMS
    {
        return Err("mobile_manifest_invalid".into());
    }
    let auditing = doc.items.iter().any(|entry| entry.operation == "audit");
    let mut ids = BTreeSet::new();
    for entry in &doc.items {
        let bound = actions.get(&entry.id).is_some_and(|action| {
            !action.local_only && action.capability.strip_prefix(PREFIX) == Some(entry.id.as_str())
        });
        let valid_operation = match entry.operation.as_str() {
            "board" => entry.id == TASK_BOARD && entry.slot == BOARD_SLOT && entry.text.is_empty(),
            "audit" => audit_slot(&entry.id, &entry.slot) && entry.text.is_empty(),
            "show" => plain(&entry.text, true),
            "context" => entry.slot == CONTEXT_SLOT && plain(&entry.text, true),
            "health" => {
                entry.text.is_empty()
                    && health_text(&bundle.manifest.version, MAX_ITEMS).len() <= MAX_TEXT_BYTES
            }
            _ => false,
        };
        if !bound
            || (auditing && audit_slot(&entry.id, &entry.slot) && entry.operation != "audit")
            || !valid_id(&entry.id)
            || !ids.insert(&entry.id)
            || !SLOTS.contains(&entry.slot.as_str())
            || entry.title.len() > MAX_TITLE_BYTES
            || !plain(&entry.title, false)
            || entry.text.len() > MAX_TEXT_BYTES
            || !valid_operation
        {
            return Err("mobile_item_invalid".into());
        }
    }
    Ok(doc.items)
}

impl Item {
    /// Preserve v1 catalogs. Only the node's internal catalog can authorize an audit.
    pub fn project_v1(&mut self) {
        if matches!(self.operation.as_str(), "audit" | "board") {
            self.operation = "show".into();
        }
    }

    fn valid(&self) -> bool {
        let digest = |s: &str| {
            s.len() == 64
                && s.bytes()
                    .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
        };
        valid_id(&self.id)
            && valid_id(&self.plugin)
            && SLOTS.contains(&self.slot.as_str())
            && self.title.len() <= MAX_TITLE_BYTES
            && plain(&self.title, false)
            && digest(&self.sha256)
            && digest(&self.generation)
            && match self.operation.as_str() {
                "board" => self.id == TASK_BOARD && self.slot == BOARD_SLOT,
                "audit" => audit_slot(&self.id, &self.slot),
                "show" | "health" => true,
                "context" => self.slot == CONTEXT_SLOT,
                _ => false,
            }
    }
}
impl Catalog {
    /// Reject an invalid remote projection in full before presenting a command.
    pub fn valid(&self) -> bool {
        let mut seen = BTreeSet::new();
        self.schema_version == SCHEMA_VERSION
            && self.items.len() <= MAX_ITEMS
            && self
                .items
                .iter()
                .all(|item| item.valid() && seen.insert((&item.plugin, &item.id)))
    }
}
impl Reply {
    /// Bind the result to the exact selected contribution and its registration epoch.
    pub fn matches(&self, item: &Item) -> bool {
        self.item == *item
            && item.valid()
            && self.text.len() <= MAX_TEXT_BYTES
            && plain(&self.text, true)
    }
}
impl Bundle {
    /// Only the local owner can install packages requesting mobile grants.
    pub fn requests_mobile(&self) -> bool {
        self.files.contains_key(FILE)
            || self
                .manifest
                .actions
                .values()
                .any(|a| reserved(&a.capability))
    }
}

fn health_text(version: &str, granted: usize) -> String {
    format!("version={version}\ngranted={granted}")
}

#[cfg(not(target_arch = "wasm32"))]
impl Declaration {
    pub(crate) fn item(&self, bundle: &Bundle, generation: &str) -> Item {
        Item {
            plugin: bundle.manifest.id.clone(),
            id: self.id.clone(),
            slot: self.slot.clone(),
            title: self.title.clone(),
            sha256: bundle.sha256.clone(),
            generation: generation.into(),
            operation: self.operation.clone(),
        }
    }

    pub(crate) fn reply(&self, item: Item, version: &str, granted: usize) -> Result<Reply, String> {
        let text = match self.operation.as_str() {
            "show" | "context" => self.text.clone(),
            "health" => health_text(version, granted),
            // Older phones display a read-only details view. The current revision
            // distinguishes this marker from static views with similar labels.
            "audit" | "board" => format!(
                "workrpi-view/1\n[[\"details\",\"{}\",\"{}\"]]",
                item.id, item.generation
            ),
            _ => return Err("mobile_item_invalid".into()),
        };
        if text.len() > MAX_TEXT_BYTES || !plain(&text, true) {
            return Err("mobile_reply_invalid".into());
        }
        Ok(Reply { item, text })
    }
}

/// Build a data-only package from the owner's reviewed `mobile.json` file.
/// Only the enumerated IDs are granted. No external file, HTML, runtime,
/// provider or generic component capability can be supplied by the document.
pub fn install_request(
    id: &str,
    version: &str,
    document: String,
    approved: &BTreeSet<String>,
) -> Result<crate::InstallRequest, String> {
    use crate::{Action, Manifest, Panel, UI_PROTOCOL};
    let parsed: Document =
        serde_json::from_str(&document).map_err(|_| "mobile_manifest_invalid")?;
    if parsed.items.len() > MAX_ITEMS
        || approved.is_empty()
        || !approved
            .iter()
            .all(|name| parsed.items.iter().any(|item| item.id == *name))
    {
        return Err("mobile_approval_invalid".into());
    }
    let actions = parsed
        .items
        .into_iter()
        .map(|item| {
            let action = Action {
                capability: format!("{PREFIX}{}", item.id),
                local_only: false,
            };
            (item.id, action)
        })
        .collect();
    let entry = "index.html";
    let manifest = Manifest {
        schema_version: 1,
        id: id.into(),
        title: id.into(),
        version: version.into(),
        description: String::new(),
        runtime: None,
        rpidive_providers: vec![],
        actions,
        panels: vec![Panel {
            id: "settings".into(),
            slot: "settings".into(),
            title: id.into(),
            protocol: UI_PROTOCOL,
            entry: entry.into(),
        }],
    };
    let bundle = Bundle::new(
        manifest,
        [
            (entry.into(), "<!doctype html>".into()),
            (FILE.into(), document),
        ]
        .into(),
    )?;
    Ok(crate::InstallRequest {
        bundle,
        grants: approved
            .iter()
            .map(|name| format!("{PREFIX}{name}"))
            .collect(),
    })
}

object! {
    /// An empty task ID looks up the current login's last audit. With an ID,
    /// wait only while the completed count remains equal to `after`.
    pub struct AuditRead {
        pub item: Item,
        pub task_id: String,
        pub after: usize,
    }
}
object! {
    /// Only the selected installation and exact task may be cancelled.
    pub struct AuditCancel {
        pub item: Item,
        pub task_id: String,
    }
}

/// Progress counts actual installation checks. No action text or inputs are returned.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditProgress {
    pub plugin: String,
    pub generation: String,
    pub task_id: String,
    pub state: AuditState,
    pub completed: usize,
    pub total: usize,
}

/// Wire states for the bounded node audit.
#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AuditState {
    Idle,
    Running,
    Completed,
    Cancelled,
    Failed,
}
