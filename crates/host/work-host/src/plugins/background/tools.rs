//! A registration is a single-use lifetime identity. Reusing a name never revives it.
use super::{Manager, Worker, router::field, service::Service};
use serde_json::{Value, json};

pub const GRANT: &str = "background.tools.provide";
#[derive(Clone)]
pub(super) struct Tool {
    registration: String,
    signature: Service,
    descriptor: Value,
}
impl Worker {
    pub(super) fn register_tool(&mut self, request: &Value) -> Result<Value, String> {
        let name = field(request, "name")?;
        if request["op"] == "withdraw" {
            if self
                .tools
                .get(name)
                .is_none_or(|tool| tool.registration != request["registration"])
            {
                return Err("Tool registration expired".into());
            }
            self.tools.remove(name);
            return Ok(Value::Null);
        }
        if self.tools.len() >= 16 || self.tools.contains_key(name) {
            return Err("Tool name already registered or limit reached".into());
        }
        let description = request["description"]
            .as_str()
            .filter(|s| !s.trim().is_empty() && !s.contains(char::is_control) && s.len() <= 256)
            .ok_or("Invalid tool description")?;
        if request["signature"]["input"] != "object"
            || !request["signature"]["fields"].is_object()
            || request["signature"].to_string().len() > 1024
        {
            return Err("Expected a bounded object signature".into());
        }
        let signature = Service::parse(request)?;
        let mut entropy = [0; 16];
        getrandom::fill(&mut entropy).map_err(|_| "Cannot allocate tool identity")?;
        let registration = work_plugin_api::Archive::digest(&entropy);
        let descriptor = json!({"name":name,"description":description,"registration":registration,"signature":request["signature"],"version":request["version"]});
        self.tools.insert(
            name.into(),
            Tool {
                registration: registration.clone(),
                signature,
                descriptor,
            },
        );
        Ok(json!(registration))
    }
}
impl Manager {
    pub(super) async fn list_tools(&mut self, id: &str) -> Result<Value, String> {
        drop(self.authorize(id, GRANT)?);
        self.activate(id).await?;
        let worker = self.workers.get(id).ok_or("Missing worker")?;
        let tools = worker
            .tools
            .iter()
            .map(|(name, tool)| {
                let mut descriptor = tool.descriptor.clone();
                descriptor["action"] = json!(format!("plugin/{id}/{name}"));
                descriptor
            })
            .collect::<Vec<_>>();
        Ok(json!({"plugin":id,"tools":tools}))
    }
    pub(super) async fn call_tool(
        &mut self,
        id: &str,
        name: &str,
        registration: &str,
        input: Value,
    ) -> Result<Value, String> {
        drop(self.authorize(id, GRANT)?);
        let lookup = |manager: &Self| {
            manager
                .workers
                .get(id)
                .and_then(|worker| worker.tools.get(name))
                .filter(|tool| tool.registration == registration)
                .cloned()
                .ok_or("Tool registration expired")
        };
        let tool = lookup(self)?;
        if input.to_string().len() > 8192 {
            return Err("Tool input exceeds 8 KiB".into());
        }
        tool.signature.check(
            tool.descriptor["version"]
                .as_str()
                .ok_or("Missing version")?,
            &input,
        )?;
        let result = self
            .dispatch(id, json!({"kind":"tool","name":name,"input":input}))
            .await?;
        lookup(self)?;
        if result.to_string().len() > 16384 {
            return Err("Tool output exceeds 16 KiB".into());
        }
        tool.signature.deliver(result)
    }
}
