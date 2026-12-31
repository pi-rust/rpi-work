//! Discovery can follow a verified caller. Execution always requires the foreground.
use super::{Action, Reply, Request, Shell};
use gpui::{Context, PromptButton, PromptLevel, Window, prelude::*};
use serde_json::json;
use work_host::plugins::background::{Command, TOOL_GRANT};

// Plugin aliases never enter the built-in namespace. Keep the original
// request's session, expiry and cancellation handle during normalization.
pub(super) fn alias(id: &str) -> Option<(&str, &str)> {
    let (plugin, name) = id.strip_prefix("plugin/")?.split_once('/')?;
    (work_plugin_api::is_plugin_id(plugin) && work_plugin_api::is_plugin_id(name))
        .then_some((plugin, name))
}

pub(super) fn bind_alias(request: &mut Request) -> Result<(), String> {
    let Some((plugin, name)) = alias(&request.action) else {
        return Ok(());
    };
    let fields = request
        .arguments
        .as_object_mut()
        .ok_or("Expected plugin tool arguments")?;
    if fields.contains_key("plugin") || fields.contains_key("name") {
        return Err("Plugin identity is fixed by the action".into());
    }
    fields.insert("plugin".into(), json!(plugin));
    fields.insert("name".into(), json!(name));
    Ok(())
}

impl Shell {
    pub(super) fn dispatch_plugin_tool(
        &mut self,
        request: Request,
        action: Action,
        caller: Option<super::caller::Caller>,
        respond: impl FnOnce(Reply) + Send + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let eligible = |record: &&work_host::plugins::Record| {
            record.enabled
                && record.manifest.background.is_some()
                && record.inspector_grants.contains(TOOL_GRANT)
        };
        let registry = &self.desktop_plugins.archives;
        let Some(plugin) = request.arguments["plugin"].as_str() else {
            let providers = registry
                .records()
                .iter()
                .filter(eligible)
                .map(|r| &r.manifest.id)
                .collect::<Vec<_>>();
            respond(Ok(json!({"providers":providers})));
            return;
        };
        let Some(record) = registry
            .records()
            .iter()
            .filter(eligible)
            .find(|r| r.manifest.id == plugin)
        else {
            respond(Err("Tool provider unavailable".into()));
            return;
        };
        let Some(client) = cx
            .try_global::<crate::PluginWorkers>()
            .map(|w| w.0.client.clone())
        else {
            respond(Err("Worker runtime unavailable".into()));
            return;
        };
        let plugin = plugin.to_owned();
        let digest = record.sha256.clone();
        let revision = registry.revision;
        let navigation = self.navigation_revision;
        let background = caller.is_some();
        let caller = match caller {
            Some(caller) => caller,
            None => match super::caller::Caller::capture(self, &request.session, cx.entity_id()) {
                Ok(caller) => caller,
                Err(error) => return respond(Err(error)),
            },
        };
        let args = &request.arguments;
        let (command, answer) = if action == Action::PluginCallTool {
            let input = args["input"].clone();
            let name = args["name"].as_str().unwrap_or_default().to_owned();
            let registration = args["registration"].as_str().unwrap_or_default().to_owned();
            let title = self.tr(
                "允许调用后台插件工具？",
                "Allow this background plugin tool?",
            );
            let summary = self.tr(
                "参数将交给插件，结果会返回当前智能体。",
                "The plugin receives the arguments. The active agent receives the result.",
            );
            let detail = format!("{plugin} · {name}\n{summary}\n\n{input}");
            let prompt = window.prompt(
                PromptLevel::Warning,
                title,
                Some(&detail),
                &[
                    PromptButton::ok(self.tr("允许一次", "Allow once")),
                    PromptButton::cancel(self.tr("取消", "Cancel")),
                ],
                cx,
            );
            (
                Command::CallTool {
                    name,
                    registration,
                    input,
                },
                Some(prompt),
            )
        } else {
            (Command::ListTools, None)
        };
        let changed = self.plugin_ui.session_changes();
        let request = std::sync::Arc::new(request);
        cx.spawn_in(window, async move |this, cx| {
            let result = async {
                if let Some(prompt) = answer
                    && prompt.await != Ok(0)
                {
                    return Err("Tool request declined".into());
                }
                let check =
                    |shell: &Shell, window: &Window, cx: &gpui::App| -> Result<(), String> {
                        if shell.desktop_plugins.archives.revision != revision {
                            return Err("Plugin registration changed".into());
                        }
                        if background {
                            return caller.check(shell, &request, window, cx).map(drop);
                        }
                        if shell.navigation_revision != navigation {
                            return Err("Plugin tool request expired".into());
                        }
                        caller.check_foreground(shell, &request, window, cx)
                    };
                let task = this
                    .update_in(cx, |shell, window, cx| {
                        check(shell, window, cx)?;
                        let runtime = shell
                            .node
                            .as_ref()
                            .ok_or("Node unavailable")?
                            .provider_request_runtime();
                        let caller = request.clone();
                        Ok::<_, String>(runtime.spawn(async move {
                            client
                                .invoke_if(&plugin, revision, &digest, command, move || {
                                    if caller.expired()
                                        || !matches!(changed.has_changed(), Ok(false))
                                    {
                                        return Err("Plugin tool request cancelled".into());
                                    }
                                    Ok(())
                                })
                                .await
                        }))
                    })
                    .map_err(|_| "Workbench closed")??;
                let result = task.await.map_err(|_| "Plugin request interrupted")??;
                this.update_in(cx, |shell, window, cx| check(shell, window, cx))
                    .map_err(|_| "Workbench closed")??;
                Ok(result)
            }
            .await;
            cx.background_spawn(async move { respond(result) }).await;
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn structured_tool_call_requires_registration_and_rejects_identity_overrides() {
        let mut args =
            json!({"plugin":"demo","name":"count","registration":"f".repeat(64),"input":{"x":1}});
        assert!(Action::PluginCallTool.validate(&args).is_ok());
        args["session"] = json!("foreign");
        assert!(Action::PluginCallTool.validate(&args).is_err());
        args.as_object_mut().unwrap().remove("session");
        args["registration"] = json!("old");
        assert!(Action::PluginCallTool.validate(&args).is_err());
        assert!(Action::PluginTools.validate(&json!({})).is_ok());
    }
}
