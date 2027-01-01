//! On-demand device services. A handle belongs to the calling process and a single
//! provider registration. No registration, permission or payload is persisted.
use super::{
    Background, Manager,
    service::{Service, Signature},
};
use semver::VersionReq;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Weak},
};
use work_plugin_api::is_plugin_id;

// Keep a batch within the existing 64-operation budget, with room for activation.
const MAX_DEPENDENCIES: usize = 16;
const MAX_BINDINGS: usize = 64;
const MAX_REQUIREMENT: usize = 128;
const INVALID: &str = "invalidServiceDependencies";
const UNAVAILABLE: &str = "serviceDependencyUnavailable";
const EXPIRED: &str = "serviceBindingExpired";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Requirement {
    provider: String,
    name: String,
    versions: String,
    signature: Signature,
    #[serde(default)]
    optional: bool,
}

fn parse(request: &Value) -> Result<Vec<(Requirement, VersionReq)>, String> {
    let items = request["dependencies"]
        .as_array()
        .filter(|v| (1..=MAX_DEPENDENCIES).contains(&v.len()))
        .ok_or(INVALID)?;
    let mut seen = BTreeSet::new();
    items
        .iter()
        .map(|item| {
            let spec: Requirement = serde_json::from_value(item.clone()).map_err(|_| INVALID)?;
            if !is_plugin_id(&spec.provider)
                || !is_plugin_id(&spec.name)
                || spec.versions.len() > MAX_REQUIREMENT
                || !spec.signature.valid()
                || !item["signature"]["input"].is_string()
                || !item["signature"]["output"].is_string()
                || !seen.insert((spec.provider.clone(), spec.name.clone()))
            {
                return Err(INVALID.into());
            }
            let versions = VersionReq::parse(&spec.versions).map_err(|_| INVALID)?;
            Ok((spec, versions))
        })
        .collect()
}

#[derive(Clone)]
pub(super) struct Binding {
    peer: String,
    name: String,
    instance: Weak<()>,
}

pub(super) type Bindings = BTreeMap<String, Binding>;

impl Binding {
    fn current<'a>(&self, manager: &'a Manager) -> Result<&'a Service, String> {
        manager
            .workers
            .get(&self.peer)
            .and_then(|worker| worker.services.get(&self.name))
            .filter(|service| self.instance.ptr_eq(&Arc::downgrade(&service.instance)))
            .ok_or_else(|| EXPIRED.into())
    }
}

fn bind(bindings: &mut Bindings, spec: &Requirement, service: &Service) -> Result<Value, String> {
    let instance = Arc::downgrade(&service.instance);
    let key = if let Some((key, _)) = bindings.iter().find(|(_, b)| b.instance.ptr_eq(&instance)) {
        key.clone()
    } else {
        if bindings.len() >= MAX_BINDINGS {
            return Err("serviceBindingLimit".into());
        }
        let mut nonce = [0; 16];
        getrandom::fill(&mut nonce).map_err(|_| UNAVAILABLE)?;
        let key = work_plugin_api::Archive::digest(&nonce);
        bindings.insert(
            key.clone(),
            Binding {
                peer: spec.provider.clone(),
                name: spec.name.clone(),
                instance,
            },
        );
        key
    };
    Ok(json!({"id":key,"version":service.version()}))
}

impl Manager {
    fn admit_pair(&self, id: &str, peer: &str) -> Result<(), String> {
        // The admission compares all grants and the worker revision under the
        // shared store lock. Checking both snapshots also checks both peer IDs.
        if !self.connected(id, peer) || self.stack.iter().any(|active| active == peer) {
            return Err(UNAVAILABLE.into());
        }
        let _caller = self.authorize(id, Background::RESOLVE_SERVICES)?;
        let _provider = self.authorize(peer, Background::BIND_SERVICES)?;
        Ok(())
    }

    pub(super) async fn resolve_services(
        &mut self,
        id: &str,
        request: &Value,
    ) -> Result<Value, String> {
        let specs = parse(request)?;
        self.remaining = self
            .remaining
            .checked_sub(specs.len() - 1)
            .ok_or(UNAVAILABLE)?;
        // Check every peer before waking any provider. Optional dependencies can
        // omit an incompatible service, never an authorization or runtime error.
        for (spec, _) in &specs {
            self.admit_pair(id, &spec.provider)?;
        }
        let mut activated = BTreeSet::new();
        for (spec, _) in &specs {
            if activated.insert(&spec.provider) {
                self.admit_pair(id, &spec.provider)?;
                self.activate(&spec.provider).await?;
            }
        }
        let mut bindings = self.workers.get(id).ok_or(EXPIRED)?.bindings.clone();
        bindings.retain(|_, binding| binding.current(self).is_ok());
        let mut result = Vec::with_capacity(specs.len());
        for (spec, versions) in &specs {
            self.admit_pair(id, &spec.provider)?;
            let service = self
                .workers
                .get(&spec.provider)
                .and_then(|w| w.services.get(&spec.name));
            result.push(match service {
                Some(service) if service.compatible(versions, &spec.signature) => {
                    bind(&mut bindings, spec, service)?
                }
                _ if spec.optional => Value::Null,
                _ => return Err(UNAVAILABLE.into()),
            });
        }
        self.workers.get_mut(id).ok_or(EXPIRED)?.bindings = bindings;
        Ok(Value::Array(result))
    }

    pub(super) async fn invoke_binding(
        &mut self,
        id: &str,
        request: &Value,
    ) -> Result<Value, String> {
        let key = request["binding"].as_str().ok_or(EXPIRED)?;
        let input = request.get("input").ok_or(INVALID)?;
        let binding = self
            .workers
            .get(id)
            .and_then(|w| w.bindings.get(key))
            .ok_or(EXPIRED)?
            .clone();
        self.admit_pair(id, &binding.peer)?;
        let service = binding.current(self)?;
        service.check(service.version(), input)?;
        // Even an already running peer must pass the recursion and depth checks.
        self.activate(&binding.peer).await?;
        self.admit_pair(id, &binding.peer)?;
        binding.current(self)?;
        let message = json!({"kind":"service","name":binding.name,"caller":id,"input":input});
        let output = Box::pin(self.dispatch(&binding.peer, message)).await?;
        self.admit_pair(id, &binding.peer)?;
        binding.current(self)?.deliver(output)
    }
}
