//! Local paths for the executables launched by the node.

use gpui::{Context, Div, FontWeight, PathPromptOptions, SharedString, div, prelude::*};

use super::{SaveStatus, Shell, Updates};
use crate::updates::HostPathStatus;

const ACP_AGENTS: &[(&str, &str)] = &[
    ("claude", "Claude"),
    ("codex", "Codex"),
    ("opencode", "OpenCode"),
    ("pi", "Pi"),
];

impl Shell {
    fn choose_agent_cli(&mut self, agent: &'static str, cx: &mut Context<Self>) {
        if self.settings.choosing_agent_cli.is_some() {
            return;
        }
        self.settings.choosing_agent_cli = Some(agent);
        self.settings.agent_cli_error = None;
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(
                self.tr("选择 ACP CLI 可执行文件", "Choose an ACP CLI Executable")
                    .into(),
            ),
        });
        cx.spawn(async move |shell, cx| {
            let selection = picker.await;
            let _ = shell.update(cx, |shell, cx| {
                shell.settings.choosing_agent_cli = None;
                match selection {
                    Ok(Ok(Some(paths))) => {
                        if let Some(path) = paths.into_iter().next() {
                            if let Some(path) = path.to_str().filter(|value| super::file::valid_cli_path(value)) {
                                shell.set_agent_cli_path(agent, Some(path.to_owned()), cx);
                            } else {
                                shell.settings.agent_cli_error = Some(shell.tr(
                                    "请使用可在设置文件中保存的绝对路径。",
                                    "Choose an absolute path that can be saved in the settings file.",
                                ).into());
                            }
                        }
                    }
                    Ok(Ok(None)) => (),
                    _ => shell.settings.agent_cli_error = Some(shell.tr(
                        "无法打开文件选择器。",
                        "Could not open the file picker.",
                    ).into()),
                }
                cx.notify();
            });
        }).detach();
        cx.notify();
    }

    fn set_agent_cli_path(&mut self, agent: &str, path: Option<String>, cx: &mut Context<Self>) {
        if self.preferences.agent_cli_paths.get(agent) == path.as_ref() {
            return;
        }
        let previous = self.preferences.agent_cli_paths.clone();
        if let Some(path) = path {
            self.preferences
                .agent_cli_paths
                .insert(agent.to_owned(), path);
        } else {
            self.preferences.agent_cli_paths.remove(agent);
        }
        self.settings.agent_cli_error = None;
        self.save_device_preferences();
        if matches!(self.settings.save_status, SaveStatus::Failed) {
            self.preferences.agent_cli_paths = previous;
        } else {
            self.read_agent_backends(cx);
        }
        cx.notify();
    }

    pub(super) fn agent_cli_settings(&self, cx: &Context<Self>) -> Div {
        let palette = self.palette;
        let update = cx.global::<Updates>();
        let pending = update.staged_host();
        let rpi_path = pending
            .or(update.host_runtime.as_ref())
            .map(|host| host.path.as_path())
            .or(update.configured_host_path.as_deref())
            .map(super::host_path::display);
        let choosing = self.settings.choosing_agent_cli.is_some();
        let automatic = self.tr("自动检测", "Auto-detect");
        let choose = self.tr("选择文件", "Choose File");
        let rpi_note = match &update.host_path_status {
            HostPathStatus::Verifying => Some((self.tr("正在验证 rpi…", "Verifying rpi…"), false)),
            HostPathStatus::Failed(error) => Some((error.as_str(), true)),
            _ if pending.is_some() => Some((
                self.tr(
                    "下次启动本机工作台时启用。",
                    "Applies the next time the local workbench starts.",
                ),
                false,
            )),
            _ => None,
        };
        div()
            .flex()
            .flex_col()
            .gap_3()
            .border_t_1()
            .border_color(palette.line)
            .py_3()
            .child(self.text(self.tr("本机 Agent CLI 路径", "Local Agent CLI Paths"), 14.0, palette.text).font_weight(FontWeight::MEDIUM))
            .child(self.text(self.tr(
                "适用于本机新启动的进程。Claude、Codex、OpenCode 和 Pi 使用支持 ACP 的命令行入口。远程节点使用各自的配置。",
                "Applies to newly launched local processes. Claude, Codex, OpenCode, and Pi use ACP-compatible CLIs. Remote nodes use their own configuration.",
            ), 12.0, palette.muted))
            .child(self.agent_cli_row("rpi", "RPI", rpi_path.as_deref().unwrap_or(automatic))
                .child(self.setting_choice("settings-choose-rpi-cli", choose, false)
                    .flex_none()
                    .tab_stop(!choosing && update.can_choose_host_path())
                    .when(choosing || !update.can_choose_host_path(), |button| button.opacity(0.55).cursor_default())
                    .when(!choosing && update.can_choose_host_path(), |button| {
                        button.on_click(cx.listener(|shell, _, _, cx| shell.choose_host_path(cx)))
                    })))
            .when_some(rpi_note, |panel, (text, error)| {
                panel.child(self.text(text.to_owned(), 12.0, if error { palette.danger } else { palette.muted }))
            })
            .children(ACP_AGENTS.iter().enumerate().map(|(index, &(agent, name))| {
                let path = self.preferences.agent_cli_paths.get(agent).map(String::as_str);
                self.agent_cli_row(agent, name, path.unwrap_or(automatic))
                    .when(path.is_some(), |row| row.child(self.setting_choice(("settings-reset-agent-cli", index), automatic, false)
                        .flex_none()
                        .tab_stop(!choosing)
                        .when(choosing, |button| button.opacity(0.55).cursor_default())
                        .when(!choosing, |button| button.on_click(cx.listener(move |shell, _, _, cx| {
                            shell.set_agent_cli_path(agent, None, cx);
                        })))))
                    .child(self.setting_choice(("settings-choose-agent-cli", index), choose, false)
                        .flex_none()
                        .tab_stop(!choosing)
                        .when(choosing, |button| button.opacity(0.55).cursor_default())
                        .when(!choosing, |button| button.on_click(cx.listener(move |shell, _, _, cx| {
                            shell.choose_agent_cli(agent, cx);
                        }))))
            }))
            .when_some(self.settings.agent_cli_error.as_ref(), |panel, error| {
                panel.child(self.text(error.clone(), 12.0, palette.danger))
            })
    }

    fn agent_cli_row(&self, id: &str, name: &str, path: &str) -> Div {
        let path = path.to_owned();
        div().flex().items_center().gap_2().min_w_0().child(
            div()
                .flex_1()
                .min_w_0()
                .child(self.text(name.to_owned(), 13.0, self.palette.text))
                .child(
                    self.navigation_tooltip(
                        self.text(path.clone(), 12.0, self.palette.muted)
                            .id(SharedString::from(format!("settings-agent-cli-path-{id}")))
                            .truncate(),
                        path,
                    ),
                ),
        )
    }
}
