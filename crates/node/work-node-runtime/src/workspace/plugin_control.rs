//! All clients share this node's authority. A private ticket is single-use and
//! bound to the session and the lease observed before showing a user prompt.
use super::{
    LocalWorkspace, WorkspaceError,
    resources::{conflict, invalid},
};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, Weak},
    time::{Duration, Instant},
};
use work_node_api::api::{SessionControlRequest as Op, SessionToolRequest, SessionWrite as Write};

#[derive(Default)]
pub(super) struct Controls(Mutex<HashMap<String, Slot>>);
#[derive(Default)]
struct Slot {
    lease: Option<(String, Instant)>,
    ticket: Option<(String, Instant)>,
    writing: Weak<()>,
}
fn denied() -> WorkspaceError {
    conflict("Plugin control expired or user took over")
}
fn nonce() -> Result<String, WorkspaceError> {
    let mut bytes = [0; 24];
    getrandom::fill(&mut bytes).map_err(|_| denied())?;
    Ok(bytes.map(|b| format!("{b:02x}")).concat())
}
impl Slot {
    fn active(&mut self, now: Instant) -> bool {
        if self
            .lease
            .as_ref()
            .is_some_and(|(_, expires)| *expires <= now)
        {
            self.lease = None;
            self.ticket = None;
        }
        if self
            .ticket
            .as_ref()
            .is_some_and(|(_, expires)| *expires <= now)
        {
            self.ticket = None;
        }
        self.lease.is_some() || self.ticket.is_some() || self.writing.strong_count() != 0
    }
    fn consume(&mut self, ticket: &str) -> Result<(), WorkspaceError> {
        if self.ticket.as_ref().is_none_or(|(key, _)| key != ticket) {
            return Err(denied());
        }
        self.ticket = None;
        Ok(())
    }
}

