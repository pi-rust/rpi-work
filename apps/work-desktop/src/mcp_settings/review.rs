//! Settings-only inspection. No review state or tool names enter plugin outlets.
use super::{
    Shell, load,
    probe::{Failure, Outcome, Target},
};
use crate::shell::mcp_config::review::{Policy, Preset};
use gpui::{Context, Div, SharedString, div, prelude::*};
use serde_json::Value;

pub(super) struct Review {
    name: String,
    runtime: tokio::runtime::Id,
    registration: u64,
    preferences: u64,
    navigation: u64,
    request: Option<crate::data::AbortRead>,
    outcome: Option<Outcome>,
}

impl Shell {
    fn current_review(&self) -> Option<&Review> {
        let review = self.mcp_settings.review.as_ref()?;
        let node = self.node.as_ref()?;
        (self.settings.open
            && node.is_local()
            && self.has_plugin_slot(super::UiSlot::McpToolActions)
            && self.desktop_plugins.archives.revision == review.registration
            && self.desktop_plugins.preferences.revision() == review.preferences
            && self.mcp_settings.editor.is_none()
            && node.provider_request_runtime().handle().id() == review.runtime
            && self.navigation_revision == review.navigation)
            .then_some(review)
    }

    // A stale row must never cause a request to a replacement server. Check
    // both the in-memory configuration and the current local file.
    fn current_target(&self, name: &str) -> Option<Target> {
        let (path, config) = self.mcp_settings.config.as_ref()?;
        let server = config["mcpServers"].get(name)?;
        if !path.symlink_metadata().ok()?.is_file()
            || load(path).ok()?["mcpServers"].get(name)? != server
        {
            return None;
        }
        Target::read(server)
    }

