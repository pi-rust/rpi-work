//! In-memory receipts scoped to one project worker and one subscription.
use super::*;
use serde::Deserialize;
use uuid::Uuid;

const MAX_PENDING: usize = 8;
const REPORT_TIMEOUT: Duration = Duration::from_secs(5 * 60);
const MAX_PERCENT: u8 = 100;
const INVALID: &str = "invalid_ui_action_report";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Subscription {
    subscribe: bool,
    #[serde(default)]
    track: bool,
}

#[derive(Deserialize)]
#[serde(
    tag = "status",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Report {
    Progress { invocation_id: String, progress: u8 },
    Completed { invocation_id: String },
    Failed { invocation_id: String },
    Cancelled { invocation_id: String },
}

#[derive(Default, PartialEq, Eq)]
enum Cancellation {
    #[default]
    Available,
    Checking,
    Requested,
}

struct Pending {
    id: String,
    action: String,
    slot: UiSlot,
    instance: Option<String>,
    progress: Option<u8>,
    cancellation: Cancellation,
    _timeout: Task<()>,
}

#[derive(Default)]
pub(super) struct Actions {
    pub(super) generation: Arc<()>,
    pub(super) busy: bool,
    pub(super) last: Option<Receipt>,
    tracked: bool,
    pending: Vec<Pending>,
}

impl Actions {
    pub(super) fn subscribe(args: Value, record: &Record) -> Result<Option<Self>, String> {
        let Subscription { subscribe, track } =
            serde_json::from_value(args).map_err(|_| "invalid_ui_action_subscription")?;
        // The receive admission holds the registry lock and checks the full grant set,
        // manifest and worker revision. Do not acquire a second lock inside it.
        if track
            && (!subscribe
                || !work_plugin_api::host_permission(REPORT_UI_ACTION).is_some_and(|grant| {
                    record.inspector_grants.contains(&grant)
                        && record
                            .manifest
                            .background
                            .as_ref()
                            .is_some_and(|bg| bg.permissions.contains(&grant))
                }))
        {
            return Err("ui_action_tracking_unavailable".into());
        }
        Ok(subscribe.then(|| Self {
            tracked: track,
            ..Self::default()
        }))
    }

    pub(super) fn at_capacity(&self) -> bool {
        self.pending.len() >= MAX_PENDING
    }

    pub(super) fn duplicate(&self, action: &str, slot: UiSlot, instance: Option<&str>) -> bool {
        self.pending
            .iter()
            .any(|p| p.action == action && p.slot == slot && p.instance.as_deref() == instance)
    }

    pub(super) fn enqueue(
        &mut self,
        binding: &Binding,
        action: &str,
        slot: UiSlot,
        instance: Option<&str>,
        cx: &mut Context<Shell>,
    ) -> Receipt {
        let mut value = json!({"action":action,"slot":slot,"instance":instance});
        if !self.tracked {
            return Receipt::enqueue(&binding.events, value);
        }
        let id = Uuid::new_v4().to_string();
        value["invocationId"] = json!(id);
        let receipt = Receipt::enqueue(&binding.events, value);
        if receipt == Receipt::Queued {
            let plugin = binding.owner.plugin.clone();
            let generation = self.generation.clone();
            let invocation = id.clone();
            let timer = cx.background_executor().timer(REPORT_TIMEOUT);
            let timeout = cx.spawn(async move |shell, cx| {
                timer.await;
                let _ = shell.update(cx, |shell, cx| {
                    if let Some(actions) = shell.current_actions_mut(&plugin, &generation)
                        && actions.expire(&invocation)
                    {
                        Receipt::Unknown.notify(&plugin, shell, cx);
                        cx.notify();
                    }
                });
            });
            self.pending.push(Pending {
                id,
                action: action.into(),
                slot,
                instance: instance.map(str::to_owned),
                progress: None,
                cancellation: Cancellation::Available,
                _timeout: timeout,
            });
        }
        receipt
    }

    fn expire(&mut self, id: &str) -> bool {
        let Some(index) = self.pending.iter().position(|p| p.id == id) else {
            return false;
        };
        self.pending.remove(index);
        self.last = Some(Receipt::Unknown);
        true
    }

