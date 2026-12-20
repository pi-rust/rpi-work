//! Per-registration timing data. Never retain arguments, result bodies or error details.
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct Metrics {
    count: u64,
    errors: u64,
    total: Duration,
    peak: Duration,
    history: VecDeque<Value>,
}
impl Metrics {
    pub fn record(&mut self, kind: &str, started: Instant, success: bool) {
        let elapsed = started.elapsed();
        self.count = self.count.saturating_add(1);
        self.errors = self.errors.saturating_add(u64::from(!success));
        self.total = self.total.saturating_add(elapsed);
        self.peak = self.peak.max(elapsed);
        if self.history.len() == 64 {
            self.history.pop_front();
        }
        self.history.push_back(json!({"sequence":self.count,"operation":kind,"elapsedUs":elapsed.as_micros(),"success":success}));
    }
    pub fn snapshot(&self) -> Value {
        json!({"calls":self.count,"errors":self.errors,"totalUs":self.total.as_micros(),"peakUs":self.peak.as_micros(),"recent":self.history})
    }
}
