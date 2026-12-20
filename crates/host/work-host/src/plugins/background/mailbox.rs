//! Durable device-local delivery. The producer cannot read or acknowledge another inbox.
use super::{Archive, Manager, router::field};
use crate::plugins::{open_lock, write_settings};
use fs2::FileExt;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{fs, io::ErrorKind};

const SEND: &str = "background.events.enqueue";
const RECEIVE: &str = "background.events.receive";
const MAX_BYTES: usize = 1024 * 1024;
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    id: String,
    topic: String,
    input: Value,
}
impl Manager {
    pub(super) fn mailbox(&self, actor: &str, op: &str, request: &Value) -> Result<Value, String> {
        let peer = field(request, "peer")?;
        let topic = field(request, "name")?;
        let (from, to) = if op == "enqueue" {
            (actor, peer)
        } else {
            (peer, actor)
        };
        if from == to || self.workers.get(actor).is_none_or(|w| w.stopped) {
            return Err("Invalid mailbox owner".into());
        }
        // Both grants must still be live under the same registry lock. A dormant
        // on-demand receiver need not start merely to accept a message on disk.
        let _sender = self.authorize(from, SEND)?;
        let _receiver = self.authorize(to, RECEIVE)?;
        let _outbound = self.authorize(from, &format!("background.connect.{to}"))?;
        let _inbound = self.authorize(to, &format!("background.connect.{from}"))?;
        let identity = |id: &str| {
            let owner = &self.workers[id].record;
            json!([id, owner.sha256, owner.worker_revision])
        };
        let key = Archive::digest(json!([identity(from), identity(to)]).to_string().as_bytes());
        let directory = self.directory.join("plugin-mailboxes-v1");
        fs::create_dir_all(&directory).map_err(|_| "Mailbox directory unavailable")?;
        if !directory.symlink_metadata().is_ok_and(|meta| meta.is_dir()) {
            return Err("Invalid mailbox directory".into());
        }
        let guard = open_lock(&directory.join(format!("{key}.lock")))?;
        FileExt::try_lock_exclusive(&guard).map_err(|_| "Mailbox busy")?;
        let path = directory.join(format!("{key}.json"));
        let mut messages: Vec<Envelope> = match path.symlink_metadata() {
            Ok(meta) if meta.is_file() && meta.len() <= MAX_BYTES as u64 => {
                serde_json::from_slice(&fs::read(&path).map_err(|_| "Mailbox read failed")?)
                    .map_err(|_| "Invalid mailbox")?
            }
            Err(error) if error.kind() == ErrorKind::NotFound => Vec::new(),
            _ => return Err("Invalid mailbox file".into()),
        };
        let reply = match op {
            "enqueue" => {
                let input = request.get("input").ok_or("Missing event payload")?;
                if messages.len() >= 256 || input.to_string().len() > 8192 {
                    return Err("Mailbox capacity exceeded".into());
                }
                let mut entropy = [0; 24];
                getrandom::fill(&mut entropy).map_err(|_| "Event identity unavailable")?;
                let id = Archive::digest(&entropy);
                messages.push(Envelope {
                    id: id.clone(),
                    topic: topic.into(),
                    input: input.clone(),
                });
                json!({"id":id})
            }
            "receive" => {
                return Ok(messages.iter().find(|m| m.topic == topic).map_or(
                    Value::Null,
                    |m| json!({"id":m.id,"input":m.input,"provider":from,"name":topic}),
                ));
            }
            "ack" => {
                let id = request["id"]
                    .as_str()
                    .filter(|s| work_plugin_api::is_digest(s))
                    .ok_or("Invalid event ID")?;
                let Some(index) = messages.iter().position(|m| m.topic == topic && m.id == id)
                else {
                    return Ok(json!(false));
                };
                messages.remove(index);
                json!(true)
            }
            _ => return Err("Invalid mailbox operation".into()),
        };
        let bytes = serde_json::to_vec(&messages).map_err(|_| "Invalid event")?;
        if bytes.len() > MAX_BYTES {
            return Err("Mailbox full".into());
        }
        write_settings(&path, &bytes)?;
        Ok(reply)
    }
}
