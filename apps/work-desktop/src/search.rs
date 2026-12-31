//! Search connected workspace catalogs and open workbench actions.

use gpui::{
    App, Context, EntityId, FocusHandle, FontWeight, KeyBinding, MouseButton, ScrollHandle, Window,
    div, point, prelude::*, px,
};

use super::{
    Shell,
    project_files::Tab,
    workbench::{NativePanel, Workbench},
};
use crate::icons::icon;
use work_plugin_api::UiSlot;

#[path = "search_targets.rs"]
mod targets;

const SEARCH_CONTEXT: &str = "WorkrPiWorkbenchSearch";
const MAX_CATEGORY_WIDTH: f32 = 100.;
// Leave room for the native result list even with multiple plugin components.
const MAX_COMMAND_PROVIDERS_HEIGHT: f32 = 120.;
gpui::actions!(workbench, [NextSearchControl, PreviousSearchControl]);

pub(super) struct Panel {
    pub(super) open: bool,
    plugin_results: Vec<super::desktop_plugins::PluginCommand>,
    targets: Option<targets::Snapshot>,
    // Search and native workspace dialogs share the workbench's modal focus and
    // native-surface exclusion. Only search accepts input or activates results.
    pub(super) native: Option<NativePanel>,
    pub(super) close_focus: FocusHandle,
    result_focus: Vec<FocusHandle>,
    pub(super) scroll: ScrollHandle,
}

impl Panel {
    pub(super) fn new(cx: &Context<Shell>) -> Self {
        Self {
            open: false,
            native: None,
            plugin_results: Vec::new(),
            targets: None,
            close_focus: cx.focus_handle(),
            result_focus: Vec::new(),
            scroll: ScrollHandle::new(),
        }
    }
}