    pub(super) fn report(&mut self, args: Value) -> Result<Receipt, String> {
        let report: Report = serde_json::from_value(args).map_err(|_| INVALID)?;
        let (id, receipt) = match report {
            Report::Progress {
                invocation_id,
                progress,
            } => {
                let item = self
                    .pending
                    .iter_mut()
                    .find(|p| p.id == invocation_id)
                    .ok_or(INVALID)?;
                if progress > MAX_PERCENT
                    || item.progress.is_some_and(|old| progress <= old)
                    || item.cancellation == Cancellation::Requested
                {
                    return Err(INVALID.into());
                }
                item.progress = Some(progress);
                self.last = Some(Receipt::Progress);
                return Ok(Receipt::Progress);
            }
            Report::Completed { invocation_id } => (invocation_id, Receipt::Completed),
            Report::Failed { invocation_id } => (invocation_id, Receipt::Failed),
            Report::Cancelled { invocation_id } => (invocation_id, Receipt::Cancelled),
        };
        let index = self
            .pending
            .iter()
            .position(|p| p.id == id)
            .ok_or(INVALID)?;
        if receipt == Receipt::Cancelled
            && self.pending[index].cancellation != Cancellation::Requested
        {
            return Err(INVALID.into());
        }
        self.pending.remove(index);
        self.last = Some(receipt);
        Ok(receipt)
    }
}

impl Shell {
    fn live_actions(&self, plugin: &str) -> Option<&Actions> {
        let run = self.plugin_ui.workers.get(plugin)?;
        if !run.binding.live(self, &run.token) {
            return None;
        }
        run.actions.as_ref().filter(|a| a.tracked)
    }

    fn current_actions_mut(&mut self, plugin: &str, generation: &Arc<()>) -> Option<&mut Actions> {
        if !Arc::ptr_eq(generation, &self.live_actions(plugin)?.generation) {
            return None;
        }
        self.plugin_ui.workers.get_mut(plugin)?.actions.as_mut()
    }

    pub(in crate::shell::desktop_plugins::ui) fn tracked_worker_action_count(
        &self,
        plugin: &str,
    ) -> Option<usize> {
        Some(self.live_actions(plugin)?.pending.len())
    }

