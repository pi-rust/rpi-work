//! Explicit worker recovery. The supervisor applies its normal cooldown and
//! registry checks. Never replay the previous operation or retain its payload.
use super::*;

#[derive(serde::Deserialize)]
pub(super) struct Status {
    running: bool,
    stopped: bool,
    failures: u64,
}

impl Shell {
    pub(super) fn project_action_controls(&self, plugin: &str, cx: &Context<Self>) -> Vec<Div> {
        self.pending_worker_actions(plugin)
            .enumerate()
            .map(|(index, (invocation, action, progress, available))| {
                let percent = progress.map_or_else(
                    || self.tr("已入队", "Queued").to_owned(),
                    |n| format!("{n}%"),
                );
                let label = format!("{} · {action} · {percent}", index + 1);
                let id = plugin.to_owned();
                let call = invocation.to_owned();
                let button = if available {
                    self.tr("请求取消", "Request cancellation")
                } else {
                    self.tr("等待取消回执", "Awaiting cancellation")
                };
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(self.text(label, 13., self.palette.text))
                    .child(
                        self.catalog_text_action(
                            SharedString::from(format!("cancel-worker-action/{call}")),
                            button,
                            available,
                        )
                        .debug_selector(|| format!("cancel-worker-action/{index}"))
                        .when(available, |b| {
                            b.on_click(cx.listener(move |shell, _, _, cx| {
                                if shell.settings.open
                                    && shell.automation_section()
                                        == Some("settings-plugin-management")
                                {
                                    shell.cancel_worker_action(&id, &call, cx);
                                }
                            }))
                        }),
                    )
            })
            .collect()
    }

    pub(super) fn worker_controls(&self, debugger: &Debugger, cx: &Context<Self>) -> Option<Div> {
        let status = debugger.device.as_ref()?;
        if self.desktop_plugins.preferences.safe_mode() {
            return None;
        }
        let state = if status.stopped {
            self.tr("已停止", "Stopped")
        } else if status.running {
            self.tr("运行中", "Running")
        } else if status.failures > 0 {
            self.tr("上次运行失败", "Last run failed")
        } else {
            self.tr("待命", "Idle")
        };
        let label = format!(
            "{} · {state} · {} {}",
            self.tr("设备后台", "Device worker"),
            self.tr("失败次数", "Failures"),
            status.failures
        );
        let id = debugger.plugin.clone();
        let request = Arc::downgrade(&debugger.request);
        let running = status.running;
        let signal = self
            .desktop_plugins
            .archives
            .records()
            .iter()
            .any(|record| {
                record.manifest.id == id
                    && record
                        .inspector_grants
                        .contains(work_plugin_api::Background::SIGNAL)
            });
        let signal_request = request.clone();
        let action = if running {
            self.tr("停止后台", "Stop worker")
        } else {
            self.tr("重新启动", "Restart worker")
        };
        Some(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_2()
                .child(self.text(label, 13., self.palette.text))
                .when(signal, |row| {
                    row.child(
                        self.catalog_text_action(
                            SharedString::from(format!("worker-signal/{id}")),
                            self.tr("发送唤醒信号", "Send wake signal"),
                            true,
                        )
                        .debug_selector(|| format!("worker-signal/{id}"))
                        .on_click(cx.listener(move |shell, _, _, cx| {
                            if let Some(request) = signal_request.upgrade() {
                                shell.control_worker(&request, running, true, cx);
                            }
                        })),
                    )
                })
                .child(
                    self.catalog_text_action(
                        SharedString::from(format!("worker-recovery/{id}")),
                        action,
                        true,
                    )
                    .debug_selector(|| format!("worker-recovery/{id}"))
                    .on_click(cx.listener(move |shell, _, _, cx| {
                        if let Some(request) = request.upgrade() {
                            shell.control_worker(&request, running, false, cx);
                        }
                    })),
                ),
        )
    }

    fn control_worker(
        &mut self,
        request: &Arc<()>,
        running: bool,
        signal: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(debugger) = self.resource_settings.plugins.debugger.as_ref() else {
            return;
        };
        let registry = &self.desktop_plugins.archives;
        if !self.settings.open
            || self.automation_section() != Some("settings-plugin-management")
            || self.desktop_plugins.preferences.safe_mode()
            || !Arc::ptr_eq(request, &debugger.request)
            || !debugger.local.as_ref().is_some_and(|s| s.current(self))
            || !debugger
                .device
                .as_ref()
                .is_some_and(|s| s.running == running)
            || !registry
                .records()
                .iter()
                .any(|r| debugger.current(r, registry.revision) && Debugger::supports_metrics(r))
        {
            return;
        }
        let Some(workers) = cx.try_global::<crate::PluginWorkers>() else {
            return;
        };
        let Some(node) = self.node.as_ref().filter(|n| n.is_local()) else {
            return;
        };
        let client = workers.0.client.clone();
        let plugin = debugger.plugin.clone();
        let digest = debugger.digest.clone();
        let revision = debugger.revision;
        let command = if signal {
            Command::Signal
        } else if running {
            Command::Stop
        } else {
            Command::Start
        };
        let Some(debugger) = self.resource_settings.plugins.debugger.as_mut() else {
            return;
        };
        debugger.device = None;
        debugger.metrics = Metrics::Loading;
        debugger.request = Arc::new(());
        let pending = Arc::downgrade(&debugger.request);
        let target = pending.clone();
        let task = node.provider_request_runtime().spawn(async move {
            client
                .invoke_if(&plugin, revision, &digest, command, move || {
                    target
                        .upgrade()
                        .map(|_| ())
                        .ok_or_else(|| "worker_control_expired".into())
                })
                .await
                .is_ok()
        });
        cx.spawn(async move |shell, cx| {
            let ok = task.await.unwrap_or(false);
            let _ = shell.update(cx, |shell, cx| {
                let Some(debugger) = shell.resource_settings.plugins.debugger.as_ref() else {
                    return;
                };
                if !pending
                    .upgrade()
                    .is_some_and(|p| Arc::ptr_eq(&p, &debugger.request))
                    || !debugger.local.as_ref().is_some_and(|s| s.current(shell))
                    || shell.desktop_plugins.preferences.safe_mode()
                {
                    return;
                }
                let id = debugger.plugin.clone();
                if !ok {
                    let message = shell.tr(
                        "后台状态未确认，请检查授权或等待冷却后刷新。",
                        "Worker state unconfirmed. Check grants or refresh after cooldown.",
                    );
                    shell.show_workbench_notice(message, Duration::from_secs(5), cx);
                }
                shell.inspect_plugin(&id, cx);
            });
        })
        .detach();
        cx.notify();
    }
}