#[derive(Clone)]
enum Target {
    Plugin(Box<super::desktop_plugins::PluginCommand>),
    Session(EntityId, usize),
    Project(EntityId, usize),
    Command(&'static Command),
}

type Labels = (&'static str, &'static str);
pub(super) type Execute = fn(&mut Shell, &mut Window, &mut Context<Shell>);

pub(super) struct Command {
    pub(super) id: &'static str,
    pub(super) label: Labels,
    pub(super) shortcut: Option<(&'static str, bool)>,
    search: Option<(&'static str, Labels)>,
    available: Option<fn(&Shell, &Window) -> bool>,
    pub(super) execute: Execute,
}

impl Command {
    pub(super) fn available(&self, shell: &Shell, window: &Window) -> bool {
        self.available
            .is_none_or(|available| available(shell, window))
    }
}

pub(super) static COMMANDS: &[Command] = &[
    Command {
        id: "workbench.search",
        label: ("搜索与操作", "Search and actions"),
        shortcut: Some(("K", false)),
        search: None,
        available: None,
        execute: Shell::open_workbench_search,
    },
    Command {
        id: "workbench.transcript.find",
        label: ("在当前会话中查找", "Find in conversation"),
        shortcut: Some(("F", false)),
        search: None,
        available: Some(Shell::transcript_find_available),
        execute: Shell::open_transcript_search,
    },
    Command {
        id: "workbench.conversation.new",
        label: ("新对话", "New Conversation"),
        shortcut: Some(("N", false)),
        search: Some(("plus", ("", ""))),
        available: None,
        execute: Shell::open_new_conversation,
    },
    Command {
        id: "workbench.conversation.new-tab",
        label: ("新建会话标签", "New conversation tab"),
        shortcut: Some(("T", false)),
        search: Some(("plus", ("新标签", "New tab"))),
        available: Some(|shell, _| {
            shell.can_create_session() && shell.creation.readback_project().is_none()
        }),
        execute: Shell::new_conversation_tab,
    },
    Command {
        id: "workbench.conversation.close-tab",
        label: ("关闭当前会话标签", "Close current conversation tab"),
        shortcut: Some(("W", false)),
        search: Some(("x", ("关闭标签", "Close tab"))),
        available: Some(|shell, _| shell.active_session_tab().is_some()),
        execute: Shell::close_active_session_tab,
    },
    Command {
        id: "workbench.navigation.toggle",
        label: ("切换侧栏", "Toggle sidebar"),
        shortcut: Some(("B", false)),
        search: None,
        available: None,
        execute: |shell, window, cx| {
            let compact = window.viewport_size().width <= px(super::COMPACT_NAVIGATION_WIDTH);
            shell.exit_immersive(window);
            shell.toggle_navigation(compact, window, cx);
        },
    },
    Command {
        id: "workbench.browser.toggle",
        label: ("切换浏览器面板", "Toggle browser panel"),
        shortcut: Some(("B", true)),
        search: None,
        available: None,
        execute: Shell::toggle_browser_panel,
    },
    Command {
        id: "workbench.browser.open",
        label: ("打开浏览器", "Open Browser"),
        shortcut: None,
        search: Some(("globe", ("", ""))),
        available: None,
        execute: |shell, window, cx| {
            shell.reveal_inspector(window);
            shell.open_browser_from_search(window, cx);
        },
    },
    Command {
        id: "workbench.files.open",
        label: ("打开代码工作区", "Open Code Workspace"),
        shortcut: None,
        search: Some(("code-xml", ("", ""))),
        available: None,
        execute: |shell, window, cx| {
            shell.reveal_inspector(window);
            shell.show_project_tab(Tab::Files, cx);
        },
    },
    Command {
        id: "workbench.files.quick-open",
        label: ("快速打开文件", "Quick Open File"),
        shortcut: Some(("P", false)),
        search: Some(("file-text", ("查找文件", "Find File"))),
        available: Some(Shell::project_lookup_available),
        execute: |shell, window, cx| {
            shell.open_project_search(
                work_core::api::ProjectSearchMode::FileName,
                String::new(),
                window,
                cx,
            )
        },
    },
    Command {
        id: "workbench.files.find-text",
        label: ("在项目中查找", "Find in Project"),
        shortcut: Some(("F", true)),
        search: Some(("search", ("搜索文本", "Search Text"))),
        available: Some(Shell::project_lookup_available),
        execute: |shell, window, cx| {
            shell.open_project_search(
                work_core::api::ProjectSearchMode::Text,
                String::new(),
                window,
                cx,
            )
        },
    },
    Command {
        id: "workbench.settings.open",
        label: ("打开设置", "Open Settings"),
        shortcut: Some((",", false)),
        search: Some(("settings", ("", ""))),
        available: None,
        execute: Shell::open_settings,
    },
    Command {
        id: "workbench.settings.edit-file",
        label: ("编辑设置 JSON", "Edit Settings JSON"),
        shortcut: None,
        search: Some(("file-text", ("设置文件", "Settings file"))),
        available: None,
        execute: Shell::edit_settings_file,
    },
    Command {
        id: "workbench.collaboration.open",
        label: ("打开工作协同", "Open Collaboration"),
        shortcut: None,
        search: Some((
            "laptop-phone",
            ("连接节点 远程 设备", "Connect node remote device"),
        )),
        available: None,
        execute: Shell::open_collaboration_settings,
    },
    Command {
        id: "workbench.goal.open",
        label: ("目标模式", "Goal Mode"),
        shortcut: None,
        search: Some((
            "goal",
            ("goal 新建目标 继续目标 暂停目标", "goal start resume pause"),
        )),
        available: None,
        execute: Shell::open_goal_dialog,
    },
    Command {
        id: "workbench.git.changes",
        label: ("Git 变更", "Git Changes"),
        shortcut: None,
        search: Some((
            "git-branch",
            ("git 提交 暂存 变更", "git commit stage changes"),
        )),
        available: Some(|shell, _| shell.git_plugin_available()),
        execute: Shell::open_git_shortcut,
    },
    Command {
        id: "workbench.context.open",
        label: ("查看上下文", "View Context"),
        shortcut: None,
        search: Some(("list-checks", ("", ""))),
        available: Some(|shell, _| shell.session.is_some()),
        execute: |shell, window, cx| {
            // Let this key release finish before focusing the dialog's Close button.
            let revision = shell.navigation_revision;
            cx.on_next_frame(window, move |shell, window, cx| {
                if shell.navigation_revision == revision && shell.session.is_some() {
                    shell.open_session_context(window, cx);
                }
            });
        },
    },
];

#[cfg(test)]
#[test]
fn command_ids_and_shortcuts_are_unique() {
    let mut ids = std::collections::HashSet::new();
    let mut shortcuts = std::collections::HashSet::new();
    for command in COMMANDS {
        assert!(ids.insert(command.id), "duplicate command {}", command.id);
        if let Some((key, shift)) = command.shortcut {
            assert!(
                shortcuts.insert((key.to_ascii_lowercase(), shift)),
                "duplicate shortcut for {}",
                command.id
            );
        }
    }
}

struct ResultRow {
    target: Target,
    title: String,
    detail: String,
    glyph: &'static str,
}

impl Shell {
    pub(crate) fn bind_search_keys(cx: &mut App) {
        cx.bind_keys([
            KeyBinding::new("tab", NextSearchControl, Some(SEARCH_CONTEXT)),
            KeyBinding::new("shift-tab", PreviousSearchControl, Some(SEARCH_CONTEXT)),
        ]);
    }

    pub(super) fn search_input_open(&self) -> bool {
        self.settings.open
            || (self.workbench_search.open && self.workbench_search.native.is_none())
            || self.node_connection_dialog_open()
    }

    pub(super) fn dismiss_menus_for_search(&mut self, window: &mut Window) {
        self.dismiss_sidebar_display(window);
        self.dismiss_session_menu(window);
        self.dismiss_project_menu(window);
        self.dismiss_session_filter_menu(window);
        if self.plugin_ui.close_message_menu() {
            self.transcript.focus.focus(window);
        }
        self.composer.config.close_menu();
        self.composer.welcome_project_picker = false;
    }

    pub(super) fn open_workbench_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.navigation_keyboard_enabled() || self.composer_is_marked() {
            return;
        }
        self.dismiss_menus_for_search(window);
        self.close_resource_catalog();
        if self.layout.overlay == Some(super::Overlay::Navigation) {
            self.dismiss_drawer(window);
        }
        self.browser.restore_composer_focus();
        self.composer.inputs.end_drag();
        self.search.clear();
        self.workbench_search
            .scroll
            .set_offset(point(px(0.0), px(0.0)));
        // Opening search suspends native panels. Freeze their published index
        // before that happens. Query text never leaves the workbench.
        self.workbench_search.targets = None;
        self.workbench_search.plugin_results = self.plugin_search_entries();
        self.workbench_search.open = true;
        self.search.focus.focus(window);
        cx.notify();
    }

    pub(super) fn close_workbench_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_plugin_search_targets(cx);
        self.workbench_search.open = false;
        if self.workbench_search.native.take().is_none() {
            self.workbench_search.plugin_results.clear();
            self.search.clear();
        }
        self.composer.inputs.end_drag();
        self.focus_composer(window);
        cx.notify();
    }