    fn check_mcp(&mut self, name: &str, target: &Target, cx: &mut Context<Self>) {
        if !self
            .current_review()
            .is_some_and(|review| review.name == name && review.request.is_none())
        {
            return;
        }
        if self.current_target(name).as_ref() != Some(target) {
            self.mcp_changed(cx);
            return;
        }
        let Some(node) = self.node.as_ref() else {
            return;
        };
        let task = node
            .provider_request_runtime()
            .spawn(target.clone().check());
        let id = task.id();
        let review = self.mcp_settings.review.as_mut().expect("current review");
        review.request = Some(crate::data::AbortRead(task.abort_handle()));
        review.outcome = None;
        cx.spawn(async move |shell, cx| {
            let result = task.await.unwrap_or(Err(Failure::Connection));
            let _ = shell.update(cx, |shell, cx| {
                let Some(review) = shell.current_review() else {
                    return;
                };
                if review.request.as_ref().is_none_or(|r| r.0.id() != id) {
                    return;
                }
                if shell.current_target(&review.name).is_none() {
                    shell.mcp_changed(cx);
                    return;
                }
                let review = shell.mcp_settings.review.as_mut().expect("current review");
                review.request = None;
                review.outcome = Some(result);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn mcp_changed(&mut self, cx: &mut Context<Self>) {
        self.mcp_settings.review = None;
        self.mcp_settings.notice = Some((
            self.tr(
                "无法确认本机配置。请重新打开 MCP 服务器页。",
                "Could not verify the local configuration. Reopen MCP Servers.",
            )
            .into(),
            true,
        ));
        cx.notify();
    }

    pub(super) fn mcp_review(&self, name: &str, server: &Value, cx: &mut Context<Self>) -> Div {
        let review = self.current_review().filter(|r| r.name == name);
        let selected = review.is_some();
        let key = format!("mcp-review-{name}");
        let server_name = name.to_owned();
        let registration = self.desktop_plugins.archives.revision;
        let preferences = self.desktop_plugins.preferences.revision();
        let toggle = self
            .setting_choice(
                SharedString::from(key.clone()),
                self.tr("审核工具权限", "Review tool policy"),
                selected,
            )
            .debug_selector(move || crate::frame_probe::selector(key))
            .on_click(cx.listener(move |shell, _, _, cx| {
                let Some(node) = shell.node.as_ref().filter(|n| n.is_local()) else {
                    return;
                };
                if registration != shell.desktop_plugins.archives.revision
                    || preferences != shell.desktop_plugins.preferences.revision()
                    || !shell.has_plugin_slot(super::UiSlot::McpToolActions)
                {
                    return;
                }
                shell.mcp_settings.review = (!selected).then(|| Review {
                    name: server_name.clone(),
                    registration,
                    preferences,
                    runtime: node.provider_request_runtime().handle().id(),
                    navigation: shell.navigation_revision,
                    request: None,
                    outcome: None,
                });
                cx.notify();
            }));
        let mut card = div()
            .flex()
            .flex_col()
            .gap_1()
            .min_w_0()
            .child(div().child(toggle));
        let Some(review) = review else { return card };
        let policy = Policy::read(server);
        let muted = self.palette.muted;
        card = card.child(self.text(self.tr(
            "仅预览已配置的 mcp_call。deny 和数据库预设优先于 readOnly 名单。匹配名称无法保证只读，调用仍受会话权限和审批约束。",
            "Preview for configured mcp_call only. Deny rules and the database preset override the readOnly list. Names cannot guarantee safe reads. Session permissions and approvals still apply.",
        ), 12., muted));
        if let Some(policy) = &policy {
            let describe = |rules: &[String]| {
                if rules.is_empty() {
                    self.tr("空列表", "empty").to_owned()
                } else {
                    rules.join(", ")
                }
            };
            let allowed = policy
                .read_only
                .as_deref()
                .map(describe)
                .unwrap_or_else(|| self.tr("未限制", "unrestricted").into());
            let preset = match policy.preset {
                Some(Preset::Database) => self.tr("数据库", "database"),
                Some(Preset::Off) => self.tr("关闭", "off"),
                None if server.get("command").is_some() => {
                    self.tr("由适配器按命令判断", "inferred from command by adapter")
                }
                None => self.tr("默认关闭", "off by default"),
            };
            let summary = format!(
                "readOnly = {allowed} · deny = {} · preset = {preset}",
                describe(&policy.deny)
            );
            card = card.child(
                self.text(summary, 12., self.palette.text)
                    .debug_selector(|| crate::frame_probe::selector("mcp-policy-summary".into())),
            );
            if policy.read_only.as_ref().is_some_and(Vec::is_empty) {
                card = card.child(self.text(
                    self.tr(
                        "readOnly 为空列表时拒绝所有工具。",
                        "An empty allowlist denies every tool.",
                    ),
                    12.,
                    muted,
                ));
            }
        } else {
            card = card.child(self.text(self.tr(
                "无法预览 toolPolicy。请检查字段和匹配规则，预览仅支持名称、* 和 ?。",
                "Cannot preview toolPolicy. Check fields and patterns. Preview supports names, * and ? only.",
            ), 12., self.palette.danger).debug_selector(|| crate::frame_probe::selector("mcp-policy-unknown".into())));
        }
        let Some(target) = Target::read(server) else {
            return card.child(self.text(self.tr(
                "不支持检测。仅限已启用、无查询参数和请求头的 http://127.0.0.1:端口/mcp 或 http://[::1]:端口/mcp，端口至少为 1024。",
                "Check unavailable. Use an enabled HTTP server at 127.0.0.1 or [::1] with port 1024 or above, path /mcp and no headers or query.",
            ), 12., muted).debug_selector(|| crate::frame_probe::selector("mcp-check-unsupported".into())));
        };
        if review.request.is_some() {
            return card.child(self.text(
                self.tr("正在检查本机 MCP…", "Checking local MCP…"),
                12.,
                muted,
            ));
        }
        card = card.child(self.text(self.tr(
            "仅向上面的地址发送初始化和工具列表请求，不会执行工具或发送凭据。",
            "Send only initialization and list requests to the address above. No tools run and no credentials are sent.",
        ), 12., muted));
        let server_name = name.to_owned();
        card = card.child(
            div().child(
                self.setting_choice(
                    "mcp-check",
                    self.tr("检查连接并列出工具", "Check connection and list tools"),
                    false,
                )
                .debug_selector(|| crate::frame_probe::selector("mcp-check".into()))
                .on_click(
                    cx.listener(move |shell, _, _, cx| shell.check_mcp(&server_name, &target, cx)),
                ),
            ),
        );
        match &review.outcome {
            None => card,
            Some(Err(failure)) => card.child(
                self.text(
                    match failure {
                        Failure::Timeout => self.tr("检测超时。", "Check timed out."),
                        Failure::Connection => self.tr(
                            "无法连接或读取本机服务。",
                            "Could not connect to or read the local server.",
                        ),
                        Failure::Unsupported => self.tr(
                            "需要无状态 MCP 2025-06-18 服务，支持单页 JSON 工具列表。",
                            "Requires stateless MCP 2025-06-18 with a single JSON tools page.",
                        ),
                        Failure::Invalid => self.tr(
                            "无效的 MCP 响应或工具名称。",
                            "Invalid MCP response or tool name.",
                        ),
                        Failure::Limit => self.tr(
                            "响应过大或工具过多。",
                            "Response or tool count exceeds the limit.",
                        ),
                    },
                    12.,
                    self.palette.danger,
                )
                .debug_selector(|| crate::frame_probe::selector("mcp-check-failed".into())),
            ),
            Some(Ok(names)) => card
                .child(
                    self.text(
                        format!(
                            "{} · {}",
                            self.tr("检测成功，工具数", "Check succeeded, tool count"),
                            names.len()
                        ),
                        12.,
                        muted,
                    )
                    .debug_selector(|| crate::frame_probe::selector("mcp-check-success".into())),
                )
                .children(names.iter().map(|name| {
                    let (label, marker) = match policy.as_ref() {
                        Some(p) if p.denies_http(name) => {
                            (self.tr("策略拒绝", "Denied by policy"), "mcp-denied")
                        }
                        Some(_) => (
                            self.tr(
                                "策略允许，仍受审批约束",
                                "Policy allows, subject to approval",
                            ),
                            "mcp-allowed",
                        ),
                        None => (self.tr("策略未知", "Unknown policy"), "mcp-unknown"),
                    };
                    self.text(format!("{name} · {label}"), 12., self.palette.text)
                        .debug_selector(move || marker.into())
                })),
        }
    }
}
