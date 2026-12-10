//! Runtime metrics and their portable formatting rules.

use serde_json::Value;
use std::collections::BTreeMap;
use work_core::{MessageBlock, RunProjection, ToolStatus};

// Epochs invalidate observations, not the lifetime of a same-scope write.
pub fn observation_matches(
    expected: (&str, Option<&str>, u64, u64),
    current: (&str, Option<&str>, u64, u64),
) -> bool {
    expected == current
}

fn number(source: Option<&Value>, keys: &[&str]) -> Option<f64> {
    let source = source?;
    keys.iter().find_map(|key| {
        [
            source.get(key),
            source.get("usage").and_then(|usage| usage.get(key)),
        ]
        .into_iter()
        .flatten()
        .filter_map(Value::as_f64)
        .find(|n| n.is_finite() && *n >= 0.0)
    })
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Metrics {
    pub input: Option<f64>,
    pub output: Option<f64>,
    pub cached: Option<f64>,
    pub writes: Option<f64>,
    pub uncached: Option<f64>,
    pub total: Option<f64>,
    pub cache_percent: Option<f64>,
    pub cost: Option<f64>,
    pub reasoning: Option<f64>,
    pub requests: Option<f64>,
    pub retries: Option<f64>,
    pub first_token_ms: Option<f64>,
    pub speed: Option<f64>,
    pub compactions: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FooterUsageSource {
    Session,
    LastRequest,
}

impl Metrics {
    // Session stats report an inclusive input count or its cached / uncached split.
    // Native assistant message usage, handled by turn(), lists cache tokens separately.
    pub fn session(source: Option<&Value>) -> Self {
        let mut metrics = Self::reported(source);
        metrics.uncached = number(source, &["uncachedTokens", "uncached_tokens"]);
        let raw_input = number(source, &["input"]);
        metrics.input = number(source, &["inputTokens", "input_tokens", "promptTokens"])
            .or_else(|| {
                metrics
                    .cached
                    .zip(metrics.uncached)
                    .map(|(cached, uncached)| cached + uncached)
            })
            .or_else(|| {
                // Some hosts embed native provider usage with all three input counters.
                let split =
                    raw_input? + number(source, &["cacheRead", "cache_read"])? + metrics.writes?;
                metrics
                    .total
                    .zip(metrics.output)
                    .is_none_or(|(total, output)| (split + output - total).abs() < 0.5)
                    .then_some(split)
            })
            .or(raw_input);
        metrics.finish(source);
        metrics
    }

    /// The Web footer prefers session counters. Old hosts may only report usage on messages.
    pub fn for_footer(self, history: &[Value]) -> (Self, FooterUsageSource) {
        if !self.has_token_usage() {
            for entry in history.iter().rev() {
                let message = entry.get("message").unwrap_or(entry);
                if message
                    .get("role")
                    .or_else(|| message.get("kind"))
                    .and_then(Value::as_str)
                    != Some("assistant")
                {
                    continue;
                }
                let usage = message.get("usage");
                let mut latest = Self::turn(usage);
                if latest.input.is_none() {
                    latest.input = number(
                        usage,
                        &["input", "inputTokens", "input_tokens", "promptTokens"],
                    )
                    .map(|input| {
                        input
                            + latest.cached.unwrap_or_default()
                            + latest.writes.unwrap_or_default()
                    });
                    latest.finish(usage);
                }
                if latest.has_token_usage() {
                    return (latest, FooterUsageSource::LastRequest);
                }
            }
        }
        (self, FooterUsageSource::Session)
    }

    // Only explicit settlement usage belongs here. No fallback to get_state.stats.
    pub fn turn(source: Option<&Value>) -> Self {
        let mut metrics = Self::reported(source);
        let input = number(
            source,
            &["inputTokens", "input_tokens", "input", "promptTokens"],
        );
        metrics.input = input
            .zip(metrics.cached)
            .zip(metrics.writes)
            .map(|((input, cached), writes)| input + cached + writes);
        metrics.uncached = input
            .zip(metrics.writes)
            .map(|(input, writes)| input + writes);
        metrics.finish(source);
        metrics
    }

    fn reported(source: Option<&Value>) -> Self {
        Self {
            output: number(
                source,
                &[
                    "outputTokens",
                    "output_tokens",
                    "output",
                    "completionTokens",
                ],
            ),
            cached: number(
                source,
                &[
                    "cachedTokens",
                    "cacheReadTokens",
                    "cache_read_tokens",
                    "cacheRead",
                    "cache_read",
                ],
            ),
            writes: number(
                source,
                &[
                    "cacheWriteTokens",
                    "cache_write_tokens",
                    "cacheWrite",
                    "cache_write",
                ],
            ),
            total: number(source, &["totalTokens", "total_tokens"]),
            cost: number(source, &["costTotal", "totalCost", "cost_total"])
                .or_else(|| number(source.and_then(|v| v.get("cost")), &["total"]))
                .or_else(|| number(source, &["cost"])),
            reasoning: number(source, &["reasoningTokens", "reasoning_tokens"]),
            requests: number(source, &["requests", "requestCount"]),
            retries: number(source, &["retries", "retryCount"]),
            first_token_ms: number(source, &["firstTokenMs", "first_token_ms"]),
            speed: number(source, &["tokensPerSecond", "tokens_per_second"]),
            compactions: number(source, &["compactionCount", "compactions"]),
            ..Self::default()
        }
    }

    fn finish(&mut self, source: Option<&Value>) {
        self.input = self.input.or_else(|| {
            self.total
                .zip(self.output)
                .filter(|(total, output)| total >= output)
                .map(|(total, output)| total - output)
                .filter(|input| self.cached.is_none_or(|cached| cached <= *input))
        });
        self.output = self.output.or_else(|| {
            self.total
                .zip(self.input)
                .filter(|(total, input)| total >= input)
                .map(|(total, input)| total - input)
        });
        self.total = self
            .total
            .or_else(|| self.input.zip(self.output).map(|(i, o)| i + o));
        self.cache_percent = number(source, &["cacheHitRatio", "cache_hit_ratio"])
            .filter(|ratio| *ratio <= 1.0)
            .map(|ratio| ratio * 100.0)
            .or_else(|| {
                self.cached
                    .zip(self.input)
                    .filter(|(c, i)| *i > 0.0 && c <= i)
                    .map(|(c, i)| c / i * 100.0)
            });
    }

    pub fn has_token_usage(&self) -> bool {
        [
            self.total,
            self.input,
            self.output,
            self.cached,
            self.writes,
        ]
        .into_iter()
        .flatten()
        .any(|value| value > 0.0)
    }

    /// Use message counters to fill gaps only when both sources account for the same total.
    pub fn fill_matching_message_totals(&mut self, messages: &Self) {
        if !self
            .total
            .zip(messages.total)
            .is_some_and(|(native, sum)| native > 0.0 && (native - sum).abs() < 0.5)
        {
            return;
        }
        self.input = self.input.or(messages.input);
        self.output = self.output.or(messages.output);
        self.cached = self.cached.or(messages.cached);
        self.writes = self.writes.or(messages.writes);
        self.cache_percent = self.cache_percent.or(messages.cache_percent);
    }

    /// A message sum is a lower bound on recorded usage for the session.
    pub fn undercounts(&self, messages: &Self) -> bool {
        if !self.has_token_usage() {
            return messages.has_token_usage();
        }
        match self.total.zip(messages.total) {
            Some((reported, loaded)) if reported < loaded => return true,
            Some((reported, loaded)) if reported > loaded => return false,
            _ => {}
        }
        [
            (self.input, messages.input),
            (self.output, messages.output),
            (self.cached, messages.cached),
            (self.writes, messages.writes),
        ]
        .into_iter()
        .any(|(reported, loaded)| reported.zip(loaded).is_some_and(|(a, b)| a < b))
    }
}

#[derive(Clone, Debug, Default)]
pub struct MessageUsage {
    metrics: Metrics,
    incomplete_input: bool,
}

impl MessageUsage {
    pub fn extend(&mut self, history: &[Value]) {
        for entry in history {
            let message = entry.get("message").unwrap_or(entry);
            if message
                .get("role")
                .or_else(|| message.get("kind"))
                .and_then(Value::as_str)
                != Some("assistant")
            {
                continue;
            }
            let usage = Metrics::turn(message.get("usage"));
            self.incomplete_input |= usage.input.is_none() || usage.cached.is_none();
            for (sum, value) in [
                (&mut self.metrics.input, usage.input),
                (&mut self.metrics.output, usage.output),
                (&mut self.metrics.cached, usage.cached),
                (&mut self.metrics.writes, usage.writes),
                (&mut self.metrics.total, usage.total),
            ] {
                if let Some(value) = value {
                    *sum = Some(sum.unwrap_or_default() + value);
                }
            }
        }
    }

    pub fn into_metrics(mut self) -> Metrics {
        self.metrics.cache_percent = self
            .metrics
            .cached
            .zip(self.metrics.input)
            .filter(|(cached, input)| !self.incomplete_input && *input > 0.0 && cached <= input)
            .map(|(cached, input)| cached / input * 100.0);
        self.metrics
    }
}

pub fn shown(value: Option<f64>) -> String {
    value.map_or_else(|| "—".into(), |n| format!("{n:.0}"))
}
pub fn tokens(value: Option<f64>) -> String {
    value.map_or_else(
        || "—".into(),
        |n| {
            if n >= 1_000_000.0 {
                format!("{:.1}M", (n / 100_000.0).round() / 10.0)
            } else if n >= 10_000.0 {
                format!("{:.0}k", (n / 1_000.0).round())
            } else if n >= 1000.0 {
                format!("{:.1}k", (n / 100.0).round() / 10.0)
            } else {
                format!("{n:.0}")
            }
        },
    )
}
pub fn grouped(value: Option<f64>) -> String {
    let Some(value) = value else {
        return "—".into();
    };
    let digits = format!("{value:.0}");
    let mut result = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            result.push(',');
        }
        result.push(ch);
    }
    result
}
pub fn percent(value: Option<f64>) -> String {
    value.map_or_else(|| "—".into(), |n| format!("{:.0}%", n.round()))
}
pub fn cost(value: Option<f64>) -> String {
    value.map_or_else(|| "—".into(), |n| format!("${n:.4}"))
}

