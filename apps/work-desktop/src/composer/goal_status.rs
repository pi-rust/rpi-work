//! The detail view uses the same branch checkpoint as the composer strip.
use super::{Clock, Goal, Shell, Status};
use gpui::{Div, Entity, FontWeight, div, prelude::*};

fn local_time(ms: u64) -> Option<String> {
    let instant = chrono::DateTime::from_timestamp_millis(i64::try_from(ms).ok()?)?;
    Some(
        instant
            .with_timezone(&chrono::Local)
            .format("%Y-%m-%d %H:%M:%S")
            .to_string(),
    )
}

fn budget(used: Option<impl ToString>, limit: Option<impl ToString>, unlimited: &str) -> String {
    let used = used.map_or_else(|| "—".into(), |n| n.to_string());
    let limit = limit.map_or_else(|| unlimited.to_owned(), |n| n.to_string());
    format!("{used} / {limit}")
}

impl Shell {
    pub(super) fn goal_status_detail(&self, goal: &Goal) -> Option<String> {
        let detail = match goal.display_status() {
            Status::Waiting | Status::UsageLimited => {
                let wait = goal.waiting.as_ref()?;
                // Provider failures may contain raw response bodies or secrets.
                if wait.kind == "provider" {
                    return Some(self.tr(
                        "模型请求失败，自动续跑已暂停。服务恢复后可点击「继续目标」。",
                        "The model request failed. Choose Resume goal when the provider is available.",
                    ).to_owned());
                }
                if wait.kind == "usage" {
                    return Some(
                        self.tr(
                            "模型用量受限，请检查可用额度。",
                            "Check the provider's available quota.",
                        )
                        .to_owned(),
                    );
                }
                let reason = wait.reason.trim();
                return (!reason.is_empty()).then(|| reason.to_owned());
            }
            Status::Paused => match goal.safety_pause_cause.as_deref()? {
                "no_progress" => self.tr(
                    "连续多轮没有进展，已自动暂停。",
                    "Paused after repeated turns without progress.",
                ),
                "continuation_limit" => self.tr(
                    "已达到自动续跑的安全上限。",
                    "The automatic continuation safety limit was reached.",
                ),
                _ => return None,
            },
            Status::BudgetLimited
                if goal
                    .turns_used
                    .zip(goal.max_turns)
                    .is_some_and(|(used, max)| used >= max) =>
            {
                self.tr(
                    "已达到轮次上限。提高或清除上限后可继续。",
                    "Turn limit reached. Raise or clear it before resuming.",
                )
            }
            Status::BudgetLimited
                if !goal.usage_unavailable
                    && goal
                        .tokens_used
                        .zip(goal.token_budget)
                        .is_some_and(|(used, max)| used >= max) =>
            {
                self.tr("已用完 Token 预算。", "Token budget exhausted.")
            }
            _ => return None,
        };
        Some(detail.to_owned())
    }

    pub(super) fn goal_status_card(&self, goal: &Goal, clock: &Entity<Clock>) -> Div {
        let p = self.palette;
        let color = match goal.display_status() {
            Status::Active | Status::Complete => p.success,
            Status::Waiting => p.info,
            Status::Paused => p.muted,
            Status::Blocked | Status::BudgetLimited | Status::UsageLimited => p.warning,
        };
        let row = |label: &'static str| {
            div()
                .flex()
                .items_center()
                .justify_between()
                .flex_wrap()
                .gap_x_2()
                .child(self.text(label, 13., p.muted))
        };
        let metric = |label, value: String| row(label).child(self.text(value, 13., p.text));
        let unlimited = self.tr("不限", "Unlimited");
        let wake = goal
            .waiting
            .as_ref()
            .filter(|_| {
                matches!(
                    goal.display_status(),
                    Status::Waiting | Status::UsageLimited
                )
            })
            .and_then(|wait| wait.deadline_ms);
        div()
            .debug_selector(|| "goal-status-card".into())
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded_lg()
            .bg(p.subtle)
            .child(
                row(self.tr("目标状态", "Goal status")).child(
                    self.text(
                        self.goal_status_label(goal.display_status(), true)
                            .unwrap_or_default(),
                        14.,
                        color,
                    )
                    .font_weight(FontWeight::SEMIBOLD),
                ),
            )
            .when_some(self.goal_status_detail(goal), |card, detail| {
                card.child(
                    self.text(detail, 13., p.text)
                        .debug_selector(|| "goal-status-detail".into()),
                )
            })
            .when_some(wake.and_then(local_time), |card, time| {
                card.child(metric(self.tr("计划唤醒", "Scheduled wake"), time))
            })
            .child(div().h(gpui::px(1.)).bg(p.divider))
            .child(metric(
                self.tr("已用轮次", "Turns used"),
                budget(
                    goal.turns_used,
                    goal.max_turns,
                    self.tr("未设总上限", "No total limit"),
                ),
            ))
            .when_some(goal.automatic_turns, |card, turns| {
                card.child(metric(
                    self.tr("自动续跑轮次", "Automatic turns"),
                    turns.to_string(),
                ))
            })
            .child(metric(
                self.tr("已用 Token", "Tokens used"),
                budget(
                    goal.tokens_used.filter(|_| !goal.usage_unavailable),
                    goal.token_budget,
                    unlimited,
                ),
            ))
            .when(goal.usage_unavailable, |card| {
                card.child(self.text(
                    self.tr(
                        "节点未报告用量，无法执行 Token 预算。",
                        "This node does not report usage. The token budget cannot be enforced.",
                    ),
                    12.,
                    p.warning,
                ))
            })
            .when(goal.elapsed(0).is_some(), |card| {
                card.child(row(self.tr("运行时长", "Active time")).child(clock.clone()))
            })
            .when_some(goal.deadline_ms.and_then(local_time), |card, time| {
                card.child(metric(self.tr("截止时间", "Deadline"), time))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_usage_is_distinct_from_zero_or_an_unlimited_budget() {
        assert_eq!(budget(None::<u64>, Some(8000), "Unlimited"), "— / 8000");
        assert_eq!(budget(Some(0), None::<u32>, "不限"), "0 / 不限");
        assert_eq!(budget(Some(3), Some(3), "不限"), "3 / 3");
        assert!(local_time(u64::MAX).is_none());
        assert!(local_time(1_800_000_000_000).is_some());
    }
}