    pub(in crate::shell) fn pending_worker_actions<'a>(
        &'a self,
        id: &str,
    ) -> impl Iterator<Item = (&'a str, &'a str, Option<u8>, bool)> {
        self.live_actions(id)
            .into_iter()
            .flat_map(|a| a.pending.iter())
            .map(|p| {
                (
                    p.id.as_str(),
                    p.action.as_str(),
                    p.progress,
                    p.cancellation == Cancellation::Available,
                )
            })
    }

    #[cfg(all(test, feature = "ui-tests"))]
    pub(in crate::shell) fn pending_worker_action(&self, id: &str) -> Option<(String, Option<u8>)> {
        let pending = self
            .live_actions(id)?
            .pending
            .iter()
            .find(|p| p.cancellation == Cancellation::Available)?;
        Some((pending.id.clone(), pending.progress))
    }

    pub(in crate::shell) fn cancel_worker_action(
        &mut self,
        id: &str,
        invocation: &str,
        cx: &mut Context<Self>,
    ) {
        let Some(run) = self.plugin_ui.workers.get(id) else {
            return;
        };
        let binding = run.binding.clone();
        let token = run.token.clone();
        let Some(actions) = self.live_actions(id) else {
            return;
        };
        let generation = actions.generation.clone();
        let Some(pending) = self.current_actions_mut(id, &generation).and_then(|a| {
            a.pending
                .iter_mut()
                .find(|p| p.id == invocation && p.cancellation == Cancellation::Available)
        }) else {
            return;
        };
        pending.cancellation = Cancellation::Checking;
        let invocation = pending.id.clone();
        let executor = cx.background_executor().clone();
        cx.notify();
        cx.spawn(async move |shell, cx| {
            let record = binding.record.clone();
            let grant = executor
                .spawn(async move { Store::admit_project_call(&record, REPORT_UI_ACTION) })
                .await;
            let _ = shell.update(cx, |shell, cx| {
                let plugin = &binding.owner.plugin;
                if !binding.live(shell, &token) {
                    return;
                }
                let Some(actions) = shell.current_actions_mut(plugin, &generation) else {
                    return;
                };
                let Some(pending) = actions
                    .pending
                    .iter_mut()
                    .find(|p| p.id == invocation && p.cancellation == Cancellation::Checking)
                else {
                    return;
                };
                let receipt = if grant.is_err() {
                    shell.plugin_ui.workers.remove(plugin);
                    Receipt::CancelUndelivered
                } else if binding.emit("uiActionCancel", json!({"invocationId":invocation})) {
                    pending.cancellation = Cancellation::Requested;
                    actions.last = Some(Receipt::CancelRequested);
                    Receipt::CancelRequested
                } else {
                    pending.cancellation = Cancellation::Available;
                    actions.last = Some(Receipt::CancelUndelivered);
                    Receipt::CancelUndelivered
                };
                receipt.notify(plugin, shell, cx);
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SLOT: UiSlot = UiSlot::WorkspaceTitlebarActions;
    fn fixture() -> Actions {
        let mut actions = Actions {
            tracked: true,
            ..Actions::default()
        };
        actions.pending.push(Pending {
            id: Uuid::new_v4().to_string(),
            action: "run".into(),
            slot: SLOT,
            instance: Some("target".into()),
            progress: None,
            cancellation: Cancellation::Available,
            _timeout: Task::ready(()),
        });
        actions
    }

    #[test]
    fn reports_are_bounded_monotone_and_single_use() {
        let mut actions = fixture();
        let id = actions.pending[0].id.clone();
        assert!(actions.duplicate("run", SLOT, Some("target")));
        assert!(!actions.duplicate("run", SLOT, Some("other")));
        let progress =
            |percent: Value| json!({"status":"progress","invocationId":id,"progress":percent});
        for percent in [0, 42, 100] {
            assert_eq!(
                actions.report(progress(json!(percent))).unwrap(),
                Receipt::Progress
            );
        }
        for percent in [
            json!(-1),
            json!(99),
            json!(100),
            json!(101),
            json!(1.5),
            json!("1"),
            Value::Null,
        ] {
            assert!(actions.report(progress(percent)).is_err());
        }
        for invalid in [
            json!({"invocationId":id,"status":"unknown"}),
            json!({"invocationId":id,"status":"completed","progress":100}),
            json!({"invocationId":id,"status":"failed","text":"private"}),
            json!({"invocationId":id,"status":"cancelled"}),
            json!({"invocationId":"foreign","status":"failed"}),
        ] {
            assert_eq!(actions.report(invalid).unwrap_err(), INVALID);
        }
        assert_eq!(actions.pending[0].progress, Some(100));
        let complete = json!({"invocationId":id,"status":"completed"});
        assert_eq!(
            actions.report(complete.clone()).unwrap(),
            Receipt::Completed
        );
        assert!(actions.report(complete).is_err());
        assert!(!actions.expire(&id));
        assert_eq!(actions.last, Some(Receipt::Completed));
        assert!(!actions.duplicate("run", SLOT, Some("target")));
    }

    #[test]
    fn cancellation_and_timeout_cannot_overwrite_a_terminal_receipt() {
        let mut actions = fixture();
        actions.pending[0].cancellation = Cancellation::Checking;
        let id = actions.pending[0].id.clone();
        let failed = json!({"invocationId":id,"status":"failed"});
        assert_eq!(actions.report(failed.clone()).unwrap(), Receipt::Failed);
        assert!(actions.pending.is_empty());
        let mut replacement = fixture();
        assert!(replacement.report(failed).is_err());
        assert!(!replacement.expire(&id));
        replacement.pending[0].cancellation = Cancellation::Requested;
        let id = replacement.pending[0].id.clone();
        assert!(
            replacement
                .report(json!({"invocationId":id,"status":"progress","progress":1}))
                .is_err()
        );
        assert!(replacement.expire(&id));
        assert!(
            replacement
                .report(json!({"invocationId":id,"status":"cancelled"}))
                .is_err()
        );
        assert_eq!(replacement.last, Some(Receipt::Unknown));
        assert!(replacement.pending.is_empty());
    }
}
