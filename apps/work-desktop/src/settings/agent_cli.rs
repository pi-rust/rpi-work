//! Local paths for the executables launched by the node.

use crate::icons::icon;
use gpui::{Context, Div, FontWeight, PathPromptOptions, div, prelude::*, px};

use super::{Field, SaveStatus, SettingsRow, Shell, Updates};
use crate::updates::HostPathStatus;

const LOCAL_AGENTS: &[(&str, &str)] = &[
    ("rpi", "RPI"),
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

    pub(super) fn agent_backend_setting(&self, width: f32, cx: &Context<Self>) -> SettingsRow {
        let palette = self.palette;
        let selected = self.preferences.agent_backend.as_str();
        let catalog = self.settings.agent_backends.as_deref().unwrap_or_default();
        let loading = self.settings.agent_backends_request.is_some();
        let observed = !loading && self.node.is_some() && self.settings.agent_backends.is_ok();
        let known = |id: &str| LOCAL_AGENTS.iter().any(|&(agent, _)| agent == id);
        let mut agents = LOCAL_AGENTS.to_vec();
        agents.extend(
            catalog
                .iter()
                .filter(|b| !known(&b.id))
                .map(|b| (b.id.as_str(), b.name.as_str())),
        );
        if !agents.iter().any(|&(id, _)| id == selected) {
            agents.push((selected, selected));
        }
        let update = cx.global::<Updates>();
        let pending = update.staged_host();
        let rpi_path = pending
            .or(update.host_runtime.as_ref())
            .map(|host| host.path.as_path())
            .or(update.configured_host_path.as_deref())
            .map(super::host_path::display);
        let narrow = width < 520.0;
        let name_width = if narrow { 116.0 } else { 146.0 };
        let header = div()
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .py_1()
            .bg(palette.subtle)
            .child(self.text("Agent", 11.0, palette.muted).w(px(name_width)))
            .when(!narrow, |row| {
                row.child(
                    self.text(self.tr("节点状态", "Node status"), 11.0, palette.muted)
                        .w(px(88.0)),
                )
            })
            .child(self.text(
                self.tr("本机 CLI 路径", "Local CLI path"),
                11.0,
                palette.muted,
            ));
        let mut list = div()
            .w_full()
            .border_1()
            .border_color(palette.line)
            .rounded(px(8.0))
            .overflow_hidden()
            .child(header);
        for (index, (id, name)) in agents.into_iter().enumerate() {
            let entry = catalog.iter().find(|b| b.id == id);
            let available = id == "rpi" || entry.is_some_and(|b| b.available);
            let active = selected == id;
            let label = if available {
                self.tr("可用", "Available")
            } else if observed {
                self.tr("不可用", "Unavailable")
            } else {
                "—"
            };
            let state = div()
                .flex()
                .items_center()
                .gap_1()
                .child(div().size(px(5.0)).rounded_full().bg(if available {
                    palette.success
                } else {
                    palette.strong_line
                }))
                .child(self.text(label, 11.0, palette.muted));
            let state = self.navigation_tooltip(
                state.id(("backend-state", index)),
                entry
                    .and_then(|b| b.reason.as_deref())
                    .unwrap_or(label)
                    .to_owned(),
            );
            let radio = div()
                .flex_none()
                .size(px(14.0))
                .rounded_full()
                .border_1()
                .flex()
                .items_center()
                .justify_center()
                .border_color(if active {
                    palette.text
                } else {
                    palette.strong_line
                })
                .when(active, |ring| {
                    ring.child(div().size(px(7.0)).rounded_full().bg(palette.text))
                });
            let mut choice = self
                .setting_choice(("settings-agent-backend", index), "", false)
                .px_1()
                .w(px(name_width))
                .justify_start()
                .gap_2()
                .border_color(gpui::transparent_black())
                .tab_stop(available)
                .child(radio)
                .child(
                    self.text(name.to_owned(), 13.0, palette.text)
                        .min_w_0()
                        .truncate()
                        .when(active, |name| name.font_weight(FontWeight::SEMIBOLD)),
                );
            if available {
                let id = id.to_owned();
                choice = choice.on_click(cx.listener(move |shell, _, _, cx| {
                    if shell.preferences.agent_backend != id {
                        shell.preferences.agent_backend.clone_from(&id);
                        shell.save_device_preferences();
                        cx.notify();
                    }
                }));
            } else {
                choice = choice.cursor_default();
            }
            let identity = div()
                .flex_none()
                .flex()
                .when(narrow, |col| col.flex_col())
                .child(choice);
            let identity = if narrow {
                identity.child(div().pl(px(26.0)).child(state))
            } else {
                identity
                    .gap_2()
                    .items_center()
                    .child(div().w(px(88.0)).child(state))
            };
            let path = if id == "rpi" {
                rpi_path.as_deref()
            } else {
                self.preferences.agent_cli_paths.get(id).map(String::as_str)
            };
            let mut row = div()
                .flex()
                .items_center()
                .gap_2()
                .px_2()
                .py_1()
                .border_t_1()
                .border_color(palette.line)
                .child(identity);
            if let Some(&(agent, _)) = LOCAL_AGENTS.iter().find(|&&(agent, _)| agent == id) {
                let can_choose = self.settings.choosing_agent_cli.is_none()
                    && (agent != "rpi" || update.can_choose_host_path());
                row = row.child(self.agent_path_control(index, agent, path, can_choose, cx));
            } else {
                row = row.child(self.text("—", 12.0, palette.muted));
            }
            list = list.child(row);
        }
        let notice = if loading {
            Some(self.tr("正在读取节点后端…", "Loading node backends…"))
        } else if self.settings.agent_backends.is_err() {
            Some(self.tr("无法读取节点后端", "Could not load node backends"))
        } else if self.node.is_none() {
            Some(self.tr(
                "连接节点后可查看其他后端",
                "Connect to a node to see other backends",
            ))
        } else if selected != "rpi" && !catalog.iter().any(|b| b.id == selected && b.available) {
            Some(self.tr(
                "当前节点无法启动所选后端",
                "The selected backend is unavailable on this node",
            ))
        } else {
            None
        };
        let host_note = match &update.host_path_status {
            HostPathStatus::Verifying => {
                Some((self.tr("正在验证 rpi…", "Verifying rpi…"), palette.muted))
            }
            HostPathStatus::Failed(error) => Some((error.as_str(), palette.danger)),
            _ if pending.is_some() => Some((
                self.tr(
                    "RPI 路径将在下次启动本机工作台时启用。",
                    "The RPI path applies on the next local workbench start.",
                ),
                palette.muted,
            )),
            _ => None,
        };
        self.settings_row(
            Field::AgentBackend,
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap_1()
                .child(list)
                .when(
                    self.node.as_ref().is_some_and(|node| !node.is_local()),
                    |panel| {
                        panel.child(self.text(
                            self.tr(
                                "远程节点使用自己的 CLI 路径。",
                                "Remote nodes use their own CLI paths.",
                            ),
                            11.0,
                            palette.muted,
                        ))
                    },
                )
                .when_some(notice, |panel, text| {
                    panel.child(self.text(text, 12.0, palette.muted))
                })
                .when_some(host_note, |panel, (text, color)| {
                    panel.child(self.text(text.to_owned(), 12.0, color))
                })
                .when_some(self.settings.agent_cli_error.as_ref(), |panel, error| {
                    panel.child(self.text(error.clone(), 12.0, palette.danger))
                }),
        )
    }

    fn agent_path_control(
        &self,
        index: usize,
        agent: &'static str,
        path: Option<&str>,
        enabled: bool,
        cx: &Context<Self>,
    ) -> Div {
        let palette = self.palette;
        let display = path.map_or_else(
            || self.tr("自动检测", "Auto-detect").to_owned(),
            |value| {
                let path = std::path::Path::new(value);
                if value.chars().count() > 32
                    && let Some(parent) = path.parent().and_then(std::path::Path::file_name)
                    && let Some(file) = path.file_name()
                {
                    return std::path::Path::new("…")
                        .join(parent)
                        .join(file)
                        .display()
                        .to_string();
                }
                value.to_owned()
            },
        );
        let hint = if agent == "rpi" {
            self.tr("选择本机 RPI 可执行文件", "Choose the local RPI executable")
        } else {
            self.tr("选择本机 ACP 可执行文件", "Choose a local ACP executable")
        };
        let tip = path.map_or_else(|| hint.to_owned(), |path| format!("{path}\n{hint}"));
        let choose = self
            .setting_choice(("settings-choose-agent-cli", index), "", false)
            .flex_initial()
            .min_w_0()
            .px_2()
            .gap_2()
            .border_color(gpui::transparent_black())
            .tab_stop(enabled)
            .child(icon("folder", 14.0, palette.muted).flex_none())
            .child(
                self.text(
                    display,
                    12.0,
                    if path.is_some() {
                        palette.text
                    } else {
                        palette.muted
                    },
                )
                .min_w_0()
                .truncate(),
            )
            .when(!enabled, |button| button.opacity(0.6).cursor_default())
            .when(enabled, |button| {
                button.on_click(cx.listener(move |shell, _, _, cx| {
                    if agent == "rpi" {
                        shell.choose_host_path(cx);
                    } else {
                        shell.choose_agent_cli(agent, cx);
                    }
                }))
            });
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .child(self.navigation_tooltip(choose, tip))
            .when(agent != "rpi" && path.is_some(), |cell| {
                let reset = self
                    .setting_choice(("settings-reset-agent-cli", index), "", false)
                    .px_1()
                    .border_color(gpui::transparent_black())
                    .tab_stop(enabled)
                    .child(icon("refresh-cw", 13.0, palette.muted))
                    .when(!enabled, |button| button.opacity(0.6).cursor_default())
                    .when(enabled, |button| {
                        button.on_click(cx.listener(move |shell, _, _, cx| {
                            shell.set_agent_cli_path(agent, None, cx)
                        }))
                    });
                cell.child(
                    self.navigation_tooltip(
                        reset,
                        self.tr("恢复自动检测", "Restore auto-detection"),
                    ),
                )
            })
    }
}
