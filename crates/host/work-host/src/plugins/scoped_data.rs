//! Private local records. Only the admitted action and the host's current
//! binding select the namespace. Keep the registry lease through commit.
use super::{Archive, InspectorAdmission, Record, Store};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use work_plugin_api::Setting;

#[path = "scoped_data/database.rs"]
mod database;
#[path = "scoped_data/vault.rs"]
mod vault;
pub use vault::VaultCipher;
#[cfg(test)]
#[path = "scoped_data/tests.rs"]
mod tests;

const INVALID: &str = "plugin_data_invalid";
const UNAVAILABLE: &str = "plugin_data_unavailable";
const LIMIT: &str = "plugin_data_limit";
const CONFLICT: &str = "plugin_data_conflict";
const MAX_ID: usize = 1024;
const MAX_KEYS: usize = 32;
const MAX_KEY: usize = 128;
const MAX_VALUE: usize = 8 * 1024;
const MAX_ARGS: usize = 15 * 1024;
const MAX_DEPTH: usize = 16;
const MAX_PAGE: usize = 64;
const DEFAULT_PAGE: usize = 32;
const BACKUP_FORMAT: u8 = 1;
// Versions must round-trip exactly through the component JavaScript bridge.
const MAX_VERSION: u64 = 9_007_199_254_740_991;

type Result<T> = std::result::Result<T, &'static str>;

/// Trusted current binding on the local node. Never deserialize this from a panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DataScope {
    /// Local project ID.
    Project(String),
    /// Local project ID followed by its current session ID.
    Session(String, String),
}

impl InspectorAdmission {
    /// Blocking. Re-admit after any asynchronous confirmation. The host must
    /// confirm the selected keys before calling export or import, and reject
    /// stale or remote panel bindings before dispatch and before delivery.
    pub fn scoped_data(
        self,
        scope: DataScope,
        arguments: Value,
    ) -> std::result::Result<Value, String> {
        let store = Store::admitted_snapshot(&self.directory).map_err(|_| UNAVAILABLE)?;
        let record = store
            .records()
            .iter()
            .find(|r| {
                r.enabled
                    && r.manifest.id == self.plugin
                    && r.inspector_grants.contains(&self.capability)
            })
            .ok_or(UNAVAILABLE)?;
        run(&self.directory, record, scope, &self.capability, arguments).map_err(str::to_owned)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Key {
    key: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Selection {
    keys: Vec<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Commit {
    expected_version: u64,
    changes: Vec<Change>,
}
#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Change {
    Put { key: String, value: Value },
    Remove { key: String, delete: bool },
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    key: String,
    value: Value,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Backup {
    format: u8,
    binding: String,
    values: Vec<Entry>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Import {
    expected_version: u64,
    keys: Vec<String>,
    backup: Backup,
}

struct Partition<'a> {
    record: &'a Record,
    binding: String,
    config: bool,
}

fn run(
    directory: &std::path::Path,
    record: &Record,
    scope: DataScope,
    action: &str,
    args: Value,
) -> Result<Value> {
    if !args.is_object() || !bounded(&args, MAX_DEPTH) {
        return Err(INVALID);
    }
    if args.to_string().len() > MAX_ARGS {
        return Err(LIMIT);
    }
    let root = database::root(directory)?;
    let partition = partition(
        &root,
        record,
        scope,
        &Value::Bool(action.starts_with("desktop.scopedConfig.")),
    )?;
    let operation = partition.parse(action, args)?;
    database::dispatch(&root, &partition, operation)
}

fn partition<'a>(
    root: &std::path::Path,
    record: &'a Record,
    scope: DataScope,
    category: &Value,
) -> Result<Partition<'a>> {
    let (project, session) = match scope {
        DataScope::Project(project) => (project, None),
        DataScope::Session(project, session) => (project, Some(session)),
    };
    if std::iter::once(&project)
        .chain(session.as_ref())
        .any(|id| id.trim().is_empty() || id.len() > MAX_ID || id.contains(char::is_control))
    {
        return Err(INVALID);
    }
    // Retain the original booleans for both pre-vault namespaces.
    let identity = json!([
        root.to_str().ok_or(UNAVAILABLE)?,
        record.manifest.id,
        record.sha256,
        project,
        session,
        category
    ]);
    Ok(Partition {
        record,
        binding: Archive::digest(identity.to_string().as_bytes()),
        config: category.as_bool() == Some(true),
    })
}

fn bounded(value: &Value, depth: usize) -> bool {
    if depth == 0 {
        return false;
    }
    match value {
        Value::Array(items) => items.iter().all(|v| bounded(v, depth - 1)),
        Value::Object(items) => items.values().all(|v| bounded(v, depth - 1)),
        _ => true,
    }
}

// Defensive rejection of common credential names and formats. No classifier
// can make arbitrary JSON suitable for secret storage.
fn sensitive(name: &str) -> bool {
    let name: String = name
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    [
        "password",
        "passwd",
        "secret",
        "apikey",
        "token",
        "cookie",
        "authorization",
        "credential",
        "privatekey",
        "accesskey",
        "bearer",
    ]
    .iter()
    .any(|word| name.contains(word))
}
fn credential_literal(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    let marker = [
        "bearer ",
        "basic ",
        "-----begin ",
        "sk-",
        "ghp_",
        "github_pat_",
        "xoxb-",
        "eyj",
        "akia",
    ]
    .iter()
    .any(|prefix| lower.trim_start().starts_with(prefix));
    let assignment = value.contains(['=', ':']) && sensitive(value);
    let user_info = value.contains("://") && value.contains('@');
    marker || assignment || user_info
}

fn public_json(value: &Value) -> bool {
    match value {
        Value::Array(items) => items.iter().all(public_json),
        Value::Object(items) => items
            .iter()
            .all(|(name, v)| !sensitive(name) && !credential_literal(name) && public_json(v)),
        Value::String(s) => !credential_literal(s),
        _ => true,
    }
}

fn key_ok(key: &str) -> bool {
    !key.trim().is_empty()
        && key.len() <= MAX_KEY
        && !key.contains(char::is_control)
        && !sensitive(key)
        && !credential_literal(key)
}
fn selection<'a>(keys: impl Iterator<Item = &'a String>) -> Result<()> {
    let mut seen = BTreeSet::new();
    for key in keys {
        if !key_ok(key) || !seen.insert(key) || seen.len() > MAX_KEYS {
            return Err(INVALID);
        }
    }
    if seen.is_empty() {
        return Err(INVALID);
    }
    Ok(())
}

enum Operation {
    List { after: String, limit: usize },
    Get(String),
    Export(Vec<String>),
    Write(Commit, Option<String>),
}

impl Partition<'_> {
    fn setting(&self, key: &str) -> Result<&Setting> {
        match self.record.manifest.configuration.get(key) {
            Some(field @ (Setting::Toggle { .. } | Setting::Choice { .. })) if key_ok(key) => {
                Ok(field)
            }
            _ => Err(INVALID),
        }
    }

