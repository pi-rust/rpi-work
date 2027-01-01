//! Validated native UI data shared by static manifests and live publications.
use crate::{UiSlot, identifier, text};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
const MAX_ROWS: usize = 24;
const MAX_COLUMNS: usize = 5;
const MAX_DEPTH: u8 = 4;
const CELL_BYTES: usize = 160;
const MAX_BUTTONS: usize = 5;
const MAX_CHOICES: usize = 8;
const MAX_POINTS: usize = 96;
const MAX_MAGNITUDE: f64 = 1e12;
const BODY_BYTES: usize = 512;
// Six fields including IDs and worst-case quote/backslash expansion fit in 4 KiB.
const MAX_FIELDS: usize = 6;
const FIELD_ID_BYTES: usize = 64;
const INPUT_BYTES: usize = 256;

/// Plain text shared by local views and chronological entries.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UiItem {
    pub label: String,
    pub body: String,
}

/// Plain single-line input. There is no password mode, initial value or change callback.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UiInput {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placeholder: Option<String>,
}

/// A single choice from the manifest, initially the first option.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UiSelect {
    pub id: String,
    pub label: String,
    pub options: Vec<String>,
}

/// A boolean field, initially unchecked.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UiCheckbox {
    pub id: String,
    pub label: String,
}

/// Forms cannot contain nested forms, presentation data or action targets.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum UiControl {
    Input(UiInput),
    Select(UiSelect),
    Checkbox(UiCheckbox),
}

impl From<&UiControl> for UiComponent {
    fn from(field: &UiControl) -> Self {
        match field {
            UiControl::Input(input) => Self::Input(input.clone()),
            UiControl::Select(select) => Self::Select(select.clone()),
            UiControl::Checkbox(checkbox) => Self::Checkbox(checkbox.clone()),
        }
    }
}

fn valid_field(id: &str, label: &str) -> bool {
    identifier(id, FIELD_ID_BYTES, false) && text(label, CELL_BYTES, false)
}

impl UiInput {
    fn valid(&self) -> bool {
        valid_field(&self.id, &self.label)
            && plain_prompt(&self.id)
            && plain_prompt(&self.label)
            && self
                .placeholder
                .as_ref()
                .is_none_or(|p| text(p, CELL_BYTES, false) && plain_prompt(p))
    }
}

impl UiSelect {
    fn valid(&self) -> bool {
        let mut choices = BTreeSet::new();
        valid_field(&self.id, &self.label)
            && (1..=MAX_CHOICES).contains(&self.options.len())
            && self
                .options
                .iter()
                .all(|o| text(o, CELL_BYTES, false) && choices.insert(o.trim()))
    }
}

fn plain_prompt(value: &str) -> bool {
    let value = value.to_ascii_lowercase().replace(['-', '_', ' '], "");
    ![
        "password",
        "passwd",
        "passphrase",
        "passcode",
        "pwd",
        "secret",
        "apikey",
        "token",
        "密码",
        "密碼",
        "口令",
        "密钥",
        "令牌",
    ]
    .iter()
    .any(|word| value.contains(word))
}