    fn workbench_search_results(&self, window: &Window, cx: &Context<Self>) -> Vec<ResultRow> {
        let text = self.search.buffer.text.trim();
        let query = text
            .strip_prefix('>')
            .unwrap_or(text)
            .trim_start()
            .to_lowercase();
        let matches = |title: &str, detail: &str| {
            query.is_empty()
                || title.to_lowercase().contains(&query)
                || detail.to_lowercase().contains(&query)
        };
        let mut results = Vec::new();
        if !text.starts_with('>') {
            let workbench = Workbench::from_window(window, cx);
            let mut workspaces = vec![(cx.entity_id(), self)];
            if let Some(workbench) = &workbench {
                workspaces.extend(
                    workbench
                        .read(cx)
                        .nodes()
                        .iter()
                        .filter(|view| view.entity_id() != cx.entity_id())
                        .map(|view| (view.entity_id(), view.read(cx))),
                );
            }
            let mut sessions = Vec::new();
            let mut projects = Vec::new();
            for (owner, workspace) in workspaces {
                let node = self.navigation_label_for(workspace);
                for (index, session) in workspace
                    .snapshot
                    .sessions
                    .iter()
                    .enumerate()
                    .filter(|(_, session)| session.visible())
                {
                    let title = workspace.session_title(session);
                    let detail = workspace
                        .snapshot
                        .projects
                        .iter()
                        .find(|project| project.id == session.project_id)
                        .map_or_else(
                            || node.clone(),
                            |project| format!("{node} · {}", project.name),
                        );
                    if matches(title, &detail) {
                        sessions.push((
                            session.last_sent_at(),
                            ResultRow {
                                target: Target::Session(owner, index),
                                title: title.into(),
                                detail,
                                glyph: "message-circle",
                            },
                        ));
                    }
                }
                projects.extend(
                    workspace
                        .snapshot
                        .registered_projects()
                        .filter(|(_, project)| matches(&project.name, &node))
                        .map(|(index, project)| ResultRow {
                            target: Target::Project(owner, index),
                            title: project.name.clone(),
                            detail: node.clone(),
                            glyph: "folder",
                        }),
                );
            }
            sessions.sort_by_key(|(updated, _)| std::cmp::Reverse(*updated));
            results.extend(sessions.into_iter().map(|(_, row)| row));
            results.extend(projects);
            const PLUGIN_RESULT_LIMIT: usize = 32;
            results.extend(
                self.workbench_search
                    .plugin_results
                    .iter()
                    .filter(|cmd| {
                        (matches(&cmd.title, &cmd.detail)
                            || cmd
                                .category
                                .as_ref()
                                .is_some_and(|category| category.to_lowercase().contains(&query)))
                            && self.search_plugin_available(cmd)
                    })
                    .take(PLUGIN_RESULT_LIMIT)
                    .map(|command| ResultRow {
                        title: command.title.clone(),
                        detail: command.detail.clone(),
                        glyph: command.glyph(),
                        target: Target::Plugin(Box::new(command.clone())),
                    }),
            );
        }
        results.extend(COMMANDS.iter().filter_map(|command| {
            let (glyph, aliases) = command.search?;
            let title = self.tr(command.label.0, command.label.1);
            (command.available(self, window) && matches(title, self.tr(aliases.0, aliases.1))).then(
                || ResultRow {
                    target: Target::Command(command),
                    title: title.into(),
                    detail: self.tr("操作", "Action").into(),
                    glyph,
                },
            )
        }));
        for slot in [
            work_plugin_api::UiSlot::CommandPalette,
            work_plugin_api::UiSlot::CommandShortcuts,
        ] {
            results.extend(
                self.plugin_commands(slot)
                    .into_iter()
                    .filter(|command| matches(&command.title, &command.detail))
                    .map(|command| ResultRow {
                        title: command.title.clone(),
                        detail: command.detail.clone(),
                        glyph: command.glyph(),
                        target: Target::Plugin(Box::new(command)),
                    }),
            );
        }
        results
    }

