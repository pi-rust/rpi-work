//! Local panel data admission. The bridge never accepts caller-supplied identities.
#[path = "scoped_data/vault.rs"]
mod vault;
use super::Shell;
use crate::data::Node;
use gpui::AppContext as _;
use gpui::{AsyncWindowContext, PromptButton, PromptLevel, WeakEntity, Window};
use serde_json::Value;
use std::sync::Arc;
#[cfg(all(test, target_os = "macos"))]
pub(in crate::shell::desktop_plugins::ui) use vault::mock_cipher;

#[cfg(target_os = "macos")]
pub(in crate::shell::desktop_plugins::ui) use vault::DesktopCipher;
use work_host::plugins::{DataScope, Store};
use work_plugin_api::UiScope;

const STALE: &str = "plugin_data_binding_expired";
const INVALID: &str = "plugin_data_invalid";
const MAX_REVIEW_KEYS: usize = 32;
const MAX_REVIEW_BYTES: usize = 4096;

struct Owner {
    node: Node,
    id: String,
    digest: String,
    revision: u64,
    scope: DataScope,
}

fn owner(
    shell: &Shell,
    token: &Arc<()>,
    navigation: Option<u64>,
    window: &Window,
) -> Option<Owner> {
    if !shell.live_inspector(token, window) || navigation != Some(shell.navigation_revision) {
        return None;
    }
    let node = shell.node.as_ref().filter(|n| n.is_local())?.clone();
    let doc = shell.plugin_ui.document_for(token)?;
    let binding = &doc.surface.binding;
    if shell.plugin_binding(binding.scope).as_ref() != Some(binding) {
        return None;
    }
    let project = binding.project.clone()?;
    let scope = match binding.scope {
        UiScope::Project => DataScope::Project(project),
        UiScope::Session => DataScope::Session(project, binding.session.clone()?),
        _ => return None,
    };
    let Some(Ok(Some(super::Document::Interactive(panel)))) = &doc.result else {
        return None;
    };
    if panel.mount.is_none() || panel.error.is_some() {
        return None;
    }
    Some(Owner {
        node,
        id: doc.surface.key.plugin.clone(),
        digest: panel.sha256.clone(),
        revision: doc.revision,
        scope,
    })
}

fn confirmation(cap: &str, args: &Value) -> Result<Option<String>, String> {
    if !matches!(
        cap,
        "desktop.scopedConfig.export" | "desktop.scopedConfig.import"
    ) {
        return Ok(None);
    }
    let keys = args["keys"]
        .as_array()
        .filter(|v| (1..=MAX_REVIEW_KEYS).contains(&v.len()))
        .ok_or(INVALID)?;
    let mut lines = Vec::new();
    for key in keys {
        let name = key
            .as_str()
            .filter(|s| {
                !s.is_empty()
                    && s.len() <= 128
                    && s.bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
            })
            .ok_or(INVALID)?;
        let line = if cap == "desktop.scopedConfig.import" {
            let values = args["backup"]["values"].as_array().ok_or(INVALID)?;
            let mut matches = values.iter().filter(|v| v["key"] == *key);
            let value = &matches.next().ok_or(INVALID)?["value"];
            if matches.next().is_some() || !(value.is_boolean() || value.is_string()) {
                return Err(INVALID.into());
            }
            format!("{name} = {}", value.to_string().escape_debug())
        } else {
            name.to_owned()
        };
        if lines.contains(&line) {
            return Err(INVALID.into());
        }
        lines.push(line);
    }
    let detail = lines.join("\n");
    if detail.len() > MAX_REVIEW_BYTES {
        return Err(INVALID.into());
    }
    Ok(Some(detail))
}

fn vault_review(cap: &str, args: &Value) -> Result<String, String> {
    let item = args.as_object().ok_or(INVALID)?;
    match cap {
        "desktop.vault.get" if item.is_empty() => return Ok(String::new()),
        "desktop.vault.clear" if item.len() == 1 => {}
        "desktop.vault.set" if item.len() == 2 && args["value"].is_object() => {}
        _ => return Err(INVALID.into()),
    }
    Ok(args["expectedVersion"].as_u64().ok_or(INVALID)?.to_string())
}

