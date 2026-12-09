use serde::{Deserialize, Serialize};

/// Session-scoped observations from the Langfuse project configured on the node.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum LangfuseQuery {
    Traces {
        cursor: Option<LangfuseCursor>,
    },
    Observations {
        trace_id: String,
        cursor: Option<LangfuseCursor>,
    },
    Detail {
        trace_id: String,
        observation_id: String,
    },
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LangfuseCursor {
    pub token: String,
    /// Exclusive upper bound in Unix milliseconds, pinned across pages.
    pub before_ms: u64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LangfusePage {
    pub rows: Vec<LangfuseRow>,
    pub next_cursor: Option<LangfuseCursor>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LangfuseRow {
    pub id: String,
    pub trace_id: String,
    pub parent_observation_id: Option<String>,
    #[serde(rename = "type")]
    pub observation_type: String,
    pub name: Option<String>,
    pub trace_name: Option<String>,
    pub start_time: String,
    pub end_time: Option<String>,
    pub completion_start_time: Option<String>,
    pub level: Option<String>,
    pub status_message: Option<String>,
    pub model: Option<String>,
    pub input_usage: Option<u64>,
    pub output_usage: Option<u64>,
    pub total_usage: Option<u64>,
    pub total_cost: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input: Option<LangfusePreview>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output: Option<LangfusePreview>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<LangfusePreview>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LangfusePreview {
    pub text: String,
    pub truncated: bool,
}
