//! Goal mode belongs to the current branch. Only read its most recent checkpoint.
use super::{HostResponse, Node, WorkspaceClient};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::task::JoinHandle;
use work_viewmodel::config_requests::bounded;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Status {
    Active,
    Paused,
    Blocked,
    Waiting,
    UsageLimited,
    BudgetLimited,
    Complete,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Waiting {
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub reason: String,
    pub deadline_ms: Option<u64>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Goal {
    pub id: String,
    pub title: String,
    pub status: Status,
    #[serde(default)]
    pub notes: String,
    pub active_ms: Option<u64>,
    pub active_since: Option<u64>,
    pub token_budget: Option<u64>,
    pub tokens_used: Option<u64>,
    #[serde(default)]
    pub usage_unavailable: bool,
    pub automatic_turns: Option<u32>,
    pub waiting: Option<Waiting>,
    pub safety_pause_cause: Option<String>,
    pub max_turns: Option<u32>,
    pub turns_used: Option<u32>,
    pub deadline_ms: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Pause,
    Resume,
    Clear,
    Turns(Option<u32>),
}

// Older extensions only accept `turns N` after start. Verify the checkpoint
// before deciding whether a separate command is needed.
#[derive(Clone)]
pub(crate) struct StartLimit {
    pub previous_id: Option<String>,
    pub title: String,
    pub notes: String,
    pub tokens: Option<u64>,
    pub turns: u32,
}

impl StartLimit {
    fn matches(&self, goal: &Goal) -> bool {
        Some(&goal.id) != self.previous_id.as_ref()
            && goal.title == self.title
            && goal.notes == self.notes
            && goal.token_budget == self.tokens
            && goal.deadline_ms.is_none()
            && (goal.max_turns == Some(self.turns)
                || (goal.max_turns.is_none() && goal.status == Status::Active))
    }
}

impl Goal {
    // The extension keeps a waiting goal active so it can wake later. A
    // non-null wait takes precedence for presentation and manual resume only.
    pub fn display_status(&self) -> Status {
        if self.status == Status::Active && self.waiting.is_some() {
            Status::Waiting
        } else {
            self.status
        }
    }

    pub fn toggle(&self) -> Action {
        if self.display_status() == Status::Active {
            Action::Pause
        } else {
            Action::Resume
        }
    }

    pub fn elapsed(&self, now: u64) -> Option<u64> {
        let running = self
            .active_since
            .filter(|_| self.display_status() == Status::Active);
        if self.active_ms.is_none() && running.is_none() {
            return None;
        }
        Some(
            self.active_ms
                .unwrap_or(0)
                .saturating_add(running.map_or(0, |since| now.saturating_sub(since)))
                / 1000,
        )
    }

    // Counters can change between a click and its preflight without the user
    // having selected a different goal.
    pub fn matches(&self, other: &Self) -> bool {
        self.id == other.id
            && self.status == other.status
            && self.waiting == other.waiting
            && self.title == other.title
            && self.notes == other.notes
            && self.token_budget == other.token_budget
            && self.deadline_ms == other.deadline_ms
            && self.max_turns == other.max_turns
    }
}

fn checkpoint(session: &str, data: &Value) -> Result<Option<Goal>, ()> {
    if data["filtered"] != true || data["sessionId"] != session {
        return Err(());
    }
    let entry = match data["entries"].as_array().ok_or(())?.as_slice() {
        [] => return Ok(None),
        [entry] if entry["customType"] == "goal-state" => entry,
        _ => return Err(()),
    };
    let active = entry["data"].get("active").ok_or(())?;
    if active.is_null() {
        return Ok(None);
    }
    let goal: Goal = serde_json::from_value(active.clone()).map_err(|_| ())?;
    if goal.id.is_empty() || goal.title.trim().is_empty() {
        return Err(());
    }
    Ok((goal.status != Status::Complete).then_some(goal))
}

async fn latest(client: &WorkspaceClient, session: &str) -> Result<Option<Goal>, ()> {
    let data = bounded(
        "读取目标",
        client.command_data(
            session,
            "get_session_branch",
            json!({"customTypes":["goal-state"],"order":"newestFirst","limit":1}),
        ),
    )
    .await
    .map_err(|_| ())?;
    checkpoint(session, &data)
}

async fn execute(client: &WorkspaceClient, session: &str, args: &str) -> Result<(), ()> {
    let result: Value = bounded(
        "更新目标",
        client.command_data(
            session,
            "execute_command",
            json!({"command":"goal", "args":args}),
        ),
    )
    .await
    .map_err(|_| ())?;
    check_message(&result)
}

// The extension can report an error inside a successful RPC.
fn check_message(result: &Value) -> Result<(), ()> {
    let text = result["text"].as_str().ok_or(())?;
    if text.is_empty() || text.starts_with('⚠') {
        return Err(());
    }
    Ok(())
}

async fn set_turns(
    client: &WorkspaceClient,
    session: &str,
    current: &Goal,
    turns: Option<u32>,
) -> Result<(), ()> {
    // Zero is the public command for clearing the limit. The checkpoint
    // determines success even if the response was lost. Never retry the write.
    let args = format!("turns {}", turns.unwrap_or_default());
    let _ = execute(client, session, &args).await;
    let after = latest(client, session).await?.ok_or(())?;
    if after.id == current.id && after.max_turns == turns {
        return Ok(());
    }
    Err(())
}

impl StartLimit {
    pub(super) async fn apply(
        &self,
        client: &WorkspaceClient,
        session: &str,
        reply: Option<&HostResponse<Value>>,
    ) -> Result<(), ()> {
        use work_viewmodel::session_receipts::command_admission;
        let reply = reply.ok_or(())?;
        if !matches!(
            command_admission(reply.clone(), Some("execute_command"), false),
            Some(Ok(()))
        ) {
            return Err(());
        }
        check_message(reply.data.as_ref().ok_or(())?)?;
        let current = latest(client, session)
            .await?
            .filter(|g| self.matches(g))
            .ok_or(())?;
        if current.max_turns == Some(self.turns) {
            return Ok(());
        }
        if set_turns(client, session, &current, Some(self.turns))
            .await
            .is_err()
        {
            // If we can still prove the new goal is running without the
            // requested limit, pause it instead of letting it run unbounded.
            if latest(client, session)
                .await?
                .is_some_and(|g| current.matches(&g))
            {
                execute(client, session, "pause").await?;
            }
            return Err(());
        }
        Ok(())
    }
}

impl Node {
    pub(crate) fn read_goal(&self, session: String) -> JoinHandle<Result<Option<Goal>, ()>> {
        let client = self.client.clone();
        self.runtime
            .spawn(async move { latest(&client, &session).await })
    }

    pub(crate) fn change_goal(
        &self,
        session: String,
        expected: Goal,
        action: Action,
    ) -> JoinHandle<Result<(), ()>> {
        let client = self.client.clone();
        self.runtime.spawn(async move {
            // An extension command acts on the current goal. Recheck after a
            // confirmation dialog or changes from another connected client.
            let current = latest(&client, &session).await?.ok_or(())?;
            if !current.matches(&expected) {
                return Err(());
            }
            let args = match action {
                Action::Pause if current.toggle() == action => "pause",
                Action::Resume if current.toggle() == action => "resume",
                Action::Clear => "clear",
                Action::Turns(turns) => return set_turns(&client, &session, &current, turns).await,
                _ => return Err(()),
            };
            execute(&client, &session, args).await?;
            let after = latest(&client, &session).await?;
            match (action, after) {
                (Action::Clear, None) => Ok(()),
                (Action::Pause, Some(g)) if g.status == Status::Paused && g.id == current.id => {
                    Ok(())
                }
                (Action::Resume, Some(g))
                    if g.display_status() == Status::Active && g.title == current.title =>
                {
                    Ok(())
                }
                _ => Err(()),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn goal_updates_require_an_extension_reply_without_a_warning() {
        assert!(check_message(&json!({"text":"ok"})).is_ok());
        for invalid in [
            json!(null),
            json!({"text":""}),
            json!({"text":"⚠️ rejected"}),
        ] {
            assert!(check_message(&invalid).is_err());
        }
    }

    #[test]
    fn delayed_turn_limits_require_a_new_matching_unlimited_goal() {
        let limit = StartLimit {
            previous_id: Some("old".into()),
            title: "review".into(),
            notes: "read only".into(),
            tokens: Some(8000),
            turns: 2,
        };
        let mut state = json!({"id":"new","title":"review","notes":"read only","tokenBudget":8000,"status":"active","turnsUsed":0});
        let goal: Goal = serde_json::from_value(state.clone()).unwrap();
        assert!(limit.matches(&goal));
        let mut stopped = goal.clone();
        stopped.status = Status::BudgetLimited;
        stopped.max_turns = Some(limit.turns);
        stopped.turns_used = Some(limit.turns);
        assert!(limit.matches(&stopped));
        state["turnsUsed"] = json!(1);
        let advanced: Goal = serde_json::from_value(state.clone()).unwrap();
        assert_eq!(advanced.turns_used, Some(1));
        assert!(goal.matches(&advanced));
        for (key, value) in [
            ("id", json!("old")),
            ("title", json!("other")),
            ("notes", json!("edited")),
            ("tokenBudget", json!(10)),
            ("maxTurns", json!(5)),
            ("deadlineMs", json!(10)),
            ("status", json!("paused")),
        ] {
            let mut other = state.clone();
            other[key] = value;
            let changed = serde_json::from_value(other).unwrap();
            assert!(!limit.matches(&changed), "{key}");
            assert!(!goal.matches(&changed), "{key}");
        }
    }

    #[test]
    fn nested_wait_stops_the_clock_and_invalidates_actions_before_resume() {
        let mut state = json!({"sessionId":"s","filtered":true,"entries":[{
            "customType":"goal-state","data":{"active":{
                "id":"g","status":"active","title":"Check layout","activeMs":5000,
                "activeSince":1000000,"waiting":{"kind":"provider","reason":"temporary failure"}
            }}
        }]});
        let waiting = checkpoint("s", &state).unwrap().unwrap();
        assert_eq!(waiting.display_status(), Status::Waiting);
        assert_eq!(waiting.toggle(), Action::Resume);
        assert_eq!(waiting.elapsed(1034000), Some(5));
        state["entries"][0]["data"]["active"]["waiting"] = Value::Null;
        let recovered = checkpoint("s", &state).unwrap().unwrap();
        assert_eq!(recovered.display_status(), Status::Active);
        assert_eq!(recovered.toggle(), Action::Pause);
        assert!(!waiting.matches(&recovered));
        let mut paused = waiting;
        paused.status = Status::Paused;
        assert_eq!(paused.display_status(), Status::Paused);
    }

    #[test]
    fn only_the_bound_branch_and_latest_live_goal_drive_the_strip() {
        let mut state = json!({"sessionId":"s","filtered":true,"entries":[{
            "customType":"goal-state","data":{"active":{
                "id":"g","status":"active","title":"Check layout","activeMs":840000,
                "activeSince":1000000
            },"archived":[{"title":"Previous goal"}]}
        }]});
        let goal = checkpoint("s", &state).unwrap().unwrap();
        assert_eq!(goal.elapsed(1034000), Some(874));
        assert_eq!(goal.elapsed(900000), Some(840));
        assert_eq!(goal.toggle(), Action::Pause);
        assert!(checkpoint("other", &state).is_err());
        state["entries"][0]["data"]["active"]["status"] = json!("paused");
        let paused = checkpoint("s", &state).unwrap().unwrap();
        assert_eq!(paused.elapsed(1034000), Some(840));
        assert_eq!(paused.toggle(), Action::Resume);
        assert!(!goal.matches(&paused));
        state["entries"][0]["data"]["active"]["status"] = json!("complete");
        assert!(checkpoint("s", &state).unwrap().is_none());
        state["entries"][0]["data"]["active"] = Value::Null;
        assert!(checkpoint("s", &state).unwrap().is_none());
        state["entries"] = json!([]);
        assert!(checkpoint("s", &state).unwrap().is_none());
        state["filtered"] = json!(false);
        assert!(checkpoint("s", &state).is_err());
    }
}