pub(super) async fn invoke(
    shell: &WeakEntity<Shell>,
    cx: &mut AsyncWindowContext,
    token: &Arc<()>,
    cap: &str,
    args: Value,
    navigation: Option<u64>,
) -> Result<Value, String> {
    let encrypted = matches!(
        cap,
        "desktop.vault.get" | "desktop.vault.set" | "desktop.vault.clear"
    );
    use work_core::components::workflow;
    let command = workflow::OPERATIONS
        .contains(&cap)
        .then(|| workflow::Request::parse(cap, args.clone()))
        .transpose()?;
    let prompt = if command.is_some() {
        // Only a validated numeric program and opaque IDs may reach the prompt.
        if args.to_string().len() > MAX_REVIEW_BYTES {
            return Err(workflow::INVALID.into());
        }
        (cap != workflow::LIST).then(|| args.to_string())
    } else if encrypted {
        Some(vault_review(cap, &args)?)
    } else {
        confirmation(cap, &args)?
    };
    let (binding, answer) = cx
        .update(|window, cx| {
            shell.update(cx, |shell, cx| {
                let binding = owner(shell, token, navigation, window)?;
                if command.is_some() && !matches!(binding.scope, DataScope::Project(_)) {
                    return None;
                }
                let answer = prompt.map(|detail| {
                    let title = if command.is_some() {
                        match cap {
                            workflow::CREATE => shell
                                .tr("保存本机数字工作流？", "Save this local numeric workflow?"),
                            workflow::ADVANCE => shell.tr(
                                "继续本机计算并保存检查点？",
                                "Continue local calculations and save checkpoints?",
                            ),
                            workflow::CONFIRM => {
                                shell.tr("确认此工作流的数值？", "Confirm this workflow value?")
                            }
                            workflow::CANCEL => {
                                shell.tr("取消本机工作流？", "Cancel this local workflow?")
                            }
                            workflow::REMOVE => shell.tr(
                                "永久删除此工作流记录？",
                                "Permanently remove this workflow record?",
                            ),
                            _ => unreachable!(),
                        }
                    } else if cap == "desktop.vault.get" {
                        shell.tr(
                            "允许插件读取本机加密文档？",
                            "Allow this plugin to read its encrypted document?",
                        )
                    } else if cap == "desktop.vault.set" {
                        shell.tr(
                            "允许插件覆盖本机加密文档？",
                            "Let this plugin replace its encrypted document?",
                        )
                    } else if cap == "desktop.vault.clear" {
                        shell.tr(
                            "删除此插件的本机加密文档？",
                            "Delete this plugin’s local encrypted document?",
                        )
                    } else if cap == "desktop.scopedConfig.import" {
                        shell.tr("恢复所选插件配置？", "Restore selected plugin settings?")
                    } else {
                        shell.tr(
                            "允许插件备份所选配置？",
                            "Allow this plugin to back up selected settings?",
                        )
                    };
                    let label = match binding.scope {
                        DataScope::Project(_) => shell.tr("当前项目", "Current project"),
                        DataScope::Session(..) => shell.tr("当前会话", "Current session"),
                    };
                    let detail = if encrypted && cap != "desktop.vault.get" {
                        let revision = shell.tr("当前版本", "Expected version");
                        format!("{} · {label}\n{revision} {detail}", binding.id)
                    } else {
                        format!("{} · {label}\n{detail}", binding.id)
                    };
                    window.prompt(
                        PromptLevel::Warning,
                        title,
                        Some(&detail),
                        &[
                            PromptButton::cancel(shell.tr("取消", "Cancel")),
                            PromptButton::ok(shell.tr("确认", "Confirm")),
                        ],
                        cx,
                    )
                });
                Some((binding, answer))
            })
        })
        .map_err(|_| STALE)?
        .map_err(|_| STALE)?
        .ok_or(STALE)?;
    if let Some(answer) = answer
        && answer.await != Ok(1)
    {
        return Err("plugin_data_cancelled".into());
    }
    let (revision, id, digest, action) = (
        binding.revision,
        binding.id.clone(),
        binding.digest.clone(),
        cap.to_string(),
    );
    let guard = cx
        .background_spawn(
            async move { Store::admit_inspector_call(revision, &id, &digest, &action) },
        )
        .await?;
    let valid = |cx: &mut AsyncWindowContext| {
        cx.update(|window, cx| {
            shell.update(cx, |shell, _| {
                owner(shell, token, navigation, window).is_some_and(|current| {
                    current.revision == binding.revision
                        && current.id == binding.id
                        && current.digest == binding.digest
                        && current.scope == binding.scope
                        && current.node.same_connection(&binding.node)
                })
            })
        })
        .ok()
        .and_then(Result::ok)
            == Some(true)
    };
    if !valid(cx) {
        return Err(STALE.into());
    }
    let scope = binding.scope.clone();
    let client = command.as_ref().map(|_| binding.node.resource_client());
    let result = cx
        .background_spawn(async move {
            if let Some(request) = command {
                let DataScope::Project(project) = scope else {
                    return Err(STALE.to_owned());
                };
                guard.workflow(&client.ok_or(STALE)?, &project, &request)
            } else if encrypted {
                guard.vault_data(scope, args, &vault::DesktopCipher)
            } else {
                guard.scoped_data(scope, args)
            }
        })
        .await;
    if !valid(cx) {
        return Err(STALE.into());
    }
    result
}

#[cfg(test)]
#[test]
fn transfers_preview_only_explicit_keys_and_reject_ambiguous_values() {
    use serde_json::json;
    let mut input = json!({"keys":["enabled"],"backup":{"values":[{"key":"enabled","value":true},{"key":"untouched","value":"hidden"}]}});
    assert_eq!(
        confirmation("desktop.scopedConfig.import", &input)
            .unwrap()
            .as_deref(),
        Some("enabled = true")
    );
    input["backup"]["values"][1]["key"] = json!("enabled");
    assert!(confirmation("desktop.scopedConfig.import", &input).is_err());
    assert!(confirmation("desktop.scopedConfig.export", &json!({"keys":["x\nspoof"]})).is_err());
}

#[cfg(test)]
#[test]
fn vault_confirmation_never_previews_data_or_accepts_a_scope_override() {
    use serde_json::json;
    assert_eq!(vault_review("desktop.vault.get", &json!({})).unwrap(), "");
    assert_eq!(
        vault_review(
            "desktop.vault.set",
            &json!({"expectedVersion":3,"value":{"sample":"demo"}})
        )
        .unwrap(),
        "3"
    );
    assert_eq!(
        vault_review("desktop.vault.clear", &json!({"expectedVersion":5})).unwrap(),
        "5"
    );
    assert!(vault_review("desktop.vault.clear", &json!({})).is_err());
    assert!(vault_review("desktop.vault.get", &json!({"session":"other"})).is_err());
    assert!(
        vault_review(
            "desktop.vault.set",
            &json!({"expectedVersion":0,"value":[],"project":"other"})
        )
        .is_err()
    );
}