    pub(super) fn activate_search(
        &mut self,
        select: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.node_connection.open {
            if select {
                self.submit_node_connection(window, cx);
            }
        } else if self.provider_settings.editing() {
            if select {
                self.activate_provider_input(window, cx);
            }
        } else if self.chat_integrations.editing() {
            if select {
                self.finish_chat_field(window, cx);
            }
        } else if self.editing_sharing_password() {
            if select {
                self.save_sharing_settings(window, cx);
            }
        } else if self.editing_web_port() {
            if select {
                self.save_web_port(cx);
            }
        } else if self.rpi_host_modal_focus().is_some() {
            if select {
                self.save_rpi_host_settings(window, cx);
            }
        } else if self.collaboration_modal_focus().is_none() && self.settings.open {
            self.activate_settings_search(select, window, cx);
        } else if self.workbench_search.open
            && self.workbench_search.native.is_none()
            && self.search.buffer.is_committed()
            && let Some(target) = self
                .workbench_search_results(window, cx)
                .first()
                .map(|row| row.target.clone())
        {
            if select {
                self.select_workbench_result(target, window, cx);
            } else {
                if let Some(first) = self.workbench_search.result_focus.first() {
                    first.focus(window);
                    self.workbench_search.scroll.scroll_to_item(0);
                    cx.notify();
                }
            }
        }
    }

    // Locate commands without dispatching them or restoring the user's query.
    fn focus_search_result(&mut self, target: Target, window: &mut Window, cx: &mut Context<Self>) {
        self.open_workbench_search(window, cx);
        if !self.workbench_search.open {
            return;
        }
        let panel = &mut self.workbench_search;
        if let Target::Plugin(command) = &target
            && command.is_search_provider()
        {
            // A frozen provider may be suspended or beyond the unfiltered limit.
            panel
                .plugin_results
                .retain(|row| !row.same_search_result(command));
            panel.plugin_results.insert(0, *command.clone());
        }
        let rows = self.workbench_search_results(window, cx);
        let Some(index) = rows.iter().position(|row| match (&row.target, &target) {
            (Target::Command(a), Target::Command(b)) => a.id == b.id,
            (Target::Plugin(a), Target::Plugin(b)) => a.same_search_result(b),
            _ => false,
        }) else {
            return;
        };
        let panel = &mut self.workbench_search;
        panel
            .result_focus
            .resize_with(rows.len(), || cx.focus_handle());
        panel.result_focus[index].focus(window);
        panel.scroll.scroll_to_item(index);
    }

