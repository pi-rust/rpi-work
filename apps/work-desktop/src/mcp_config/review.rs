//! Display-only approximation of the pinned adapter's private server_controls.
//! Never grant access from this preview. Unsupported globs remain unassessed.
use serde::Deserialize;
use serde_json::Value;

// Bound rendering and wildcard work on untrusted configuration and tool names.
const MAX_RULES: usize = 32;
const MAX_NAME_BYTES: usize = 128;
const DATABASE_DENY: [&str; 3] = ["*_execute_*", "*_open_table", "*_rollback_*"];

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::shell) struct Policy {
    #[serde(default)]
    pub deny: Vec<String>,
    #[serde(alias = "readonly")]
    pub read_only: Option<Vec<String>>,
    pub preset: Option<Preset>,
}

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(in crate::shell) enum Preset {
    Database,
    Off,
}

pub(in crate::shell) fn tool_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= MAX_NAME_BYTES && name.bytes().all(name_byte)
}

fn name_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-')
}

impl Policy {
    pub fn read(server: &Value) -> Option<Self> {
        let mut policy: Self = match server.get("toolPolicy") {
            None => Self::default(),
            Some(value) if value.is_object() => Self::deserialize(value).ok()?,
            Some(_) => return None,
        };
        let patterns = policy.deny.iter().chain(policy.read_only.iter().flatten());
        if patterns.enumerate().any(|(index, pattern)| {
            index >= MAX_RULES
                || pattern.is_empty()
                || pattern.len() > MAX_NAME_BYTES
                || pattern.contains("**")
                || !pattern
                    .bytes()
                    .all(|b| name_byte(b) || matches!(b, b'*' | b'?'))
        }) {
            return None;
        }
        // The adapter may infer the preset from the configured executable for
        // stdio. Leave that inference to the adapter. Only HTTP is probed.
        if policy.preset.is_none() && server["kind"] == "database" {
            policy.preset = Some(Preset::Database);
        }
        Some(policy)
    }

    // Only for names validated by tool_name and a configured HTTP server.
    pub fn denies_http(&self, name: &str) -> bool {
        let matches = |pattern: &String| wildcard(pattern.as_bytes(), name.as_bytes());
        self.deny.iter().any(matches)
            || self
                .read_only
                .as_ref()
                .is_some_and(|rules| !rules.iter().any(matches))
            || (self.preset == Some(Preset::Database)
                && DATABASE_DENY
                    .iter()
                    .any(|rule| wildcard(rule.as_bytes(), name.as_bytes())))
    }
}

// Case-sensitive ASCII subset of glob::Pattern. Only the most recent star
// needs backtracking. No recursion or expansion of patterns.
fn wildcard(pattern: &[u8], name: &[u8]) -> bool {
    let (mut p, mut n) = (0, 0);
    let mut star = None;
    while n < name.len() {
        match pattern.get(p) {
            Some(b'*') => {
                p += 1;
                star = Some((p, n));
            }
            Some(&byte) if byte == b'?' || byte == name[n] => {
                p += 1;
                n += 1;
            }
            _ => {
                let Some((next, offset)) = star else {
                    return false;
                };
                p = next;
                n = offset + 1;
                star = Some((p, n));
            }
        }
    }
    pattern[p..].iter().all(|b| *b == b'*')
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn configured_call_preview_respects_deny_allowlist_and_preset() {
        assert!(Policy::read(&json!({"toolPolicy":[[],null,null]})).is_none());
        let policy = Policy::read(&json!({"kind":"database", "toolPolicy":{
            "readOnly":["db_*", "get_?"], "deny":["db_drop*"]
        }}))
        .unwrap();
        for name in [
            "db_drop",
            "db_drop_all",
            "db_execute_sql",
            "db_open_table",
            "db_rollback_tx",
            "get_ab",
            "Get_a",
        ] {
            assert!(policy.denies_http(name), "{name}");
        }
        for name in ["db_read", "get_a"] {
            assert!(!policy.denies_http(name));
        }
        let off = Policy::read(&json!({"kind":"database", "toolPolicy":{"preset":"off"}})).unwrap();
        assert!(!off.denies_http("db_execute_sql"));
        assert!(
            Policy::read(&json!({"toolPolicy":{"readonly":[]}}))
                .unwrap()
                .denies_http("read")
        );
        assert!(
            Policy::read(&json!({"toolPolicy":{"preset":"database"}}))
                .unwrap()
                .denies_http("db_execute_sql")
        );
    }

    #[test]
    fn unknown_policy_and_unsupported_patterns_have_no_positive_preview() {
        for policy in [
            json!({"allow":["read"]}),
            json!({"preset":"default"}),
            json!({"deny":["[abc]"]}),
            json!({"readOnly": [], "readonly":[]}),
            json!({"deny":["**"]}),
            json!({"deny":vec!["*"; MAX_RULES + 1]}),
            Value::Null,
        ] {
            assert!(Policy::read(&json!({"toolPolicy":policy})).is_none());
        }
    }
}