    fn validate(&self, key: &str, value: &Value) -> Result<()> {
        if !key_ok(key)
            || !public_json(value)
            || (self.config && !self.setting(key)?.accepts(value))
        {
            return Err(INVALID);
        }
        if value.to_string().len() > MAX_VALUE {
            return Err(LIMIT);
        }
        Ok(())
    }

    fn parse(&self, action: &str, mut args: Value) -> Result<Operation> {
        let (write, source) = match action {
            "desktop.data.list" => {
                let object = args.as_object_mut().ok_or(INVALID)?;
                let after = match object.remove("after") {
                    None => String::new(),
                    Some(Value::String(key)) if key_ok(&key) => key,
                    _ => return Err(INVALID),
                };
                let limit = object.remove("limit").map_or(Ok(DEFAULT_PAGE), |v| {
                    serde_json::from_value(v).map_err(|_| INVALID)
                })?;
                if !object.is_empty() || !(1..=MAX_PAGE).contains(&limit) {
                    return Err(INVALID);
                }
                return Ok(Operation::List { after, limit });
            }
            "desktop.data.get" | "desktop.scopedConfig.get" => {
                let Key { key } = serde_json::from_value(args).map_err(|_| INVALID)?;
                if !key_ok(&key) {
                    return Err(INVALID);
                }
                if self.config {
                    self.setting(&key)?;
                }
                return Ok(Operation::Get(key));
            }
            "desktop.scopedConfig.export" => {
                let Selection { keys } = serde_json::from_value(args).map_err(|_| INVALID)?;
                selection(keys.iter())?;
                for key in &keys {
                    self.setting(key)?;
                }
                return Ok(Operation::Export(keys));
            }
            "desktop.scopedConfig.import" => {
                if !args["backup"]["values"]
                    .as_array()
                    .is_some_and(|entries| entries.iter().all(Value::is_object))
                {
                    return Err(INVALID);
                }
                let request: Import = serde_json::from_value(args).map_err(|_| INVALID)?;
                let binding = request.backup.binding.clone();
                (self.restore(request)?, Some(binding))
            }
            "desktop.data.commit" | "desktop.scopedConfig.commit" => {
                if !args["changes"]
                    .as_array()
                    .is_some_and(|a| a.iter().all(Value::is_object))
                {
                    return Err(INVALID);
                }
                (serde_json::from_value(args).map_err(|_| INVALID)?, None)
            }
            _ => return Err(INVALID),
        };
        if write.expected_version >= MAX_VERSION {
            return Err(INVALID);
        }
        selection(write.changes.iter().map(|c| match c {
            Change::Put { key, .. } | Change::Remove { key, .. } => key,
        }))?;
        for change in &write.changes {
            match change {
                Change::Put { key, value } => self.validate(key, value)?,
                Change::Remove { key, delete: true } => {
                    if self.config {
                        self.setting(key)?;
                    }
                }
                Change::Remove { delete: false, .. } => return Err(INVALID),
            }
        }
        Ok(Operation::Write(write, source))
    }

    fn restore(&self, import: Import) -> Result<Commit> {
        let Import {
            expected_version,
            keys,
            backup,
        } = import;
        if backup.format != BACKUP_FORMAT || !work_plugin_api::is_digest(&backup.binding) {
            return Err(INVALID);
        }
        selection(keys.iter())?;
        selection(backup.values.iter().map(|item| &item.key))?;
        let mut changes = Vec::new();
        for Entry { key, value } in backup.values {
            self.validate(&key, &value)?;
            if keys.contains(&key) {
                changes.push(Change::Put { key, value });
            }
        }
        if changes.len() != keys.len() {
            return Err(INVALID);
        }
        Ok(Commit {
            expected_version,
            changes,
        })
    }
}
