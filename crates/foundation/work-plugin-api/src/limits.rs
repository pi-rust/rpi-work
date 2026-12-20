//! Optional narrowing of independently approved desktop actions. A limit never grants an action.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;

#[derive(Default, Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Limits {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_roots: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub write_roots: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub domains: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direct_tools: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub models: Option<Vec<Model>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commands: Option<Vec<String>>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Model {
    pub provider: String,
    pub id: String,
}
fn path(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 256
        && !s.contains(['\\', ':'])
        && !s.contains(char::is_control)
        && s.split('/')
            .all(|part| !matches!(part, "" | ".." | ".") && !part.ends_with(['.', ' ']))
}
fn domain(s: &str) -> bool {
    s.len() <= 253
        && s.contains('.')
        && s.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
        && s.parse::<std::net::IpAddr>().is_err()
}
fn valid(items: &Option<Vec<String>>, check: impl Fn(&str) -> bool) -> bool {
    items.as_ref().is_none_or(|items| {
        items.len() <= 32
            && items.iter().collect::<BTreeSet<_>>().len() == items.len()
            && items.iter().all(|s| check(s))
    })
}
fn in_roots(roots: &Option<Vec<String>>, arg: &Value) -> bool {
    roots.as_ref().is_none_or(|roots| {
        arg.as_str().is_some_and(|value| {
            path(value)
                && roots.iter().any(|root| {
                    value == root
                        || value
                            .strip_prefix(root)
                            .is_some_and(|tail| tail.starts_with('/'))
                })
        })
    })
}
impl Limits {
    pub(super) fn validate(&self) -> bool {
        valid(&self.read_roots, path)
            && valid(&self.write_roots, path)
            && valid(&self.domains, domain)
            && valid(&self.direct_tools, work_component_api::valid_id)
            && valid(&self.commands, |s| {
                matches!(s, "git" | "cargo" | "npm" | "python")
            })
            && self.models.as_ref().is_none_or(|models| {
                models.len() <= 32
                    && models.iter().all(|m| {
                        crate::text(&m.provider, 192, false) && crate::text(&m.id, 192, false)
                    })
            })
    }
    pub fn allows(&self, capability: &str, action: &str, args: &Value) -> bool {
        match capability {
            "desktop.files.list"
            | "desktop.files.read"
            | "desktop.git.diff"
            | "desktop.git.history" => in_roots(&self.read_roots, &args["path"]),
            "desktop.files.search" | "desktop.events.files" => {
                in_roots(&self.read_roots, &args["directory"])
            }
            "desktop.files.save" => in_roots(&self.write_roots, &args["path"]),
            "desktop.events.git" | "desktop.git.status" | "desktop.workspaces.diff" => {
                self.read_roots.is_none()
            }
            "desktop.workspaces.merge" | "desktop.workspaces.apply" => self.write_roots.is_none(),
            "desktop.tools.call" => self
                .direct_tools
                .as_ref()
                .is_none_or(|tools| tools.iter().any(|s| s == action)),
            "desktop.network.get"
            | "desktop.secrets.request"
            | "desktop.secrets.use"
            | "desktop.secrets.revoke" => self.domains.as_ref().is_none_or(|domains| {
                args["url"]
                    .as_str()
                    .and_then(|url| url.strip_prefix("https://"))
                    .and_then(|rest| rest.split_once('/'))
                    .is_some_and(|(host, _)| domains.iter().any(|d| d == host))
            }),
            "desktop.tasks.run" => self
                .commands
                .as_ref()
                .is_none_or(|list| list.iter().any(|suite| args["suite"] == *suite)),
            "desktop.jobs.create" | "desktop.jobs.retry" | "desktop.jobs.resume"
                if args["task"]["kind"] == "suite" =>
            {
                self.allows("desktop.tasks.run", action, &args["task"])
            }
            "desktop.sessions.configure"
            | "desktop.agent.run"
            | "desktop.openProjectSession"
            | "desktop.models.stream" => self.models.as_ref().is_none_or(|models| {
                models.iter().any(|model| {
                    args["model"]["id"] == model.id && args["model"]["provider"] == model.provider
                })
            }),
            _ => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn narrow_grants_are_exact_and_cannot_expand_access() {
        let limits:Limits=serde_json::from_value(json!({"readRoots":["src"],"writeRoots":[],"domains":["api.example.org"],"directTools":["read"],"models":[{"provider":"p","id":"m"}],"commands":["git"]})).unwrap();
        assert!(limits.validate());
        for (cap, args) in [
            ("files.read", json!({"path":"src/a"})),
            ("network.get", json!({"url":"https://api.example.org/path"})),
            ("agent.run", json!({"model":{"provider":"p","id":"m"}})),
            (
                "jobs.create",
                json!({"task":{"kind":"suite","suite":"git"}}),
            ),
        ] {
            assert!(limits.allows(&format!("desktop.{cap}"), "read", &args));
        }
        for (cap, args) in [
            ("files.read", json!({"path":"src/../a"})),
            ("files.list", json!({"path":"src2"})),
            ("files.save", json!({"path":"src/a"})),
            ("git.status", json!({})),
            (
                "network.get",
                json!({"url":"https://api.example.org.other/path"}),
            ),
            ("tools.call", json!({})),
            ("agent.run", json!({"model":{"provider":"p2","id":"m"}})),
            ("jobs.retry", json!({"task":{"kind":"suite","suite":"npm"}})),
            (
                "jobs.resume",
                json!({"task":{"kind":"suite","suite":"npm"}}),
            ),
        ] {
            assert!(!limits.allows(&format!("desktop.{cap}"), "bash", &args));
        }
        for bad in [
            json!({"domains":["*.example.org"]}),
            json!({"readRoots":[".."]}),
            json!({"commands":["sh"]}),
        ] {
            assert!(!serde_json::from_value::<Limits>(bad).unwrap().validate());
        }
    }
}
