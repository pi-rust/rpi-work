//! Device-owned ACP profiles. Node catalogs never supply local commands.
use super::{AgentBackendOption, Locale, Preferences, Shell, local_agents};
use gpui::{
    Context, Div, Entity, FocusHandle, Focusable, PathPromptOptions, PromptButton, PromptLevel,
    Subscription, Task, Window, div, prelude::*,
};
use gpui_component::input::{Input, InputEvent, InputState};
use std::path::Path;
use work_host::managed_acp::{self, AgentProfile, Check};

pub(super) fn invalid_profile(locale: Locale) -> &'static str {
    locale.text(
        "请检查智能体名称和启动参数，每行填写一个参数。",
        "Check the agent name and enter one argument per line.",
    )
}

#[derive(Clone, PartialEq)]
struct Entry {
    id: String,
    path: String,
    profile: AgentProfile,
}

pub(super) struct Editor {
    pub(super) focus: FocusHandle,
    original: Option<Entry>,
    name: Entity<InputState>,
    path: Entity<InputState>,
    args: Entity<InputState>,
    error: Option<&'static str>,
    picker: Option<Task<()>>,
    probe: Option<Task<()>>,
    result: Option<Check>,
    _events: Vec<Subscription>,
}

impl Editor {
    pub(super) fn inputs(&self) -> [&Entity<InputState>; 3] {
        [&self.name, &self.path, &self.args]
    }
}

impl Preferences {
    fn custom_name<'a>(&'a self, id: &'a str) -> &'a str {
        self.agent_profiles.get(id).map_or(id, |p| p.name.as_str())
    }

    fn custom_entry(&self, id: &str) -> Option<Entry> {
        if local_agents().any(|(key, _)| key == id) {
            return None;
        }
        Some(Entry {
            id: id.into(),
            path: self.agent_cli_paths.get(id)?.clone(),
            profile: self
                .agent_profiles
                .get(id)
                .cloned()
                .unwrap_or_else(|| AgentProfile {
                    name: id.into(),
                    args: vec![],
                }),
        })
    }

    pub(super) fn agent_rows<'a>(
        &'a self,
        local: bool,
        catalog: &'a [AgentBackendOption],
    ) -> Vec<(&'a str, &'a str)> {
        let mut rows: Vec<(&'a str, &'a str)> = local_agents().collect();
        if local {
            rows.extend(
                self.agent_cli_paths
                    .keys()
                    .filter(|id| !local_agents().any(|(key, _)| key == *id))
                    .map(|id| (id.as_str(), self.custom_name(id))),
            );
        }
        for item in catalog {
            if !rows.iter().any(|&(id, _)| id == item.id) {
                rows.push((&item.id, &item.name));
            }
        }
        if !rows.iter().any(|&(id, _)| id == self.agent_backend) {
            rows.push((&self.agent_backend, &self.agent_backend));
        }
        rows
    }
}

impl Shell {
    pub(super) fn can_manage_custom_acp(&self) -> bool {
        self.node.as_ref().is_none_or(crate::data::Node::is_local)
    }

    pub(in crate::shell) fn agent_display_name<'a>(&'a self, id: &'a str) -> &'a str {
        if let Some((_, name)) = local_agents().find(|(key, _)| *key == id) {
            return name;
        }
        if self.can_manage_custom_acp() {
            self.preferences.custom_name(id)
        } else {
            id
        }
    }