    fn select_workbench_result(
        &mut self,
        target: Target,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(target, Target::Command(command) if !command.available(self, window)) {
            return;
        }
        self.close_workbench_search(window, cx);
        window.prevent_default();
        let owner = match target {
            Target::Plugin(command) => {
                self.run_plugin_command(*command, window, cx);
                return;
            }
            Target::Command(command) => {
                (command.execute)(self, window, cx);
                return;
            }
            Target::Session(owner, _) | Target::Project(owner, _) => owner,
        };
        let open = move |shell: &mut Shell, window: &mut Window, cx: &mut Context<Shell>| {
            shell.dismiss_drawer(window);
            match target {
                Target::Session(_, index)
                    if shell
                        .snapshot
                        .sessions
                        .get(index)
                        .is_some_and(crate::data::SessionItem::visible) =>
                {
                    shell.select_session(index, cx);
                }
                Target::Project(_, index)
                    if shell
                        .snapshot
                        .projects
                        .get(index)
                        .is_some_and(|project| !project.removed) =>
                {
                    shell.open_project_welcome(index, window, cx);
                }
                _ => {}
            }
        };
        if owner == cx.entity_id() {
            open(self, window, cx);
        } else if let Some(workbench) = Workbench::from_window(window, cx)
            && let Some(view) = workbench
                .read(cx)
                .nodes()
                .iter()
                .find(|view| view.entity_id() == owner)
                .cloned()
        {
            Workbench::switch_to(view, window, cx, open);
        }
    }

    fn tab_workbench_search(&self, backwards: bool, window: &mut Window) {
        let panel = &self.workbench_search;
        let stops: Vec<_> = [&panel.close_focus, &self.search.focus]
            .into_iter()
            .chain(&panel.result_focus)
            .collect();
        let current = stops.iter().position(|focus| focus.is_focused(window));
        let count = stops.len();
        let next = match (backwards, current) {
            (true, Some(index)) => (index + count - 1) % count,
            (false, Some(index)) => (index + 1) % count,
            (true, None) => count - 1,
            (false, None) => 0,
        };
        stops[next].focus(window);
        if let Some(row) = next.checked_sub(2) {
            panel.scroll.scroll_to_item(row);
        }
    }

    fn workspace_search_actions(
        &self,
        content: gpui::AnyElement,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        div()
            .id("workspace-search-actions")
            .min_w_0()
            .child(content)
            .on_click(cx.listener(|shell, _, window, cx| {
                if shell.workbench_search.open {
                    shell.close_workbench_search(window, cx);
                }
            }))
    }

