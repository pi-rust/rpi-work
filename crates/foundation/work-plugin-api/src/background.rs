//! A background worker has no ambient project, session, panel or native capabilities.
use crate::{Archive, is_plugin_id};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

const ENTRY: &str = "background/main.js";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Background {
    pub activation: Activation,
    pub permissions: Vec<String>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Activation {
    Startup,
    OnDemand,
}

impl Background {
    pub(super) fn validate(&self, owner: &str) -> Result<(), String> {
        let permissions: BTreeSet<_> = self.permissions.iter().map(String::as_str).collect();
        if !permissions.contains("background.run")
            || ((permissions.contains("background.hooks.intercept")
                || permissions.contains("background.hooks.transform"))
                && !permissions.contains("background.hooks.observe"))
            || permissions.len() != self.permissions.len()
            || permissions.len() > 32
            || permissions.iter().any(|name| {
                !matches!(
                    *name,
                    "background.run"
                        | "background.hooks.observe"
                        | "background.hooks.transform"
                        | "background.hooks.intercept"
                        | "background.tools.provide"
                        | "background.services.provide"
                        | "background.services.call"
                        | "background.events.publish"
                        | "background.events.subscribe"
                ) && !name
                    .strip_prefix("background.connect.")
                    .is_some_and(|peer| peer != owner && is_plugin_id(peer))
            })
        {
            return Err("Invalid background permissions or missing background.run".into());
        }
        Ok(())
    }
}

impl Archive {
    pub fn background_script(&self) -> Option<&str> {
        self.manifest().background.as_ref()?;
        let bytes = self.file(ENTRY)?;
        if !(1..=256 * 1024).contains(&bytes.len()) || bytes.contains(&0) {
            return None;
        }
        std::str::from_utf8(bytes)
            .ok()
            .filter(|s| !s.trim().is_empty())
    }

    pub(super) fn background_entry(&self) -> Result<Option<&'static str>, String> {
        self.manifest()
            .background
            .as_ref()
            .map(|_| {
                self.background_script()
                    .map(|_| ENTRY)
                    .ok_or_else(|| "Expected a UTF-8 background/main.js of at most 256 KiB".into())
            })
            .transpose()
    }
}
