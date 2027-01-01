//! A background worker has no ambient project, session, panel or native capabilities.
use crate::{Archive, is_plugin_id};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

const ENTRY: &str = "background/main.js";
const PROJECT_ENTRY: &str = "background/project.js";

/// Project workers can subscribe to content-free activity and explicit clicks independently.
/// Browser operations and interactive panel actions stay private.
#[must_use]
pub fn host_permission(capability: &str) -> Option<String> {
    if !(matches!(
        capability,
        crate::GET_UI_REVISION
            | crate::SET_UI_ITEMS
            | crate::PATCH_UI_ITEMS
            | crate::REMOVE_UI_ITEMS
            | crate::CLEAR_UI_ITEMS
            | crate::OBSERVE_LIFECYCLE
            | crate::OBSERVE_CORRELATED
            | Background::SCHEDULE_SUMMARY
            | Background::RECEIVE_UI_ACTION
            | Background::REPORT_UI_ACTION
    ) || crate::SESSION_OPERATIONS.contains(&capability)
        || crate::PROJECT_OPERATIONS.contains(&capability))
        || matches!(
            capability,
            "desktop.capabilities.get" | "desktop.sessions.open" | "desktop.models.capabilities"
        )
    {
        return None;
    }
    Some(format!(
        "background.host.{}",
        capability.strip_prefix("desktop.")?
    ))
}
fn host_action(permission: &str) -> Option<String> {
    let action = format!("desktop.{}", permission.strip_prefix("background.host.")?);
    host_permission(&action).map(|_| action)
}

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
    Project,
}

impl Background {
    /// Negotiate typed services with explicitly connected device plugins.
    pub const RESOLVE_SERVICES: &'static str = "background.services.resolve";
    /// Allow explicitly connected clients to bind this worker's service registrations.
    pub const BIND_SERVICES: &'static str = "background.services.bind";
    /// Allow native registration notifications and worker start/stop events on this device.
    pub const LIFECYCLE: &'static str = "background.lifecycle.observe";
    /// Allow an explicit, payload-free native signal to wake an on-demand device worker.
    pub const SIGNAL: &'static str = "background.activation.signal";
    /// Opt in to a finite automatic recovery budget for this device worker registration.
    pub const BOUNDED_RECOVERY: &'static str = "background.recovery.bounded";
    /// Apply a cumulative bridge quota and expose aggregate usage in worker metrics.
    pub const RUNTIME_QUOTA: &'static str = "background.runtime.quota";

    /// Read aggregate status only. This never grants node job control or access to payloads.
    pub const SCHEDULE_SUMMARY: &'static str = "desktop.schedules.summary";
    /// Worker-only subscription to explicit clicks on this plugin's runWorker contributions.
    pub const RECEIVE_UI_ACTION: &'static str = "desktop.receiveUiAction";

    /// Opt-in, invocation-scoped progress and terminal reports from a project worker.
    pub const REPORT_UI_ACTION: &'static str = "desktop.reportUiAction";