    pub(super) fn workbench_search_dialog(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let palette = self.palette;
        let mut result_focus = std::mem::take(&mut self.workbench_search.result_focus);
        let results = self.workbench_search_results(window, cx);
        self.refresh_plugin_search_targets(&results, cx);
        result_focus.resize_with(results.len(), || cx.focus_handle());
        let rows: Vec<_> = results
            .into_iter()
            .zip(&result_focus)
            .enumerate()
            .map(|(index, (row, focus))| {
                let id = match row.target {
                    Target::Command(command) => gpui::ElementId::from(command.id),
                    _ => gpui::ElementId::from(("workbench-search-result", index)),
                };
                let actions = self.workbench_search.targets.as_ref().and_then(|snapshot| {
                    let opaque_ref = snapshot.reference(index)?;
                    self.plugin_outlet(UiSlot::WorkspaceSearchResultActions, Some(opaque_ref), cx)
                });
                let button = self
                    .button(id, "")
                    .track_focus(focus)
                    .focus(|button| button.bg(palette.hover).border_color(palette.muted))
                    .border_1()
                    .border_color(gpui::transparent_black())
                    .h(px(38.0))
                    .gap_2()
                    .justify_start()
                    .child(icon(row.glyph, 15.0, palette.muted))
                    .child(
                        self.text(row.title, 14.0, palette.text)
                            .flex_1()
                            .min_w_0()
                            .truncate(),
                    )
                    .when_some(
                        match &row.target {
                            Target::Plugin(command) => command.category.clone(),
                            _ => None,
                        },
                        |button, category| {
                            button.child(
                                self.text(category, 12., palette.info)
                                    .max_w(px(MAX_CATEGORY_WIDTH))
                                    .truncate(),
                            )
                        },
                    )
                    .when(!row.detail.is_empty(), |button| {
                        button.child(
                            self.text(row.detail, 12.0, palette.muted)
                                .max_w(px(215.0))
                                .truncate(),
                        )
                    })
                    .on_click(cx.listener(move |shell, _, window, cx| {
                        shell.select_workbench_result(row.target.clone(), window, cx)
                    }));
                let Some(actions) = actions else {
                    return button.into_any_element();
                };
                div()
                    .id(("workspace-result-row", index))
                    .debug_selector(move || format!("workspace-result-row-{index}"))
                    .flex()
                    .items_center()
                    .gap_1()
                    .flex_none()
                    .child(button.flex_1().min_w_0())
                    .child(self.workspace_search_actions(actions, cx))
                    .into_any_element()
            })
            .collect();
        self.workbench_search.result_focus = result_focus;
        div()
            .id("workbench-search-scrim")
            .absolute()
            .inset_0()
            .occlude()
            .bg(gpui::rgba(0x00000030))
            .flex()
            .items_center()
            .justify_center()
            .p_3()
            .key_context(SEARCH_CONTEXT)
            .on_action(cx.listener(|shell, _: &NextSearchControl, window, cx| {
                shell.tab_workbench_search(false, window);
                cx.notify();
            }))
            .on_action(cx.listener(|shell, _: &PreviousSearchControl, window, cx| {
                shell.tab_workbench_search(true, window);
                cx.notify();
            }))
            .capture_key_down(
                cx.listener(|shell, event: &gpui::KeyDownEvent, window, cx| {
                    if event.keystroke.key == "escape"
                        && !event.keystroke.modifiers.modified()
                        && !shell.composer_is_marked()
                    {
                        shell.close_workbench_search(window, cx);
                        cx.stop_propagation();
                    }
                }),
            )
            .child(
                div()
                    .id("workbench-search-dialog")
                    .tab_group()
                    .w_full()
                    .max_w(px(550.0))
                    .max_h(px(
                        (f32::from(window.viewport_size().height) - 24.0).min(540.0)
                    ))
                    .flex()
                    .flex_col()
                    .gap_2()
                    .p(px(15.0))
                    .map(|panel| palette.dialog_surface(panel))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .flex_none()
                            .child(
                                self.text(
                                    self.tr("搜索与操作", "Search and Actions"),
                                    16.0,
                                    palette.text,
                                )
                                .font_weight(FontWeight::SEMIBOLD),
                            )
                            .child(
                                self.icon_button("close-workbench-search", "x", 32.0)
                                    .track_focus(&self.workbench_search.close_focus)
                                    .border_1()
                                    .border_color(gpui::transparent_black())
                                    .focus(|button| {
                                        button.bg(palette.hover).border_color(palette.muted)
                                    })
                                    .on_click(cx.listener(|shell, _, window, cx| {
                                        shell.close_workbench_search(window, cx)
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .id("workbench-search-field")
                            .flex()
                            .items_center()
                            .gap_1()
                            .px_2()
                            .h(px(38.0))
                            .flex_none()
                            .rounded(px(8.0))
                            .border_1()
                            .border_color(if self.search.focus.is_focused(window) {
                                palette.muted
                            } else {
                                palette.line
                            })
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|shell, _, window, _| shell.search.focus.focus(window)),
                            )
                            .child(icon("search", 15.0, palette.muted))
                            .child(self.search_input_element(cx)),
                    )
                    .when_some(
                        self.plugin_outlet(UiSlot::WorkspaceQuickpickProviders, None, cx),
                        |panel, providers| {
                            panel.child(
                                div()
                                    .debug_selector(|| "workspace-quickpick".into())
                                    .child(self.workspace_search_actions(providers, cx)),
                            )
                        },
                    )
                    .when_some(
                        self.plugin_outlet(UiSlot::WorkspaceCommandProviders, None, cx),
                        |panel, providers| {
                            panel.child(
                                div()
                                    .id("workspace-command-providers")
                                    .min_h_0()
                                    .max_h(px(MAX_COMMAND_PROVIDERS_HEIGHT))
                                    .overflow_y_scroll()
                                    .child(self.text(
                                        self.tr("插件命令", "Plugin commands"),
                                        12.,
                                        palette.muted,
                                    ))
                                    .child(providers),
                            )
                        },
                    )
                    .child(
                        div()
                            .id("workbench-search-results")
                            .min_h_0()
                            .overflow_y_scroll()
                            .track_scroll(&self.workbench_search.scroll)
                            .flex()
                            .flex_col()
                            .gap_1()
                            .when(rows.is_empty(), |list| {
                                list.child(
                                    self.text(
                                        self.tr("没有匹配的结果。", "No matching results."),
                                        13.0,
                                        palette.muted,
                                    )
                                    .py_2(),
                                )
                            })
                            .children(rows),
                    ),
            )
    }
}