tokio::task_local! {static CURRENT:(String,String);}
impl Controls {
    fn apply(&self, id: &str, op: Op) -> Result<Value, WorkspaceError> {
        let mut map = self.0.lock().map_err(|_| denied())?;
        let now = Instant::now();
        map.retain(|_, s| s.active(now));
        match op {
            Op::Prepare { lease } => {
                if map.len() >= 1024 && !map.contains_key(id) {
                    return Err(denied());
                }
                let slot = map.entry(id.into()).or_default();
                if slot.writing.strong_count() != 0
                    || slot.ticket.is_some()
                    || slot.lease.as_ref().map(|pair| &pair.0) != lease.as_ref()
                {
                    return Err(denied());
                }
                let key = nonce()?;
                slot.ticket = Some((key.clone(), now + Duration::from_secs(240)));
                Ok(json!({"ticket":key}))
            }
            Op::Acquire { ticket, seconds } => {
                if !(1..=300).contains(&seconds) {
                    return Err(invalid("Invalid lease duration"));
                }
                let slot = map.get_mut(id).ok_or_else(denied)?;
                slot.consume(&ticket)?;
                let key = nonce()?;
                slot.lease = Some((key.clone(), now + Duration::from_secs(seconds)));
                Ok(json!({"lease":key}))
            }
            Op::Abandon { ticket } => {
                let abandoned = map.get_mut(id).is_some_and(|s| s.consume(&ticket).is_ok());
                Ok(json!({"abandoned":abandoned}))
            }
            Op::Release { lease } => {
                let matching = map
                    .get(id)
                    .and_then(|s| s.lease.as_ref())
                    .is_some_and(|(key, _)| *key == lease);
                if matching {
                    map.remove(id);
                }
                Ok(json!({"released":matching}))
            }
            Op::TakeOver => Ok(json!({"released":map.remove(id).is_some()})),
            Op::Check { lease } => Ok(
                json!({"active":map.get(id).and_then(|s|s.lease.as_ref()).is_some_and(|(key,_)|*key==lease)}),
            ),
            Op::Execute { .. } => Err(denied()),
        }
    }
    pub(super) fn admit(&self, id: &str) -> Result<Option<Arc<()>>, WorkspaceError> {
        let mut map = self.0.lock().map_err(|_| denied())?;
        let Ok((expected, ticket)) = CURRENT.try_with(Clone::clone) else {
            // A normal authenticated operation always has priority over plugin work.
            map.remove(id);
            return Ok(None);
        };
        if expected != id {
            return Err(denied());
        }
        let slot = map.get_mut(id).ok_or_else(denied)?;
        slot.active(Instant::now());
        slot.consume(&ticket)?;
        let writing = Arc::new(());
        slot.writing = Arc::downgrade(&writing);
        Ok(Some(writing))
    }
}
impl LocalWorkspace {
    /// Apply one operation from the authenticated private desktop control channel.
    ///
    /// # Errors
    /// Returns an error for stale tickets, competing owners or an invalid target.
    pub async fn plugin_control(
        &self,
        project: &str,
        id: &str,
        request: Op,
    ) -> Result<Value, WorkspaceError> {
        let row = self.get_session(id).await?;
        if row.session_id != id
            || row.project_id.as_deref() != Some(project)
            || self.contains_agent_session(id)?
        {
            return Err(denied());
        }
        if let Op::Execute { ticket, write } = request {
            if (row.archived && !matches!(*write, Write::Archive { archived: false }))
                || (row.pending_resume && !matches!(*write, Write::Resume))
            {
                return Err(denied());
            }
            return CURRENT
                .scope((id.into(), ticket), self.plugin_write(project, id, *write))
                .await;
        }
        if matches!(request, Op::Acquire { .. }) && (row.archived || row.pending_resume) {
            return Err(denied());
        }
        self.inner.controls.apply(id, request)
    }
    async fn plugin_write(
        &self,
        project: &str,
        id: &str,
        write: Write,
    ) -> Result<Value, WorkspaceError> {
        match write {
            Write::Prompt { text } => Ok(json!(
                self.command::<Value>(
                    id,
                    json!({"type":"prompt","message":text,"returnRunId":true})
                )
                .await?
            )),
            Write::Queue {
                run_id,
                text,
                follow_up,
            } => {
                let queue = if follow_up { "followUp" } else { "steer" };
                Ok(json!(self.command::<Value>(id,json!({"type":"queue_prompt_if_current","runId":run_id,"message":text,"deliverAs":queue})).await?))
            }
            Write::Stop { run_id } => {
                self.command_data(id, "stop_run_if_current", json!({"runId":run_id}))
                    .await
            }
            Write::SetModel { model, provider } => {
                self.command_data(
                    id,
                    "set_model",
                    json!({"modelId":model,"provider":provider,"rememberDefault":false}),
                )
                .await
            }
            Write::Resume => self.resume_pending(id).await,
            Write::Archive { archived } => Ok(json!(
                self.session_preferences(id, Some(archived), None).await?
            )),
            Write::Fork { title } => Ok(json!(self.fork_session(id, None, Some(&title)).await?)),
            Write::Resources { request } => {
                let current = self.native_session_resources(id).await?;
                let saved = current.configuration.ok_or_else(denied)?;
                if saved.desired.main_package.is_none()
                    || saved.desired.tools != request.target.tools
                    || saved.revision != request.expected_revision
                {
                    return Err(denied());
                }
                Ok(json!(self.native_apply(id, request).await?))
            }
            Write::Tool {
                request: request @ SessionToolRequest::Call { .. },
            } => self.session_tool(project, id, request).await,
            Write::Tool { .. } => Err(invalid("Only direct tool calls require a ticket")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn approval_tickets_are_single_use_scoped_and_preemptible() {
        let controls = Controls::default();
        let prepare = || controls.apply("one", Op::Prepare { lease: None });
        let ticket = prepare().unwrap()["ticket"].as_str().unwrap().to_string();
        assert!(prepare().is_err());
        let pending = CURRENT
            .scope(("one".into(), ticket.clone()), async {
                assert!(controls.admit("other").is_err());
                let busy = controls.admit("one").unwrap();
                assert!(controls.admit("one").is_err());
                assert!(prepare().is_err());
                busy
            })
            .await;
        drop(pending);
        let old = prepare().unwrap()["ticket"].as_str().unwrap().to_string();
        controls.admit("one").unwrap();
        assert!(
            controls
                .apply(
                    "one",
                    Op::Acquire {
                        ticket: old,
                        seconds: 15
                    }
                )
                .is_err()
        );
        let next = prepare().unwrap()["ticket"].as_str().unwrap().to_string();
        let lease = controls
            .apply(
                "one",
                Op::Acquire {
                    ticket: next,
                    seconds: 30,
                },
            )
            .unwrap()["lease"]
            .as_str()
            .unwrap()
            .to_string();
        let approved = controls
            .apply(
                "one",
                Op::Prepare {
                    lease: Some(lease.clone()),
                },
            )
            .unwrap()["ticket"]
            .as_str()
            .unwrap()
            .to_string();
        controls
            .0
            .lock()
            .unwrap()
            .get_mut("one")
            .unwrap()
            .lease
            .as_mut()
            .unwrap()
            .1 = Instant::now();
        assert!(
            CURRENT
                .scope(("one".into(), approved), async { controls.admit("one") })
                .await
                .is_err()
        );
        assert_eq!(
            controls.apply("one", Op::Check { lease }).unwrap()["active"],
            false
        );
        assert!(prepare().is_ok());
    }
}
