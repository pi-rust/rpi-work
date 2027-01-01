//! The host supplies the source identity. Never forward caller-provided metadata.
use super::Manager;
use serde_json::{Value, json};
use std::time::Instant;
use work_plugin_api::is_plugin_id;

pub(super) fn field<'a>(request: &'a Value, key: &str) -> Result<&'a str, String> {
    request[key]
        .as_str()
        .filter(|value| is_plugin_id(value))
        .ok_or_else(|| format!("Invalid worker {key}"))
}

impl Manager {
    pub(super) fn connected(&self, id: &str, peer: &str) -> bool {
        id != peer
            && self.permits(id, &format!("background.connect.{peer}"))
            && self.permits(peer, &format!("background.connect.{id}"))
    }

    fn publish(&mut self, id: &str, name: &str, input: &Value) -> Result<Value, String> {
        let listeners: Vec<_> = self
            .workers
            .iter()
            .filter(|(peer, w)| {
                self.connected(id, peer)
                    && w.subscriptions.contains(&(id.to_owned(), name.to_owned()))
            })
            .map(|(peer, _)| peer.clone())
            .collect();
        if self.events.len() + listeners.len() > 64 {
            return Err("Worker event queue full".into());
        }
        for peer in &listeners {
            self.events.push_back((
                peer.clone(),
                json!({"kind":"event","caller":id,"name":name,"input":input}),
            ));
        }
        Ok(json!(listeners.len()))
    }

    // The caller holds the provider admission throughout this mutation.
    fn change_service(
        &mut self,
        id: &str,
        name: &str,
        op: &str,
        request: &Value,
    ) -> Result<Value, String> {
        let worker = self.workers.get_mut(id).ok_or("Missing worker")?;
        if op == "unregister" {
            worker.services.remove(name);
        } else {
            if worker.services.len() >= 32 || worker.services.contains_key(name) {
                return Err("Duplicate service or registration limit".into());
            }
            worker
                .services
                .insert(name.to_owned(), super::service::Service::parse(request)?);
        }
        Ok(Value::Null)
    }

    pub(super) async fn route(&mut self, id: &str, request: &Value) -> Result<Value, String> {
        let op = field(request, "op")?;
        if op == "resolve" {
            return self.resolve_services(id, request).await;
        }
        if op == "invoke" {
            return self.invoke_binding(id, request).await;
        }
        if matches!(op, "enqueue" | "receive" | "ack") {
            return self.mailbox(id, op, request);
        }
        if matches!(op, "provide" | "withdraw") {
            let _grant = self.authorize(id, super::TOOL_GRANT)?;
            return self
                .workers
                .get_mut(id)
                .ok_or("Missing worker")?
                .register_tool(request);
        }
        let grant = match op {
            "log" => "background.run",
            "register" | "unregister" => "background.services.provide",
            "discover" | "call" => "background.services.call",
            "publish" => "background.events.publish",
            "subscribe" | "unsubscribe" => "background.events.subscribe",
            _ => return Err("Unsupported worker operation".into()),
        };
        let admission = self.authorize(id, grant)?;
        if op == "log" {
            let message = request["message"]
                .as_str()
                .filter(|text| text.len() <= 1024)
                .ok_or("Invalid worker log")?;
            self.workers
                .get_mut(id)
                .ok_or("Missing worker")?
                .log(message);
            return Ok(Value::Null);
        }
        let name = if op == "discover" {
            ""
        } else {
            field(request, "name")?
        };
        if matches!(op, "register" | "unregister") {
            return self.change_service(id, name, op, request);
        }
        if op == "publish" {
            return self.publish(id, name, &request["input"]);
        }
        let peer = field(request, "provider")?;
        if !self.connected(id, peer) {
            return Err("Peer connection denied".into());
        }
        if matches!(op, "subscribe" | "unsubscribe") {
            if !self.permits(peer, "background.events.publish") {
                return Err("Publisher unavailable".into());
            }
            let worker = self.workers.get_mut(id).ok_or("Missing worker")?;
            let key = (peer.to_owned(), name.to_owned());
            if op == "unsubscribe" {
                worker.subscriptions.remove(&key);
            } else if worker.subscriptions.len() >= 32 || !worker.subscriptions.insert(key) {
                return Err("Duplicate subscription or subscription limit".into());
            }
            return Ok(Value::Null);
        }
        if !self.permits(peer, "background.services.provide") {
            return Err("Service provider unavailable".into());
        }
        drop(admission);
        self.activate(peer).await?;
        drop(self.authorize(id, grant)?);
        drop(self.authorize(peer, "background.services.provide")?);
        let worker = self.workers.get_mut(peer).ok_or("Missing provider")?;
        if let Some(process) = worker.process.as_mut() {
            process.used = Instant::now();
        }
        if op == "discover" {
            return Ok(json!(worker.services));
        }
        let expected = request["version"]
            .as_str()
            .ok_or("Missing required service version")?;
        let service = worker
            .services
            .get(name)
            .ok_or("Service or version unavailable")?
            .clone();
        service.check(expected, &request["input"])?;
        let message = json!({"kind":"service", "name":name, "caller":id,"input":request["input"]});
        service.deliver(Box::pin(self.dispatch(peer, message)).await?)
    }
}