fn valid_points(values: &[f64], min: usize) -> bool {
    (min..=MAX_POINTS).contains(&values.len()) && values.iter().all(|v| v.abs() <= MAX_MAGNITUDE)
}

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
    Metric {
        label: String,
        value: String,
    },
    Sparkline {
        values: Vec<f64>,
    },
    Chart {
        label: String,
        style: String,
        values: Vec<f64>,
    },
    Tabs {
        items: Vec<UiItem>,
    },
    Segmented {
        items: Vec<UiItem>,
    },
    Input(UiInput),
    Select(UiSelect),
    Checkbox(UiCheckbox),
    Form {
        fields: Vec<UiControl>,
    },
    Timeline {
        items: Vec<UiItem>,
    },
    Empty {
        message: String,
    },
    Alert {
        level: String,
        message: String,
    },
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
    /// Manifest-only count groups and local drill-down. No selection leaves the host.
    PivotTable {
        columns: Vec<String>,
        rows: Vec<Vec<String>>,
    },
    /// A host-only scratch preview. No field IDs, change events or submission target.
    TablePreview {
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
    /// Only inert presentation data can be supplied or replaced by a publication.
    pub fn allows_live(&self) -> bool {
        matches!(
            self,
            Self::Badge { .. }
                | Self::Progress { .. }
                | Self::List { .. }
                | Self::Tree { .. }
                | Self::Table { .. }
                | Self::TablePreview { .. }
                | Self::Disclosure { .. }
                | Self::Metric { .. }
                | Self::Sparkline { .. }
                | Self::Chart { .. }
                | Self::Timeline { .. }
                | Self::Empty { .. }
                | Self::Alert { .. }
        )
    }

    /// These controls require a static same-scope runAction and explicit confirmation.
    pub fn requires_submit(&self) -> bool {
        matches!(
            self,
            Self::Input(_) | Self::Select(_) | Self::Checkbox(_) | Self::Form { .. }
        )
    }

    /// Apply the same UTF-8 byte bound during editing and at confirmation time.
    pub fn valid_input(value: &str) -> bool {
        value.len() <= INPUT_BYTES && !value.chars().any(char::is_control)
    }

    /// A completed local preview must fit the same single-line cell as its source.
    pub fn valid_preview_cell(value: &str) -> bool {
        text(value, CELL_BYTES, false)
    }

    /// Check sizes and structural constraints before allocating any UI elements.
    pub fn valid_for(&self, slot: UiSlot) -> bool {
        let cell = |s: &String| Self::valid_preview_cell(s);
        let rows = |n| (1..=MAX_ROWS).contains(&n);
        // Inline message cards only support local viewing and navigation. New
        // control kinds must opt in here even if they allow live publication.
        if slot == UiSlot::MessageRenderer
            && !matches!(
                self,
                Self::Table { .. }
                    | Self::PivotTable { .. }
                    | Self::Tree { .. }
                    | Self::List { .. }
                    | Self::Chart { .. }
                    | Self::Timeline { .. }
                    | Self::Tabs { .. }
                    | Self::Segmented { .. }
            )
        {
            return false;
        }
        slot.supports_component()
            && match self {
                Self::Metric { label, value } => cell(label) && cell(value),
                Self::Sparkline { values } => valid_points(values, 2),
                Self::Chart {
                    label,
                    style,
                    values,
                } => {
                    cell(label)
                        && match style.as_str() {
                            "line" => valid_points(values, 2),
                            "bar" => valid_points(values, 1),
                            _ => false,
                        }
                }
                Self::Timeline { items } | Self::Tabs { items } | Self::Segmented { items } => {
                    let timeline = matches!(self, Self::Timeline { .. });
                    let mut labels = BTreeSet::new();
                    (if timeline {
                        rows(items.len())
                    } else {
                        (2..=MAX_CHOICES).contains(&items.len())
                    }) && items.iter().all(|item| {
                        cell(&item.label)
                            && (timeline || labels.insert(item.label.trim()))
                            && text(&item.body, BODY_BYTES, true)
                    })
                }
                Self::Input(input) => input.valid(),
                Self::Select(select) => select.valid(),
                Self::Checkbox(checkbox) => valid_field(&checkbox.id, &checkbox.label),
                Self::Form { fields } => {
                    let mut ids = BTreeSet::new();
                    (1..=MAX_FIELDS).contains(&fields.len())
                        && fields.iter().all(|field| {
                            let (id, valid) = match field {
                                UiControl::Input(input) => (&input.id, input.valid()),
                                UiControl::Select(select) => (&select.id, select.valid()),
                                UiControl::Checkbox(check) => {
                                    (&check.id, valid_field(&check.id, &check.label))
                                }
                            };
                            valid && ids.insert(id)
                        })
                }
                Self::Empty { message } => text(message, BODY_BYTES, true),
                Self::Alert { level, message } => {
                    matches!(level.as_str(), "info" | "success" | "warning" | "error")
                        && text(message, BODY_BYTES, true)
                }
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
                }
                | Self::PivotTable {
                    columns,
                    rows: values,
                }
                | Self::TablePreview {
                    columns,
                    rows: values,
                } => {
                    if matches!(self, Self::PivotTable { .. })
                        && (!matches!(
                            slot,
                            UiSlot::WorkspaceTasksItems
                                | UiSlot::PluginDetailSections
                                | UiSlot::MessageRenderer
                        ) || columns.len() < 2
                            || columns.iter().collect::<BTreeSet<_>>().len() != columns.len())
                    {
                        return false;
                    }
                    let preview = matches!(self, Self::TablePreview { .. });
                    let allowed = |value: &String| cell(value) && (!preview || plain_prompt(value));
                    (!preview
                        || matches!(
                            slot,
                            UiSlot::WorkspaceTasksItems | UiSlot::PluginDetailSections
                        ))
                        && (1..=MAX_COLUMNS).contains(&columns.len())
                        && columns.iter().all(allowed)
                        && rows(values.len())
                        && values
                            .iter()
                            .all(|row| row.len() == columns.len() && row.iter().all(allowed))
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    const SLOT: UiSlot = UiSlot::WorkspaceTasksItems;

    fn valid(value: Value) -> bool {
        serde_json::from_value::<UiComponent>(value).is_ok_and(|c| c.valid_for(SLOT))
    }

    #[test]
    fn pivot_requires_distinct_columns_and_stays_local() {
        let data = json!({"kind":"pivotTable","columns":["team","status"],"rows":[["A","ok"]]});
        let pivot: UiComponent = serde_json::from_value(data.clone()).unwrap();
        assert!(!pivot.allows_live() && !pivot.requires_submit());
        for &slot in UiSlot::ALL {
            assert_eq!(
                pivot.valid_for(slot),
                matches!(
                    slot,
                    UiSlot::MessageRenderer
                        | UiSlot::WorkspaceTasksItems
                        | UiSlot::PluginDetailSections
                )
            );
        }
        for patch in [
            json!({"columns":["x"],"rows":[["y"]]}),
            json!({"columns":["x","x"]}),
            json!({"rows":[]}),
            json!({"rows":[["bad"]]}),
            json!({"rows":vec![["A","x"];25]}),
            json!({"rows":[["A","界".repeat(54)]]}),
            json!({"onClick":"publish"}),
        ] {
            let mut attempt = data.clone();
            attempt
                .as_object_mut()
                .unwrap()
                .extend(patch.as_object().unwrap().clone());
            assert!(!valid(attempt));
        }
    }

    #[test]
    fn static_controls_and_live_data_are_distinct() {
        let items = json!([{"label":"A","body":"one"},{"label":"B","body":"two"}]);
        let fields = json!([
            {"kind":"input","id":"search","label":"Search","placeholder":"Query"},
            {"kind":"select","id":"mode","label":"Mode","options":["one","two"]},
            {"kind":"checkbox","id":"all","label":"All"}
        ]);
        for (value, live, submit) in [
            (
                json!({"kind":"metric","label":"CPU","value":"8%"}),
                true,
                false,
            ),
            (json!({"kind":"sparkline","values":[0.0,1.0]}), true, false),
            (
                json!({"kind":"chart","style":"bar","label":"Net","values":[-1.0]}),
                true,
                false,
            ),
            (
                json!({"kind":"chart","style":"line","label":"Net","values":[1.0,1.0]}),
                true,
                false,
            ),
            (json!({"kind":"timeline","items":items}), true, false),
            (json!({"kind":"empty","message":"No data"}), true, false),
            (
                json!({"kind":"alert","level":"error","message":"Expired"}),
                true,
                false,
            ),
            (json!({"kind":"tabs","items":items}), false, false),
            (json!({"kind":"segmented","items":items}), false, false),
            (
                json!({"kind":"buttons","items":[{"label":"Open","target":"panel"}]}),
                false,
                false,
            ),
            (fields[0].clone(), false, true),
            (fields[1].clone(), false, true),
            (fields[2].clone(), false, true),
            (json!({"kind":"form","fields":fields}), false, true),
        ] {
            let component: UiComponent = serde_json::from_value(value.clone()).unwrap();
            assert!(component.valid_for(SLOT));
            assert_eq!(component.allows_live(), live);
            assert_eq!(component.requires_submit(), submit);
            assert_eq!(serde_json::to_value(component).unwrap(), value);
        }
    }

    #[test]
    fn rejects_actions_sensitive_prompts_and_invalid_data() {
        let check = json!({"kind":"checkbox","id":"go","label":"Go"});
        for value in [
            json!({"kind":"input","id":"name","label":"Name","type":"password"}),
            json!({"kind":"input","id":"pass-word","label":"Name"}),
            json!({"kind":"input","id":"query","label":"Name","placeholder":"请输入密码"}),
            json!({"kind":"input","id":"query","label":"Name","onChange":"send"}),
            json!({"kind":"checkbox","id":"query","label":"Name","script":"send"}),
            json!({"kind":"form","fields":[check],"target":"other"}),
            json!({"kind":"form","fields":[check],"autoSubmit":true}),
            json!({"kind":"form","fields":[check, check]}),
            json!({"kind":"form","fields":[{"kind":"form","fields":[check]}]}),
            json!({"kind":"form","fields":[]}),
            json!({"kind":"select","id":"pick","label":"Pick","options":["A"," A"]}),
            json!({"kind":"select","id":"pick","label":"Pick","options":[]}),
            json!({"kind":"tabs","items":[{"label":"a","body":"A"}]}),
            json!({"kind":"alert","level":"unknown","message":"A"}),
            json!({"kind":"chart","style":"area","label":"A","values":[1,2]}),
            json!({"kind":"chart","style":"line","label":"A","values":[1]}),
            json!({"kind":"sparkline","values":vec![0;MAX_POINTS + 1]}),
            json!({"kind":"empty","message":"a".repeat(BODY_BYTES+1)}),
        ] {
            assert!(!valid(value.clone()), "{value}");
        }
        assert!(
            !UiComponent::Sparkline {
                values: vec![0., f64::NAN]
            }
            .valid_for(SLOT)
        );
        assert!(UiComponent::valid_input(&"é".repeat(INPUT_BYTES / 2)));
        assert!(!UiComponent::valid_input(&"é".repeat(INPUT_BYTES / 2 + 1)));
        assert!(!UiComponent::valid_input("a\nb"));
    }
}