    pub(super) fn open_custom_acp(
        &mut self,
        id: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_manage_custom_acp() || self.active_settings_modal_focus().is_some() {
            return;
        }
        let original = id.and_then(|id| self.preferences.custom_entry(id));
        if id.is_some() && original.is_none() {
            return;
        }
        let name = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(self.tr("例如 CodeBuddy", "e.g. CodeBuddy"))
                .default_value(
                    original
                        .as_ref()
                        .map(|e| e.profile.name.clone())
                        .unwrap_or_default(),
                )
        });
        let path = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(self.tr("可执行文件的绝对路径", "Absolute path to the executable"))
                .default_value(
                    original
                        .as_ref()
                        .map(|e| e.path.clone())
                        .unwrap_or_default(),
                )
        });
        const ARG_ROWS: usize = 2;
        let args = cx.new(|cx| {
            InputState::new(window, cx)
                .multi_line(true)
                .rows(ARG_ROWS)
                .placeholder(self.tr("例如 --acp", "e.g. --acp"))
                .default_value(
                    original
                        .as_ref()
                        .map(|e| e.profile.args.join("\n"))
                        .unwrap_or_default(),
                )
        });
        let events = [&name, &path, &args]
            .into_iter()
            .map(|input| {
                cx.subscribe(input, |shell, _, event, cx| {
                    if matches!(event, InputEvent::Change)
                        && let Some(editor) = &mut shell.settings.custom_acp
                    {
                        editor.error = None;
                        editor.result = None;
                        editor.probe = None;
                        cx.notify();
                    }
                })
            })
            .collect();
        name.focus_handle(cx).focus(window);
        self.settings.agent_cli_error = None;
        self.settings.custom_acp = Some(Editor {
            focus: cx.focus_handle(),
            original,
            name,
            path,
            args,
            error: None,
            picker: None,
            probe: None,
            result: None,
            _events: events,
        });
        cx.notify();
    }

    pub(super) fn close_custom_acp_modal(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.settings.custom_acp.take().is_none() {
            return false;
        }
        self.focus_settings_title(window);
        cx.notify();
        true
    }

    fn choose_custom_acp_path(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let locale = self.preferences.locale;
        let Some(editor) = &mut self.settings.custom_acp else {
            return;
        };
        if editor.picker.is_some() {
            return;
        }
        let input = editor.path.clone();
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(
                locale
                    .text("选择 ACP 可执行文件", "Choose ACP executable")
                    .into(),
            ),
        });
        editor.picker = Some(cx.spawn_in(window, async move |shell, cx| {
            let result = picker.await;
            let _ = cx.update(|window, cx| {
                shell.update(cx, |shell, cx| {
                    let Some(editor) = shell
                        .settings
                        .custom_acp
                        .as_mut()
                        .filter(|e| e.path == input)
                    else {
                        return;
                    };
                    editor.picker = None;
                    match result {
                        Ok(Ok(Some(paths))) => {
                            if let Some(path) = paths.first() {
                                if let Some(value) =
                                    path.to_str().filter(|s| super::file::valid_cli_path(s))
                                {
                                    input.update(cx, |i, cx| {
                                        i.set_value(value.to_owned(), window, cx)
                                    });
                                    if editor.name.read(cx).value().is_empty()
                                        && let Some(stem) =
                                            path.file_stem().and_then(|s| s.to_str())
                                    {
                                        editor.name.update(cx, |i, cx| {
                                            i.set_value(stem.to_owned(), window, cx)
                                        });
                                    }
                                } else {
                                    editor.error = Some(locale.text(
                                        "请选择有效的绝对路径。",
                                        "Choose a valid absolute path.",
                                    ));
                                }
                            }
                        }
                        Ok(Ok(None)) => (),
                        _ => {
                            editor.error =
                                Some(locale.text(
                                    "无法打开文件选择器。",
                                    "Could not open the file picker.",
                                ))
                        }
                    }
                    cx.notify();
                })
            });
        }));
        cx.notify();
    }

    fn custom_draft(&self, cx: &Context<Self>) -> Result<Entry, &'static str> {
        let e = self.settings.custom_acp.as_ref().expect("open editor");
        let profile = AgentProfile {
            name: e.name.read(cx).value().trim().into(),
            args: e
                .args
                .read(cx)
                .value()
                .lines()
                .filter(|line| !line.trim().is_empty())
                .map(str::to_owned)
                .collect(),
        };
        let path = e.path.read(cx).value().to_string();
        if !profile.valid() {
            return Err(invalid_profile(self.preferences.locale));
        }
        if !super::file::valid_cli_path(&path) || !managed_acp::valid_executable(Path::new(&path)) {
            return Err(self.tr(
                "请选择本机可执行文件，Windows 请选择 .exe。",
                "Choose a local executable (.exe on Windows).",
            ));
        }
        let id = e.original.as_ref().map_or_else(
            || format!("acp-{}", uuid::Uuid::new_v4().simple()),
            |e| e.id.clone(),
        );
        if local_agents().any(|(_, name)| name.eq_ignore_ascii_case(&profile.name))
            || self.preferences.agent_cli_paths.keys().any(|key| {
                key != &id
                    && self
                        .preferences
                        .custom_name(key)
                        .eq_ignore_ascii_case(&profile.name)
            })
        {
            return Err(self.tr(
                "名称已被使用，请换一个名称。",
                "This name is already in use.",
            ));
        }
        Ok(Entry { id, path, profile })
    }

    fn submit_custom_acp(&mut self, test: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_manage_custom_acp()
            || self
                .settings
                .custom_acp
                .as_ref()
                .is_none_or(|e| e.picker.is_some() || e.probe.is_some())
        {
            return;
        }
        let draft = self.custom_draft(cx);
        let editor = self.settings.custom_acp.as_mut().unwrap();
        let entry = match draft {
            Ok(entry) => entry,
            Err(error) => {
                editor.error = Some(error);
                cx.notify();
                return;
            }
        };
        editor.error = None;
        if test {
            let Some(node) = self.node.as_ref().filter(|n| n.is_local()) else {
                return;
            };
            let target = editor.path.entity_id();
            let task = node.provider_request_runtime().spawn(async move {
                managed_acp::check_custom(Path::new(&entry.path), &entry.profile).await
            });
            let abort = crate::data::AbortRead(task.abort_handle());
            editor.result = None;
            editor.probe = Some(cx.spawn(async move |shell, cx| {
                let _abort = abort;
                let result = task.await.unwrap_or(Check::Failed);
                let _ = shell.update(cx, |shell, cx| {
                    if let Some(editor) = shell
                        .settings
                        .custom_acp
                        .as_mut()
                        .filter(|e| e.path.entity_id() == target)
                    {
                        editor.probe = None;
                        editor.result = Some(result);
                        cx.notify();
                    }
                });
            }));
        } else {
            let original = editor.original.clone();
            match self.persist_custom_acp(&entry, original.as_ref(), false, cx) {
                Ok(()) => {
                    self.close_custom_acp_modal(window, cx);
                }
                Err(err) => self.settings.custom_acp.as_mut().unwrap().error = Some(err),
            }
        }
        cx.notify();
    }

    fn persist_custom_acp(
        &mut self,
        entry: &Entry,
        expected: Option<&Entry>,
        remove: bool,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        let id = &entry.id;
        self.reload_device_preferences(cx);
        if !self.can_manage_custom_acp()
            || self.preferences.custom_entry(id).as_ref() != expected
            || local_agents().any(|(key, _)| key == id)
        {
            return Err(self.tr(
                "智能体配置已更改，请重新打开。",
                "Agent settings changed. Reopen the editor.",
            ));
        }
        if remove && self.preferences.agent_backend == *id {
            return Err(self.tr(
                "请先切换默认智能体。",
                "Choose another default agent first.",
            ));
        }
        let mut prefs = Preferences::from_value(&self.preferences.value());
        if remove {
            prefs.agent_cli_paths.remove(id);
            prefs.agent_profiles.remove(id);
        } else {
            prefs.agent_cli_paths.insert(id.clone(), entry.path.clone());
            prefs
                .agent_profiles
                .insert(id.clone(), entry.profile.clone());
        }
        self.settings.file.save(&mut prefs).map_err(|_| {
            self.tr(
                "保存失败，原配置已保留。",
                "Save failed. Original settings retained.",
            )
        })?;
        self.preferences = prefs;
        self.device_preferences_changed();
        self.settings.save_status = super::SaveStatus::Saved;
        self.settings.agent_cli_error = None;
        self.settings.setup = Default::default();
        self.creation.clear_agent_error(id);
        self.composer.config.close_menu();
        self.read_agent_backends(cx);
        Ok(())
    }

    pub(super) fn confirm_custom_acp_removal(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_manage_custom_acp() {
            return;
        }
        let Some(entry) = self.preferences.custom_entry(id) else {
            return;
        };
        if self.preferences.agent_backend == id {
            self.settings.agent_cli_error = Some(
                self.tr(
                    "请先切换默认智能体。",
                    "Choose another default agent first.",
                )
                .into(),
            );
            cx.notify();
            return;
        }
        let title = self
            .tr("移除智能体“{name}”？", "Remove “{name}”?")
            .replace("{name}", &entry.profile.name);
        let answer = window.prompt(
            PromptLevel::Warning,
            &title,
            Some(self.tr(
                "保留本机程序和聊天记录。已有会话可能无法恢复。",
                "The program and history will remain. Existing chats may no longer resume.",
            )),
            &[
                PromptButton::ok(self.tr("移除", "Remove")),
                PromptButton::cancel(self.tr("取消", "Cancel")),
            ],
            cx,
        );
        cx.spawn(async move |shell, cx| {
            if answer.await == Ok(0) {
                let _ = shell.update(cx, |shell, cx| {
                    if !shell.settings.open || shell.settings.section != super::Section::Agents {
                        return;
                    }
                    if let Err(error) = shell.persist_custom_acp(&entry, Some(&entry), true, cx) {
                        shell.settings.agent_cli_error = Some(error.into());
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(super) fn custom_acp_modal(&self, viewport: (f32, f32), cx: &Context<Self>) -> Option<Div> {
        let e = self.settings.custom_acp.as_ref()?;
        let p = self.palette;
        let busy = e.picker.is_some() || e.probe.is_some();
        let testable = !busy && self.node.as_ref().is_some_and(|n| n.is_local());
        let label = |text: &'static str| self.text(text, 13., p.text);
        let status = if e.probe.is_some() {
            Some(self.tr("正在测试连接…", "Testing connection…"))
        } else {
            e.result.map(|r| match r {
                Check::Ready => self.tr("连接成功", "Connected"),
                Check::SignIn => self.tr(
                    "请先登录或配置模型。",
                    "Sign in or configure a model first.",
                ),
                Check::Timeout => self.tr("连接超时。", "Connection timed out."),
                Check::Failed => self.tr(
                    "连接失败，请检查程序和启动参数。",
                    "Check the executable and arguments.",
                ),
            })
        };
        let browse = self
            .dialog_button(
                "custom-acp-browse",
                self.tr("选择文件…", "Browse…"),
                !busy,
                false,
            )
            .when(!busy, |b| {
                b.tab_index(0)
                    .on_click(cx.listener(|s, _, w, cx| s.choose_custom_acp_path(w, cx)))
            });
        let path = div()
            .flex()
            .items_center()
            .gap_2()
            .child(div().flex_1().min_w_0().child(Input::new(&e.path)))
            .child(browse);
        let test = self
            .dialog_button(
                "custom-acp-test",
                self.tr("测试连接", "Test connection"),
                testable,
                false,
            )
            .when(testable, |b| {
                b.tab_index(0)
                    .on_click(cx.listener(|s, _, w, cx| s.submit_custom_acp(true, w, cx)))
            });
        let cancel = self
            .dialog_button("custom-acp-cancel", self.tr("取消", "Cancel"), true, false)
            .tab_index(0)
            .on_click(cx.listener(|s, _, w, cx| {
                s.close_custom_acp_modal(w, cx);
            }));
        let save = self
            .dialog_button("custom-acp-save", self.tr("保存", "Save"), !busy, true)
            .debug_selector(|| "custom-acp-save".into())
            .when(!busy, |b| {
                b.tab_index(0)
                    .on_click(cx.listener(|s, _, w, cx| s.submit_custom_acp(false, w, cx)))
            });
        let actions = div()
            .flex()
            .items_center()
            .flex_wrap()
            .gap_2()
            .child(test)
            .child(div().flex_1())
            .child(cancel)
            .child(save);
        let color = if e.error.is_some() || matches!(e.result, Some(Check::Failed | Check::Timeout))
        {
            p.danger
        } else if e.result == Some(Check::Ready) {
            p.success
        } else {
            p.muted
        };
        let hint = self.tr("仅使用可信的 ACP 程序。测试会启动程序并创建空白会话，不发送消息。", "Use a trusted ACP program. Testing starts it with an empty session and sends no prompt.");
        let args = self.tr(
            "启动参数（可选，每行一个，无需引号）",
            "Arguments (optional, one per line, no quotes needed)",
        );
        let content = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(label(self.tr("名称", "Name")))
                    .child(Input::new(&e.name)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(label(self.tr("可执行文件", "Executable")))
                    .child(path),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(label(args))
                    .child(Input::new(&e.args)),
            )
            .child(self.text(hint, 12., p.muted))
            .when_some(e.error.or(status), |body, text| {
                body.child(self.text(text, 12., color))
            })
            .child(actions);
        let title = if e.original.is_some() {
            self.tr("编辑 ACP 智能体", "Edit ACP agent")
        } else {
            self.tr("添加自定义 ACP 智能体", "Add custom ACP agent")
        };
        Some(self.settings_modal(
            ("custom-acp-modal", title),
            &e.focus,
            viewport,
            content,
            Self::close_custom_acp_modal,
            cx,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::settings::SettingsFile;

    #[test]
    fn custom_profile_round_trip_preserves_legacy_paths_and_ordered_arguments() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("settings.json");
        let exe = std::env::current_exe().unwrap();
        std::fs::write(
            &path,
            serde_json::json!({"agentCliPaths":{"legacy":exe,"codex":exe}}).to_string(),
        )
        .unwrap();
        let (mut file, mut p) = SettingsFile::load(Some(path.clone()));
        let entry = p.custom_entry("legacy").unwrap();
        assert_eq!(entry.profile.name, "legacy");
        assert!(entry.profile.args.is_empty());
        assert!(p.custom_entry("codex").is_none());
        for args in [vec!["first", "a b", "first"], vec!["first", "first", "a b"]] {
            let profile = AgentProfile {
                name: "小助手".into(),
                args: args.into_iter().map(str::to_owned).collect(),
            };
            p.agent_profiles.insert("legacy".into(), profile.clone());
            file.save(&mut p).unwrap();
            assert_eq!(
                SettingsFile::load(Some(path.clone()))
                    .1
                    .custom_entry("legacy")
                    .unwrap()
                    .profile,
                profile
            );
        }
        let catalog = [AgentBackendOption {
            id: "legacy".into(),
            name: "Remote".into(),
            available: true,
            reason: None,
        }];
        assert!(
            p.agent_rows(false, &catalog)
                .contains(&("legacy", "Remote"))
        );
        assert!(
            !p.agent_rows(false, &catalog)
                .contains(&("legacy", "小助手"))
        );
        assert!(p.agent_rows(true, &[]).contains(&("legacy", "小助手")));
    }

    #[cfg(feature = "ui-tests")]
    #[gpui::test]
    fn custom_agent_modal_add_edit_reject_remote_and_remove(cx: &mut gpui::TestAppContext) {
        use crate::shell::settings::Section;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        cx.update(|cx| {
            gpui_component::init(cx);
            crate::updates::Updates::initialize(vec![], cx);
        });
        let (_, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| {
                let mut shell = Shell::new(
                    crate::data::Snapshot::fixture(),
                    None,
                    window.appearance(),
                    cx,
                );
                (shell.settings.file, shell.preferences) = SettingsFile::load(Some(path.clone()));
                shell
            });
            crate::prepare_node_view(&view, window, cx, false);
            crate::Workbench::root(view, window, cx)
        });
        cx.simulate_resize(gpui::size(gpui::px(1180.), gpui::px(840.)));
        let view = cx.update(|w, cx| {
            crate::Workbench::from_window(w, cx)
                .unwrap()
                .read(cx)
                .active()
        });
        cx.update(|w, cx| {
            view.update(cx, |s, cx| {
                s.settings.section = Section::Agents;
                s.open_settings(w, cx);
            })
        });
        cx.run_until_parked();
        let point = cx.debug_bounds("settings-add-custom-acp").unwrap().center();
        cx.simulate_click(point, Default::default());
        cx.run_until_parked();
        cx.update(|w, cx| {
            view.update(cx, |s, cx| {
                let form = s.settings.custom_acp.as_ref().unwrap();
                form.name.update(cx, |i, cx| i.set_value("My Agent", w, cx));
                form.path.update(cx, |i, cx| {
                    i.set_value(dir.path().display().to_string(), w, cx)
                });
                assert!(s.custom_draft(cx).is_err());
                form.path.update(cx, |i, cx| {
                    i.set_value(
                        std::env::current_exe().unwrap().display().to_string(),
                        w,
                        cx,
                    )
                });
                form.args
                    .update(cx, |i, cx| i.set_value("--acp\nwith space", w, cx));
            })
        });
        cx.run_until_parked();
        let point = cx.debug_bounds("custom-acp-save").unwrap().center();
        cx.simulate_click(point, Default::default());
        cx.run_until_parked();
        let (_, prefs) = SettingsFile::load(Some(path.clone()));
        let id = prefs.agent_profiles.keys().next().unwrap().clone();
        assert_eq!(prefs.agent_profiles[&id].args, ["--acp", "with space"]);
        cx.update(|w, cx| {
            view.update(cx, |s, cx| {
                s.open_custom_acp(Some(&id), w, cx);
                let name = s.settings.custom_acp.as_ref().unwrap().name.clone();
                name.update(cx, |i, cx| i.set_value("新名称", w, cx));
                s.submit_custom_acp(false, w, cx);
                assert_eq!(s.agent_display_name(&id), "新名称");
                let entry = s.preferences.custom_entry(&id).unwrap();
                s.node = Some(crate::data::Node::column_test_node());
                assert!(!s.can_manage_custom_acp());
                s.open_custom_acp(Some(&id), w, cx);
                assert!(s.settings.custom_acp.is_none());
                assert!(
                    s.persist_custom_acp(&entry, Some(&entry), true, cx)
                        .is_err()
                );
                s.node = None;
                s.preferences.agent_backend = id.clone();
                assert!(
                    s.persist_custom_acp(&entry, Some(&entry), true, cx)
                        .is_err()
                );
                s.preferences.agent_backend = "rpi".into();
                s.settings.file.path = None;
                assert!(
                    s.persist_custom_acp(&entry, Some(&entry), true, cx)
                        .is_err()
                );
                assert!(s.preferences.custom_entry(&id).is_some());
                s.settings.file.path = Some(path.clone());
                s.persist_custom_acp(&entry, Some(&entry), true, cx)
                    .unwrap();
            })
        });
        assert!(SettingsFile::load(Some(path)).1.custom_entry(&id).is_none());
    }
}
