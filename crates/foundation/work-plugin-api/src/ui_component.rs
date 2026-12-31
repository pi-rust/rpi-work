//! Validated native UI data shared by static manifests and live publications.
use crate::{UiSlot, text};
use serde::{Deserialize, Serialize};
const MAX_ROWS: usize = 24;
const MAX_COLUMNS: usize = 5;
const MAX_DEPTH: u8 = 4;
const CELL_BYTES: usize = 160;
const MAX_BUTTONS: usize = 5;

/// One preordered tree row. Depth zero starts a new root.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UiNode {
    pub depth: u8,
    pub label: String,
}
/// A static link to a same-scope panel declared by the same plugin.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UiButton {
    pub label: String,
    pub target: String,
}
/// Structured GPUI content. Expansion state is owned by the host.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum UiComponent {
    Badge {
        label: String,
    },
    Progress {
        percent: u8,
    },
    List {
        items: Vec<String>,
    },
    Tree {
        items: Vec<UiNode>,
    },
    Table {
        columns: Vec<String>,
        rows: Vec<Vec<String>>,
    },
    Buttons {
        items: Vec<UiButton>,
    },
    Disclosure {
        summary: String,
        body: String,
    },
}
impl UiComponent {
    /// Check sizes and structural constraints before allocating any UI elements.
    pub fn valid_for(&self, slot: UiSlot) -> bool {
        let cell = |s: &String| text(s, CELL_BYTES, false);
        let rows = |n| (1..=MAX_ROWS).contains(&n);
        slot.supports_component()
            && match self {
                Self::Badge { label } => cell(label),
                Self::Progress { percent } => *percent <= 100,
                Self::List { items } => rows(items.len()) && items.iter().all(cell),
                Self::Tree { items } => {
                    rows(items.len())
                        && items[0].depth == 0
                        && items
                            .iter()
                            .all(|item| item.depth <= MAX_DEPTH && cell(&item.label))
                        && items
                            .windows(2)
                            .all(|pair| pair[1].depth <= pair[0].depth + 1)
                }
                Self::Table {
                    columns,
                    rows: values,
                } => {
                    (1..=MAX_COLUMNS).contains(&columns.len())
                        && columns.iter().all(cell)
                        && rows(values.len())
                        && values
                            .iter()
                            .all(|row| row.len() == columns.len() && row.iter().all(cell))
                }
                Self::Buttons { items } => {
                    (1..=MAX_BUTTONS).contains(&items.len())
                        && items
                            .iter()
                            .all(|item| cell(&item.label) && crate::is_plugin_id(&item.target))
                }
                Self::Disclosure { summary, body } => cell(summary) && text(body, 2048, true),
            }
    }
}
