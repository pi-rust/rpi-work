//! Device-worker policies live for one approved registration, across process replacement.
use super::{Duration, Instant, Manager, Value, Worker, json};
use work_plugin_api::Background;

const RESTART_LIMIT: u32 = 2;
const WINDOW: Duration = Duration::from_secs(60);
const BRIDGE_LIMIT: u32 = 128;

/// Host-only registration notifications. The caller binds these to a committed install
/// or update, or to a confirmed removal action immediately before changing the store.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lifecycle {
    /// Notify the new installation once the archive and grants are committed.
    Installed,
    /// Notify the replacement registration after the update commits.
    Updated,
    /// Notify a running worker before disabling it. Never delay revocation on failure.
    BeforeDisable,
    /// Notify a running worker before removal. Never start a process to clean up.
    BeforeUninstall,
}

impl Lifecycle {
    fn name(self) -> &'static str {
        match self {
            Self::Installed => "installed",
            Self::Updated => "updated",
            Self::BeforeDisable => "beforeDisable",
            Self::BeforeUninstall => "beforeUninstall",
        }
    }
}

pub(super) struct Quota {
    start: Instant,
    used: u32,
    rejected: u64,
}

impl Quota {
    pub fn new() -> Self {
        Self {
            start: Instant::now(),
            used: 0,
            rejected: 0,
        }
    }

    fn roll(&mut self, now: Instant) {
        if now.duration_since(self.start) >= WINDOW {
            self.start = now;
            self.used = 0;
        }
    }

    pub fn admit(&mut self, now: Instant) -> bool {
        self.roll(now);
        if self.used >= BRIDGE_LIMIT {
            self.rejected = self.rejected.saturating_add(1);
            return false;
        }
        self.used += 1;
        true
    }
}

impl Worker {
    // Only bounded recovery consumes restart attempts. Let the last replacement
    // run normally until it fails, then require an explicit restart.
    pub(super) fn recovery_exhausted(&self) -> bool {
        self.restarts >= RESTART_LIMIT
    }

    pub(super) fn metrics_snapshot(&mut self) -> Value {
        let mut value = self.metrics.snapshot();
        if let Some(quota) = &mut self.quota {
            quota.roll(Instant::now());
            value["resourceUsage"] = json!({
                "windowSeconds": WINDOW.as_secs(), "bridgeLimit": BRIDGE_LIMIT,
                "bridgeUsed": quota.used, "rejected": quota.rejected,
            });
        }
        if self
            .record
            .inspector_grants
            .contains(Background::BOUNDED_RECOVERY)
        {
            value["recovery"] = json!({
                "limit": RESTART_LIMIT, "attempts": self.restarts,
                "pending": self.recovery_pending && !self.recovery_exhausted(),
                "exhausted": self.recovery_exhausted(),
            });
        }
        value
    }

    pub(super) fn should_start(&mut self, startup: bool) -> bool {
        if !self
            .record
            .inspector_grants
            .contains(Background::BOUNDED_RECOVERY)
        {
            return startup;
        }
        if !self.recovery_pending {
            return startup && self.failures == 0;
        }
        if self.recovery_exhausted() {
            return false;
        }
        self.restarts += 1;
        self.recovery_pending = false;
        true
    }
}

impl Manager {
    pub(super) fn native_metrics(&mut self, id: &str) -> Result<Value, String> {
        // Hold the registration lock across the OS read. The supervisor checks
        // the caller's revision and safe epoch again before replying.
        let _admission = self.authorize(id, "background.run")?;
        let worker = self.workers.get_mut(id).ok_or("Missing worker")?;
        let mut metrics = worker.metrics_snapshot();
        metrics["processUsage"] = super::process::usage(worker.process.as_mut());
        Ok(metrics)
    }

    pub(super) async fn shutdown(
        &mut self,
        id: &str,
        event: Option<Lifecycle>,
    ) -> Result<(), String> {
        let Some(worker) = self.workers.get(id).filter(|w| w.process.is_some()) else {
            return Ok(());
        };
        let lifecycle = worker
            .record
            .inspector_grants
            .contains(Background::LIFECYCLE);
        let message =
            json!({"kind":"shutdown", "lifecycle":lifecycle, "input":event.map(Lifecycle::name)});
        let result = self.dispatch(id, message).await;
        if let Some(worker) = self.workers.get_mut(id) {
            worker.clear();
            worker.recovery_pending = false;
        }
        result.map(drop)
    }

    pub(super) async fn signal(&mut self, id: &str) -> Result<(), String> {
        drop(self.authorize(id, Background::SIGNAL)?);
        self.activate(id).await?;
        drop(self.authorize(id, Background::SIGNAL)?);
        self.dispatch(id, json!({"kind":"signal"})).await?;
        Ok(())
    }

    pub(super) async fn lifecycle(&mut self, id: &str, event: Lifecycle) -> Result<(), String> {
        drop(self.authorize(id, Background::LIFECYCLE)?);
        let worker = self.workers.get_mut(id).ok_or("Worker unavailable")?;
        match event {
            Lifecycle::Installed | Lifecycle::Updated => {
                if worker.notified || worker.record.worker_revision != self.revision {
                    return Err("Stale or duplicate worker installation event".into());
                }
                worker.notified = true;
                self.activate(id).await?;
                drop(self.authorize(id, Background::LIFECYCLE)?);
                self.dispatch(id, json!({"kind":"lifecycle", "input":event.name()}))
                    .await?;
            }
            Lifecycle::BeforeDisable | Lifecycle::BeforeUninstall => {
                worker.stopped = true;
                worker.recovery_pending = false;
                self.shutdown(id, Some(event)).await?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quota_counts_rejected_operations_and_resets_at_the_window_boundary() {
        let mut quota = Quota::new();
        let start = quota.start;
        for _ in 0..BRIDGE_LIMIT {
            assert!(quota.admit(start));
        }
        assert!(!quota.admit(start + WINDOW - Duration::from_nanos(1)));
        assert!(quota.admit(start + WINDOW));
        assert_eq!((quota.used, quota.rejected), (1, 1));
    }
}
