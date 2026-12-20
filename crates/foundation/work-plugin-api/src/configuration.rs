//! Project configuration fields are schema-checked both on import and on every write.
use super::{Limits, is_plugin_id, text};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Setting {
    Toggle {
        label: String,
        default: bool,
    },
    Choice {
        label: String,
        options: Vec<String>,
        default: String,
    },
    Integer {
        label: String,
        min: i64,
        max: i64,
        default: i64,
    },
    Text {
        label: String,
        max_bytes: usize,
        default: String,
    },
    Secret {
        label: String,
        alias: String,
        url: String,
    },
}
impl Setting {
    pub fn accepts(&self, value: &Value) -> bool {
        match self {
            Self::Toggle { .. } => value.is_boolean(),
            Self::Choice { options, .. } => value
                .as_str()
                .is_some_and(|v| options.iter().any(|option| option == v)),
            Self::Integer { min, max, .. } => {
                value.as_i64().is_some_and(|n| (*min..=*max).contains(&n))
            }
            Self::Text { max_bytes, .. } => value
                .as_str()
                .is_some_and(|s| s.len() <= *max_bytes && !s.contains(char::is_control)),
            Self::Secret { .. } => false,
        }
    }
    pub fn initial(&self) -> Value {
        match self {
            Self::Toggle { default, .. } => json!(default),
            Self::Choice { default, .. } | Self::Text { default, .. } => json!(default),
            Self::Integer { default, .. } => json!(default),
            Self::Secret { alias, url, .. } => json!({"alias":alias,"url":url}),
        }
    }
    fn valid(&self, limits: Option<&Limits>) -> bool {
        let label = match self {
            Self::Toggle { label, .. }
            | Self::Choice { label, .. }
            | Self::Integer { label, .. }
            | Self::Text { label, .. }
            | Self::Secret { label, .. } => label,
        };
        if !text(label, 120, false) {
            return false;
        }
        match self {
            Self::Secret { alias, url, .. } => {
                return is_plugin_id(alias)
                    && url.len() <= 1024
                    && !url.contains(['?', '#', '\\'])
                    && !url.contains(char::is_whitespace)
                    && limits.is_some_and(|l| {
                        l.domains.is_some() && l.allows("desktop.secrets.use", "", &self.initial())
                    });
            }
            Self::Choice { options, .. }
                if options.is_empty()
                    || options.len() > 16
                    || options.iter().collect::<BTreeSet<_>>().len() != options.len()
                    || options.iter().any(|s| !text(s, 96, false)) =>
            {
                return false;
            }
            Self::Text { max_bytes, .. } if !(1..=1024).contains(max_bytes) => return false,
            Self::Integer { min, max, .. }
                if *min < -9_007_199_254_740_991 || *max > 9_007_199_254_740_991 =>
            {
                return false;
            }
            _ => (),
        }
        self.accepts(&self.initial())
    }
}
pub(super) fn validate(fields: &BTreeMap<String, Setting>, limits: Option<&Limits>) -> bool {
    fields.len() <= 32
        && fields
            .iter()
            .all(|(name, setting)| is_plugin_id(name) && setting.valid(limits))
        && json!(fields).to_string().len() <= 16384
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validate_defaults_ranges_choices_and_credential_references() {
        let fields = |input| serde_json::from_value::<BTreeMap<String, Setting>>(input).unwrap();
        for value in [
            json!({"count":{"type":"integer","label":"Count","min":1,"max":2,"default":0}}),
            json!({"variant":{"type":"choice","label":"Mode","options":["a","a"],"default":"a"}}),
            json!({"key":{"type":"secret","label":"Key","alias":"api","url":"https://example.org/"}}),
        ] {
            assert!(!validate(&fields(value), None));
        }
        let limits = Limits {
            domains: Some(vec!["example.org".into()]),
            ..Limits::default()
        };
        let schema = fields(
            json!({"token":{"type":"secret","label":"Token","alias":"api","url":"https://example.org/v1"},"enabled":{"type":"toggle","label":"Enabled","default":true}}),
        );
        assert!(validate(&schema, Some(&limits)));
        assert!(!schema["token"].accepts(&json!("raw")));
        assert!(!schema["enabled"].accepts(&json!(1)));
    }
}
