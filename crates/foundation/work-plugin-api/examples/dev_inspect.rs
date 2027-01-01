//! Offline SDK adapter. Only read an uncompressed archive from stdin. No installation or execution.
use serde_json::{Value, json};
use std::io::{self, Read};
use work_plugin_api::{
    Archive, BROWSER_OPERATIONS, Contribution, MAX_ARCHIVE_BYTES, PROJECT_OPERATIONS,
    PROJECT_WORKER_CONTROLS, SESSION_OPERATIONS, TAKE_SLASH_COMMAND,
};

fn inspect(host: &str, bytes: &[u8]) -> Result<Value, String> {
    let archive = Archive::parse(bytes, host)?;
    let manifest = archive.manifest();
    let bundle = archive.inspector_bundle();
    let mut panels = Vec::new();
    let mut slots = Vec::new();
    for item in &manifest.contributions {
        let Contribution::Ui {
            id, slot, scope, ..
        } = item
        else {
            continue;
        };
        slots.push(json!({"id": id, "slot": slot.wire_name(), "scope": scope}));
        if let Some(html) = bundle.and_then(|bundle| bundle.html(id)) {
            panels.push(json!({"id": id, "html": html, "scope": scope, "slot": slot.wire_name(), "bytes": html.len()}));
        }
    }
    let mut actions = serde_json::Map::new();
    if let Some(bundle) = bundle {
        for (id, spec) in bundle.actions() {
            let name = spec.capability.as_str();
            let project = work_component_api::workflow::OPERATIONS.contains(&name)
                || PROJECT_OPERATIONS.contains(&name)
                || SESSION_OPERATIONS.contains(&name)
                || PROJECT_WORKER_CONTROLS.contains(&name);
            // Mirror desktop action_in_slot for the empty-argument admission probe.
            let inspector = BROWSER_OPERATIONS.contains(&name)
                || matches!(
                    name,
                    TAKE_SLASH_COMMAND
                        | "desktop.setProjectEntries"
                        | "desktop.startAgentFlow"
                        | "desktop.controlAgentFlow"
                        | "desktop.observeAgentFlow"
                        | "desktop.openAgentFlowWorker"
                );
            let limited = manifest
                .limits
                .as_ref()
                .is_some_and(|limits| !limits.allows(name, id, &json!({})));
            actions.insert(
                id.clone(),
                json!({"capability": name, "localOnly": spec.local_only,
                "projectOnly": project, "inspectorOnly": inspector, "deniedEmptyArgs": limited}),
            );
        }
    }
    Ok(json!({
        "host": host, "requires": manifest.engines.work, "plugin": manifest.id, "version": manifest.version,
        "schemaVersion": manifest.schema_version, "sha256": archive.sha256(), "archiveBytes": bytes.len(),
        "actions": actions, "slots": slots, "nested": manifest.slots, "panels": panels,
        "workerPermissions": manifest.background.as_ref().map(|b| &b.permissions),
        "dependencies": manifest.dependencies, "external": manifest.external_dependencies().collect::<Vec<_>>(),
        "limited": manifest.limits.is_some(), "target": work_plugin_api::target()
    }))
}

fn main() -> Result<(), String> {
    let host = std::env::args().nth(1).ok_or("Missing host version")?;
    let mut bytes = Vec::new();
    io::stdin()
        .take(MAX_ARCHIVE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    match inspect(&host, &bytes) {
        Ok(value) => println!("{value}"),
        Err(error) => {
            println!("{}", json!({"error": error}));
            std::process::exit(1);
        }
    }
    Ok(())
}