pub fn compact_outcome_label(outcome: &str) -> &'static str {
    match outcome {
        "compacted" => "已完成",
        "declined" => "无需压缩",
        "aborted" => "已中止",
        "failed" => "失败",
        _ => "已结算（未知结果）",
    }
}

// Only stable call IDs from actual history/projection count as invocations.
// A result and its originating call are one invocation; configuration is ignored.
pub fn tool_counts(history: &[Value], projection: Option<&RunProjection>) -> (usize, usize) {
    let mut ids = BTreeMap::<String, bool>::new();
    for entry in history {
        let message = entry.get("message").unwrap_or(entry);
        let role = message.get("role").and_then(Value::as_str).unwrap_or("");
        if matches!(role, "tool" | "toolResult" | "tool_result") {
            if let Some(id) = message
                .get("toolCallId")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            {
                let failed = message
                    .get("isError")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                *ids.entry(id.into()).or_default() |= failed;
            }
        }
        if let Some(content) = message.get("content").and_then(Value::as_array) {
            for block in content {
                if matches!(
                    block.get("type").and_then(Value::as_str),
                    Some("toolCall" | "tool_call" | "tool_use")
                ) {
                    if let Some(id) = block
                        .get("id")
                        .or_else(|| block.get("toolCallId"))
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                    {
                        ids.entry(id.into()).or_default();
                    }
                }
            }
        }
    }
    if let Some(projection) = projection {
        for block in &projection.blocks {
            if let MessageBlock::ToolCall { id, status, .. } = block {
                if !id.is_empty() {
                    *ids.entry(id.clone()).or_default() |= *status == ToolStatus::Failed;
                }
            }
        }
    }
    (ids.len(), ids.values().filter(|failed| **failed).count())
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CompactResult {
    pub outcome: String,
    pub summary: Option<String>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Context {
    pub tokens: Option<f64>,
    pub window: Option<f64>,
    pub percent: Option<f64>,
    pub threshold: Option<f64>,
    pub estimated: bool,
}
impl Context {
    pub fn reported(source: Option<&Value>) -> Self {
        let tokens = number(source, &["tokens"]);
        let reported_window = number(source, &["window", "contextWindow", "context_window"]);
        let window = reported_window.filter(|window| *window > 0.0);
        let percent = if reported_window == Some(0.0) {
            None
        } else {
            tokens
                .zip(window)
                .map(|(tokens, window)| tokens / window * 100.0)
                .filter(|ratio| ratio.is_finite())
                .or_else(|| number(source, &["percent"]))
        };
        Self {
            tokens,
            window,
            percent,
            threshold: number(source, &["threshold"]),
            estimated: source
                .and_then(|value| value.get("estimated"))
                .and_then(Value::as_bool)
                == Some(true)
                || number(source, &["trailingTokens"]).is_some_and(|tokens| tokens > 0.0),
        }
    }

    pub fn percent_for(&self, tokens: Option<f64>) -> Option<f64> {
        tokens
            .zip(self.window.filter(|window| *window > 0.0))
            .map(|(tokens, window)| tokens / window * 100.0)
            .filter(|percent| percent.is_finite() && *percent >= 0.0)
    }

    /// Estimate context from the latest provider usage only when the host did not report it.
    #[must_use]
    pub fn with_measured_fallback(mut self, measured: Option<f64>) -> Self {
        if self.tokens.is_none() && self.percent.is_none() && measured.is_some() {
            self.tokens = measured;
            self.percent = self.percent_for(measured);
            self.estimated = true;
        }
        self
    }

    /// The last successful provider measurement in the uncompressed tail.
    pub fn last_measured(history: &[Value]) -> Option<f64> {
        for entry in history.iter().rev() {
            let message = entry.get("message").unwrap_or(entry);
            let role = message
                .get("role")
                .or_else(|| message.get("kind"))
                .and_then(Value::as_str);
            match role {
                Some("compaction" | "compactionSummary") => break,
                Some("assistant") => {
                    let stop = message
                        .get("stopReason")
                        .or_else(|| message.get("stop_reason"));
                    if matches!(stop.and_then(Value::as_str), Some("aborted" | "error")) {
                        continue;
                    }
                    let usage = Metrics::turn(message.get("usage"));
                    let measured = usage.total.filter(|tokens| *tokens > 0.0).or_else(|| {
                        usage
                            .input
                            .zip(usage.output)
                            .map(|(input, output)| input + output)
                    });
                    if let Some(tokens) =
                        measured.filter(|tokens| *tokens > 0.0 && tokens.is_finite())
                    {
                        return Some(tokens);
                    }
                }
                _ => {}
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn footer_matches_web_session_totals_then_the_latest_reported_message() {
        let history = [
            json!({"role":"assistant","usage":{"input":10,"output":20,"cacheRead":0,"totalTokens":30}}),
            json!({"message":{"role":"assistant","usage":{"input":1530,"output":1182,"cacheRead":158_208,"cacheWrite":0,"totalTokens":160_920}}}),
            json!({"role":"assistant","usage":{"input":0,"output":0,"totalTokens":0}}),
            json!({"role":"toolResult","usage":{"totalTokens":900_000}}),
        ];
        for stats in [
            json!({"cachedTokens":800,"uncachedTokens":200,"totalTokens":1050}),
            json!({"inputTokens":1000,"outputTokens":50,"cachedTokens":800,"cacheWrite":10}),
            json!({"promptTokens":1000,"completionTokens":50,"cachedTokens":800}),
            json!({"usage":{"input":190,"output":50,"cacheRead":800,"cacheWrite":10,"totalTokens":1050}}),
        ] {
            let (metrics, source) = Metrics::session(Some(&stats)).for_footer(&history);
            assert_eq!(source, FooterUsageSource::Session);
            assert_eq!((metrics.input, metrics.output), (Some(1000.0), Some(50.0)));
            assert_eq!(metrics.cache_percent, Some(80.0));
        }
        let (metrics, source) =
            Metrics::session(Some(&json!({"totalTokens":0}))).for_footer(&history);
        assert_eq!(source, FooterUsageSource::LastRequest);
        assert_eq!(
            (metrics.input, metrics.output),
            (Some(159_738.0), Some(1182.0))
        );
        assert_eq!(percent(metrics.cache_percent), "99%");
        assert_eq!(Metrics::default().for_footer(&[]).0.cache_percent, None);
        assert_eq!(tokens(Some(1_250_000.0)), "1.3M");
        assert_eq!(percent(Some(62.5)), "63%");
        assert_eq!(tokens(Some(159_738.0)), "160k");
    }

    #[test]
    fn current_context_uses_token_counts_and_marks_estimated_tail() {
        let context = Context::reported(Some(&json!({
            "tokens": 101_500, "window": 100_000, "percent": 99.0,
            "estimated": false, "trailingTokens": 400,
        })));
        assert_eq!(context.tokens, Some(101_500.0));
        assert_eq!(context.window, Some(100_000.0));
        assert!(
            context
                .percent
                .is_some_and(|percent| (percent - 101.5).abs() < 1e-9)
        );
        assert!(context.estimated);
        assert_eq!(context.percent_for(Some(10_000.0)), Some(10.0));
        assert_eq!(context.percent_for(None), None);

        let context = Context::reported(Some(&json!({"tokens": 120, "window": 0, "percent": 0})));
        assert_eq!(context.tokens, Some(120.0));
        assert_eq!(context.window, None);
        assert_eq!(context.percent, None);
        assert_eq!(context.percent_for(Some(10.0)), None);
    }

    #[test]
    fn footer_prefers_current_context_and_marks_last_request_as_fallback() {
        let reported = Context::reported(Some(&json!({"tokens": 1800, "window": 10000})));
        let context = reported.clone().with_measured_fallback(Some(9000.0));
        assert_eq!(context, reported);
        assert_eq!(context.percent, Some(18.0));

        let window_only = Context::reported(Some(&json!({"window": 10000})));
        let fallback = window_only.clone().with_measured_fallback(Some(9000.0));
        assert_eq!(fallback.tokens, Some(9000.0));
        assert_eq!(fallback.percent, Some(90.0));
        assert!(fallback.estimated);
        let percent_only = Context::reported(Some(&json!({"window": 10000, "percent": 18})));
        assert_eq!(
            percent_only.clone().with_measured_fallback(Some(9000.0)),
            percent_only
        );
        let size_only = Context::default().with_measured_fallback(Some(9000.0));
        assert_eq!(size_only.tokens, Some(9000.0));
        assert_eq!(size_only.percent, None);
        assert_eq!(
            window_only.clone().with_measured_fallback(None),
            window_only
        );
    }

    #[test]
    fn measured_context_ignores_failed_requests_and_prior_compaction_history() {
        let mut history = vec![
            json!({"role":"assistant", "usage":{"totalTokens": 90_000}}),
            json!({"role":"compaction"}),
            json!({"role":"assistant", "usage":{"totalTokens": 0, "input": 10, "output": 5, "cacheRead": 20, "cacheWrite": 3}}),
            json!({"role":"assistant", "stopReason":"aborted", "usage":{"totalTokens": 45}}),
            json!({"role":"toolResult", "usage":{"totalTokens": 10}}),
        ];
        assert_eq!(Context::last_measured(&history), Some(38.0));
        history.remove(2);
        assert_eq!(Context::last_measured(&history), None);
    }

    #[test]
    fn message_usage_detects_incomplete_native_totals() {
        let mut messages = MessageUsage::default();
        messages.extend(&[json!({"role":"assistant", "usage": {
            "input": 10, "output": 5, "cacheRead": 20, "cacheWrite": 3, "totalTokens": 38,
        }})]);
        let messages = messages.into_metrics();
        let reported = |cached, uncached, total| {
            Metrics::session(Some(&json!({
                "cachedTokens": cached, "uncachedTokens": uncached, "totalTokens": total,
            })))
        };
        assert!(reported(0, 0, 0).undercounts(&messages));
        assert!(reported(12, 8, 22).undercounts(&messages));
        assert!(!reported(20, 13, 38).undercounts(&messages));
        assert!(!reported(25, 17, 50).undercounts(&messages));
        assert!(!reported(12, 8, 50).undercounts(&messages));
    }

    #[test]
    fn message_counters_only_supplement_matching_runtime_totals() {
        let mut usage = MessageUsage::default();
        usage.extend(&[json!({"role":"assistant","usage": {
            "input": 10, "output": 5, "cacheRead": 20, "cacheWrite": 3, "totalTokens": 38,
        }})]);
        let usage = usage.into_metrics();
        let runtime = |total| {
            Metrics::session(Some(&json!({
                "cachedTokens": 20, "uncachedTokens": 13, "totalTokens": total,
                "costTotal": 0.1,
            })))
        };
        let mut matching = runtime(38);
        matching.fill_matching_message_totals(&usage);
        assert_eq!(matching.writes, Some(3.0));
        assert_eq!(matching.input, Some(33.0));
        assert_eq!(matching.output, Some(5.0));
        assert_eq!(matching.cost, Some(0.1));

        let mut larger = runtime(50);
        larger.fill_matching_message_totals(&usage);
        assert_eq!(larger.writes, None);
        assert_eq!(larger.output, Some(17.0));
    }

    #[test]
    fn input_can_be_recovered_from_total_and_output_without_guessing_cache() {
        let source = json!({"output": null, "usage": {"totalTokens": 125, "output": 25}});
        let metrics = Metrics::turn(Some(&source));
        assert_eq!(metrics.input, Some(100.0));
        assert_eq!(metrics.output, Some(25.0));
        assert_eq!(metrics.cached, None);
        assert_eq!(metrics.cache_percent, None);

        let source = json!({"totalTokens": 125, "output": 25, "cacheRead": 101});
        assert_eq!(Metrics::turn(Some(&source)).input, None);
    }
}