    #[must_use]
    pub fn project_actions(&self) -> Vec<String> {
        self.permissions
            .iter()
            .filter_map(|name| host_action(name))
            .collect()
    }
    pub(super) fn validate(
        &self,
        owner: &str,
        limits: Option<&crate::Limits>,
    ) -> Result<(), String> {
        let permissions: BTreeSet<_> = self.permissions.iter().map(String::as_str).collect();
        let actions = self.project_actions();
        if self.activation == Activation::Project
            && (actions.is_empty() || actions.len() + 1 != permissions.len())
        {
            return Err(
                "Project-only workers require background.run and explicit host actions".into(),
            );
        }
        if permissions.contains("background.host.tools.call")
            && limits
                .and_then(|l| l.direct_tools.as_ref())
                .is_none_or(Vec::is_empty)
        {
            return Err("Declare limits.directTools for worker tool calls".into());
        }
        if actions
            .iter()
            .any(|name| name.starts_with("desktop.secrets."))
            && limits
                .and_then(|l| l.domains.as_ref())
                .is_none_or(Vec::is_empty)
        {
            return Err("Declare limits.domains for worker credentials".into());
        }
        if (permissions.contains(Self::SIGNAL) && self.activation != Activation::OnDemand)
            || (permissions.contains(Self::RESOLVE_SERVICES)
                && !permissions.contains("background.services.call"))
            || (permissions.contains(Self::BIND_SERVICES)
                && !permissions.contains("background.services.provide"))
            || !permissions.contains("background.run")
            || ((permissions.contains("background.hooks.intercept")
                || permissions.contains("background.hooks.transform"))
                && !permissions.contains("background.hooks.observe"))
            || permissions.len() != self.permissions.len()
            || permissions.len() > 32
            || permissions.iter().any(|name| {
                !matches!(
                    *name,
                    "background.run"
                        | Self::RESOLVE_SERVICES
                        | Self::BIND_SERVICES
                        | Self::LIFECYCLE
                        | Self::SIGNAL
                        | Self::BOUNDED_RECOVERY
                        | Self::RUNTIME_QUOTA
                        | "background.hooks.observe"
                        | "background.hooks.transform"
                        | "background.hooks.intercept"
                        | "background.tools.provide"
                        | "background.services.provide"
                        | "background.services.call"
                        | "background.events.enqueue"
                        | "background.events.receive"
                        | "background.events.publish"
                        | "background.events.subscribe"
                ) && host_action(name).is_none()
                    && !name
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
        self.script(ENTRY)
    }
    #[must_use]
    pub fn project_script(&self) -> Option<&str> {
        if self
            .manifest()
            .background
            .as_ref()?
            .project_actions()
            .is_empty()
        {
            return None;
        }
        self.script(PROJECT_ENTRY)
    }
    pub(super) fn project_entry(&self) -> Result<Option<&'static str>, String> {
        if self
            .manifest()
            .background
            .as_ref()
            .is_none_or(|bg| bg.project_actions().is_empty())
        {
            return Ok(None);
        }
        self.project_script()
            .map(|_| Some(PROJECT_ENTRY))
            .ok_or_else(|| {
                "Worker host permissions require a UTF-8 background/project.js of at most 256 KiB"
                    .into()
            })
    }
    fn script(&self, path: &str) -> Option<&str> {
        let bytes = self.file(path)?;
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
            .filter(|bg| bg.activation != Activation::Project)
            .map(|_| {
                self.background_script()
                    .map(|_| ENTRY)
                    .ok_or_else(|| "Expected a UTF-8 background/main.js of at most 256 KiB".into())
            })
            .transpose()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn negotiation_requires_existing_direction_and_device_scope() {
        for (grant, required) in [
            (Background::RESOLVE_SERVICES, "background.services.call"),
            (Background::BIND_SERVICES, "background.services.provide"),
        ] {
            let mut worker = Background {
                activation: Activation::OnDemand,
                permissions: vec!["background.run".into(), grant.into()],
            };
            assert!(worker.validate("client", None).is_err());
            worker.permissions.push(required.into());
            worker.validate("client", None).unwrap();
            worker.activation = Activation::Project;
            assert!(worker.validate("client", None).is_err());
        }
    }

    #[test]
    fn device_runtime_grants_are_independent_and_closed_to_project_workers() {
        for grant in [
            Background::LIFECYCLE,
            Background::SIGNAL,
            Background::BOUNDED_RECOVERY,
            Background::RUNTIME_QUOTA,
        ] {
            let mut worker = Background {
                activation: Activation::OnDemand,
                permissions: vec!["background.run".into(), grant.into()],
            };
            worker.validate("example.worker", None).unwrap();
            assert!(worker.project_actions().is_empty());
            worker.activation = Activation::Startup;
            assert_eq!(
                worker.validate("example.worker", None).is_ok(),
                grant != Background::SIGNAL
            );
            worker.activation = Activation::Project;
            worker.permissions.push("background.host.state.get".into());
            assert!(worker.validate("example.worker", None).is_err());
            worker.activation = Activation::OnDemand;
            worker.permissions.remove(0);
            assert!(worker.validate("example.worker", None).is_err());
        }
    }

    #[test]
    fn worker_subscriptions_are_independent_and_do_not_grant_panel_actions() {
        for (action, permission) in [
            (
                Background::SCHEDULE_SUMMARY,
                "background.host.schedules.summary",
            ),
            (
                crate::OBSERVE_CORRELATED,
                "background.host.observeCorrelated",
            ),
            (
                Background::REPORT_UI_ACTION,
                "background.host.reportUiAction",
            ),
            (crate::OBSERVE_LIFECYCLE, "background.host.observeLifecycle"),
            (
                Background::RECEIVE_UI_ACTION,
                "background.host.receiveUiAction",
            ),
        ] {
            let worker = Background {
                activation: Activation::Project,
                permissions: vec!["background.run".into(), permission.into()],
            };
            worker.validate("example.worker", None).unwrap();
            assert_eq!(worker.project_actions(), [action]);
            assert_eq!(host_permission(action).as_deref(), Some(permission));
        }
        for action in [
            crate::TAKE_UI_ACTION,
            crate::READ_UI_ATTACHMENT,
            "desktop.observeInput",
            "desktop.models.capabilities",
        ] {
            assert_eq!(host_permission(action), None);
        }
        for action in [Background::RECEIVE_UI_ACTION, Background::REPORT_UI_ACTION] {
            assert!(!crate::PROJECT_OPERATIONS.contains(&action));
            assert!(!crate::SESSION_OPERATIONS.contains(&action));
        }
    }
}
