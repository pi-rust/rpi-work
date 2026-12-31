//! Semantic controls for the current local workbench. Never inject OS events or
//! expose text buffers. Resolve the target again for every operation.
#[cfg(any(target_os = "macos", all(test, feature = "ui-tests")))]
use super::Workbench;
use super::{Action, Reply, Request, Shell, required, search};
use crate::shell::{
    Overlay,
    project_files::{FileControl, Tab},
    resource_settings::ResourceTab,
};
use gpui::{Context, ScrollHandle, Window, px};
use serde_json::{Value, json};
use std::time::Duration;

#[cfg(target_os = "macos")]
#[path = "ui_capture.rs"]
mod capture;

const WAIT_DEFAULT: Duration = Duration::from_secs(5);
const WAIT_INTERVAL: Duration = Duration::from_millis(100);
const MAX_CONTROLS: usize = 256;

pub(super) fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 384
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-/+".contains(&b))
}

enum Target {
    Command,
    Section,
    CloseSettings,
    CloseSearch,
    CloseFind,
    CloseContext,
    CloseDrawer,
    CloseFloating,
    ProjectFile(FileControl),
    InspectorTab(Tab),
    SubmitResourceSearch,
    FindStep(bool),
    Search,
    Find,
    Draft,
    ResourceSearch,
    ResourceTab(ResourceTab),
    ResourceView,
    Preference(&'static str),
    Scroll(ScrollHandle),
    Panel(String, String),
    Plugin,
    Status,
}

pub(in crate::shell) struct Control {
    id: String,
    label: String,
    role: &'static str,
    state: Value,
    options: Vec<String>,
    progress: Option<(u64, usize, usize)>,
    instance: Option<uuid::Uuid>,
    target: Target,
}

impl Control {
    fn new(
        id: impl Into<String>,
        label: impl Into<String>,
        role: &'static str,
        target: Target,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            role,
            state: Value::Null,
            options: Vec::new(),
            progress: None,
            instance: None,
            target,
        }
    }
    fn button(id: impl Into<String>, label: impl Into<String>, target: Target) -> Self {
        Self::new(id, label, "button", target)
    }
    pub(in crate::shell) fn state(mut self, state: impl Into<Value>) -> Self {
        self.state = state.into();
        self
    }
    pub(in crate::shell) fn switch(key: &'static str, label: &str, checked: bool) -> Self {
        Self::new(
            format!("preferences.{key}"),
            label,
            "switch",
            Target::Preference(key),
        )
        .state(checked)
    }
    pub(in crate::shell) fn choice(
        key: &'static str,
        label: &str,
        value: &str,
        options: &[&str],
    ) -> Self {
        let mut item = Self::new(
            format!("preferences.{key}"),
            label,
            "select",
            Target::Preference(key),
        )
        .state(value);
        item.options = options.iter().map(|s| (*s).to_owned()).collect();
        item
    }
    pub(in crate::shell) fn plugin(id: String, label: String) -> Self {
        Self::button(id, label, Target::Plugin)
    }
    pub(in crate::shell) fn status(id: String, label: String, state: &str) -> Self {
        Self::new(id, label, "status", Target::Status).state(state)
    }
    pub(in crate::shell) fn bound(mut self, instance: uuid::Uuid) -> Self {
        self.instance = Some(instance);
        self
    }
    fn check_instance(&self, args: &Value) -> Result<(), String> {
        if let Some(expected) = args["instance"].as_str()
            && self.instance.is_none_or(|id| id.to_string() != expected)
        {
            return Err("Control instance changed. Inspect the current target again.".into());
        }
        Ok(())
    }
    pub(in crate::shell) fn transfer(mut self, progress: Option<(u64, usize, usize)>) -> Self {
        self.progress = progress;
        self
    }
    pub(in crate::shell) fn scroll(id: &str, label: &str, scroll: &ScrollHandle) -> Self {
        Self::new(id, label, "scroll", Target::Scroll(scroll.clone())).state(json!({
            "top": -f32::from(scroll.offset().y), "max": f32::from(scroll.max_offset().height)
        }))
    }
    pub(in crate::shell) fn file(
        id: String,
        label: &str,
        role: &'static str,
        control: FileControl,
    ) -> Self {
        Self::new(id, label, role, Target::ProjectFile(control))
    }
    pub(in crate::shell) fn document_mode(label: &str, source: bool) -> Self {
        let mut item = Self::new(
            "files.mode",
            label,
            "select",
            Target::ProjectFile(FileControl::Mode),
        )
        .state(if source { "source" } else { "preview" });
        item.options = vec!["preview".into(), "source".into()];
        item
    }
    fn operation(&self) -> Option<Action> {
        match self.role {
            "button" | "folder" | "file" | "fileTab" => Some(Action::UiClick),
            "textbox" => Some(Action::UiFill),
            "switch" => Some(Action::UiToggle),
            "select" => Some(Action::UiSelect),
            "scroll" => Some(Action::UiScroll),
            _ => None,
        }
    }
    pub(in crate::shell) fn describe(&self, shell: &Shell) -> Value {
        let writable =
            !matches!(self.target, Target::Preference(_)) || shell.ui_enabled(Action::WritePrefs);
        let action = self
            .operation()
            .filter(|a| writable && shell.ui_enabled(*a))
            .map(Action::id);
        let source = if matches!(self.target, Target::Plugin | Target::Panel(..)) {
            "plugin"
        } else {
            "workbench"
        };
        let mut descriptor = json!({"id":self.id, "label":self.label, "role":self.role, "state":self.state,
            "options":self.options, "action":action, "source":source});
        if let Some(instance) = self.instance {
            descriptor["instance"] = json!(instance.to_string());
        }
        if let Some((percent, received, total)) = self.progress {
            descriptor["progress"] = json!({"percent":percent,"received":received,"total":total});
        }
        descriptor
    }
}

struct Surface {
    name: &'static str,
    controls: Vec<Control>,
}
impl Surface {
    fn instance(&self, args: &Value) -> Option<uuid::Uuid> {
        self.controls
            .iter()
            .find(|c| c.id == args["id"])
            .and_then(|c| c.instance)
    }
    fn poll(&self, shell: &Shell, args: &Value, expected: &mut Option<uuid::Uuid>) -> Reply {
        if let Some(instance) = self.instance(args) {
            if *expected.get_or_insert(instance) != instance {
                return Err("Control instance changed while waiting".into());
            }
        } else if (expected.is_some() || args.get("instance").is_some())
            && args["state"] != "absent"
        {
            return Err("Control instance is no longer available".into());
        }
        self.read(shell, Action::UiWait, args)
    }
    fn read(&self, shell: &Shell, action: Action, args: &Value) -> Reply {
        if matches!(action, Action::UiInspect | Action::UiWait) {
            let item = self.controls.iter().find(|item| item.id == args["id"]);
            if let Some(item) = item {
                item.check_instance(args)?;
            }
            if action == Action::UiWait {
                if self.name == "protected" && args["id"] != "dialog" {
                    return Err("Workbench UI unavailable or under user control".into());
                }
                let state = match args["state"].as_bool() {
                    Some(true) => "true",
                    Some(false) => "false",
                    None => args["state"].as_str().unwrap_or("present"),
                };
                let matches = match state {
                    "absent" => item.is_none(),
                    "present" => item.is_some(),
                    _ => item.is_some_and(|c| {
                        c.state == state
                            || c.state.as_bool().is_some_and(|b| b.to_string() == state)
                    }),
                };
                if !matches {
                    return Ok(Value::Null);
                }
            } else if item.is_none() {
                return Err("Control unavailable in this view".into());
            }
            return Ok(json!({"surface":self.name,"element":item.map(|c| c.describe(shell))}));
        }
        let query = args["query"].as_str().unwrap_or_default().to_lowercase();
        let role = args["role"].as_str();
        let offset = args["offset"].as_u64().unwrap_or_default() as usize;
        let limit = args["limit"].as_u64().map_or(MAX_CONTROLS, |n| n as usize);
        let mut controls = self
            .controls
            .iter()
            .filter(|c| {
                role.is_none_or(|r| c.role == r)
                    && (c.id.to_lowercase().contains(&query)
                        || c.label.to_lowercase().contains(&query))
            })
            .skip(offset);
        let elements: Vec<_> = controls
            .by_ref()
            .take(limit)
            .map(|c| c.describe(shell))
            .collect();
        let more = controls.next().is_some();
        let next = more.then(|| offset + elements.len());
        Ok(json!({"surface":self.name,"elements":elements,"truncated":more,"nextOffset":next}))
    }
}

impl Shell {
    fn ui_enabled(&self, action: Action) -> bool {
        !self
            .preferences
            .disabled_desktop_actions
            .contains(action.id())
    }

    fn control_surface(&self, window: &Window) -> Surface {
        let mut controls = Vec::new();
        let protected = || Surface {
            name: "protected",
            controls: vec![
                Control::new(
                    "dialog",
                    self.tr("受保护的界面", "Protected view"),
                    "dialog",
                    Target::Status,
                )
                .state("protected"),
            ],
        };
        if window
            .context_stack()
            .iter()
            .any(|ctx| ctx.contains("PopupMenu"))
        {
            return Surface {
                name: "menu",
                controls: vec![
                    Control::new(
                        "menu",
                        self.tr("弹出菜单", "Popup menu"),
                        "menu",
                        Target::Status,
                    )
                    .state("open"),
                ],
            };
        }
        if self.settings.open {
            if self.check_agent_settings_navigation().is_err() {
                return protected();
            }
            let section = self.automation_section();
            controls.push(
                Control::new(
                    "dialog",
                    self.settings_page_label(),
                    "dialog",
                    Target::Status,
                )
                .state(section.unwrap_or("settings")),
            );
            if self.ui_enabled(Action::Settings) {
                for (id, label) in self.automation_sections() {
                    controls.push(
                        Control::button(id, label, Target::Section).state(section == Some(id)),
                    );
                }
            }
            if self.ui_enabled(Action::CloseSettings) {
                controls.push(Control::button(
                    "settings.close",
                    self.tr("关闭设置", "Close settings"),
                    Target::CloseSettings,
                ));
            }
            if self.ui_enabled(Action::ReadPrefs) {
                controls.extend(self.automation_preferences());
            }
            if section == Some("settings-resource-catalog") {
                self.catalog_controls(&mut controls);
            } else {
                controls.push(Control::scroll(
                    "settings.content",
                    self.tr("设置内容", "Settings content"),
                    &self.settings.content_scroll,
                ));
            }
            return Surface {
                name: section.unwrap_or("settings"),
                controls,
            };
        }
        if self.workbench_search.open && self.agent_owns_page() && self.ui_enabled(Action::Commands)
        {
            controls.push(
                Control::new(
                    "dialog",
                    self.tr("搜索与操作", "Search and actions"),
                    "dialog",
                    Target::Status,
                )
                .state("search"),
            );
            controls.push(Control::new(
                "search.input",
                self.tr("搜索与操作", "Search and actions"),
                "textbox",
                Target::Search,
            ));
            controls.push(Control::button(
                "search.close",
                self.tr("关闭搜索", "Close search"),
                Target::CloseSearch,
            ));
            controls.push(Control::scroll(
                "search.results",
                self.tr("搜索结果", "Results"),
                &self.workbench_search.scroll,
            ));
            return Surface {
                name: "search",
                controls,
            };
        }
        if self.session_context.open && self.agent_owns_page() && self.ui_enabled(Action::Commands)
        {
            controls.push(
                Control::new(
                    "dialog",
                    self.tr("会话上下文", "Session context"),
                    "dialog",
                    Target::Status,
                )
                .state("context"),
            );
            controls.push(Control::scroll(
                "context.content",
                self.tr("会话上下文", "Session context"),
                &self.session_context.scroll,
            ));
            controls.push(Control::button(
                "context.close",
                self.tr("返回对话", "Back to chat"),
                Target::CloseContext,
            ));
            return Surface {
                name: "context",
                controls,
            };
        }
        if !self.navigation_keyboard_enabled() {
            return protected();
        }
        let drawer = self.layout.overlay;
        if drawer.is_some() && !self.agent_owns_page() {
            return protected();
        }
        if drawer == Some(Overlay::Inspector)
            || self.layout.inspector_fullscreen
            || (drawer.is_none() && self.desktop_inspector_open() && !self.layout.immersive)
        {
            for (id, label, tab, required) in [
                (
                    "project-files",
                    self.tr("文件", "Files"),
                    Tab::Files,
                    Action::Commands,
                ),
                (
                    "project-changes",
                    self.tr("变更", "Changes"),
                    Tab::Changes,
                    Action::Changes,
                ),
            ] {
                if self.ui_enabled(required) {
                    let active = self.plugin_ui.inspector.is_none()
                        && (self.files.tab == tab
                            || (tab == Tab::Changes && self.files.tab == Tab::Git));
                    controls
                        .push(Control::button(id, label, Target::InspectorTab(tab)).state(active));
                }
            }
            if self.files.tab == Tab::Files
                && self.plugin_ui.inspector.is_none()
                && !self
                    .plugin_ui
                    .dock_open(work_plugin_api::UiSlot::EditorTabs)
                && self.ui_enabled(Action::FileList)
            {
                self.file_controls(
                    &mut controls,
                    self.ui_enabled(Action::File),
                    self.ui_enabled(Action::FileTabs),
                );
            }
        }
        if drawer.is_some() || self.layout.inspector_fullscreen {
            if self.ui_enabled(Action::PluginPanels) && self.ui_enabled(Action::PluginOpen) {
                self.panel_controls(window, &mut controls);
            }
            if drawer.is_some() {
                controls.push(Control::button(
                    "drawer.close",
                    self.tr("返回对话", "Back to chat"),
                    Target::CloseDrawer,
                ));
            }
            return Surface {
                name: "panel",
                controls,
            };
        }
        if self.ui_enabled(Action::Commands) {
            for command in search::COMMANDS
                .iter()
                .filter(|cmd| cmd.available(self, window))
            {
                if command.id.starts_with("workbench.settings.")
                    && !self.ui_enabled(Action::Settings)
                {
                    continue;
                }
                controls.push(Control::button(
                    command.id,
                    self.tr(command.label.0, command.label.1),
                    Target::Command,
                ));
            }
            if self.transcript.search.open {
                controls.push(Control::new(
                    "find.input",
                    self.tr("在当前会话中查找", "Find in conversation"),
                    "textbox",
                    Target::Find,
                ));
                controls.push(Control::button(
                    "find.next",
                    self.tr("下一处", "Next match"),
                    Target::FindStep(false),
                ));
                controls.push(Control::button(
                    "find.previous",
                    self.tr("上一处", "Previous match"),
                    Target::FindStep(true),
                ));
                controls.push(Control::button(
                    "find.close",
                    self.tr("关闭查找", "Close find"),
                    Target::CloseFind,
                ));
            }
        }
        if !self.transcript.user_history.browsing() {
            controls.push(Control::scroll(
                "conversation",
                self.tr("会话消息", "Conversation"),
                &self.transcript.scroll,
            ));
            if self.project.is_some()
                && !self.composer_is_marked()
                && self.drafts.get(&self.draft_key()).is_none_or(|d| {
                    d.input.text.is_empty()
                        && d.attachments.is_empty()
                        && d.references.is_empty()
                        && d.feedback.is_empty()
                })
                && !self.drafts.loading_attachments(self.draft_key())
            {
                controls.push(Control::new(
                    "composer.input",
                    self.tr("空白草稿", "Empty draft"),
                    "textbox",
                    Target::Draft,
                ));
            }
        }
        if self.ui_enabled(Action::PluginPanels) && self.ui_enabled(Action::PluginOpen) {
            if self.floating_visible() {
                controls.push(Control::button(
                    "floating.close",
                    self.tr("关闭浮动面板", "Close floating panel"),
                    Target::CloseFloating,
                ));
            }
            if let Some(panels) = self.desktop_plugin_panels()["panels"].as_array() {
                for panel in panels {
                    let (Some(plugin), Some(id), Some(label)) = (
                        panel["plugin"].as_str(),
                        panel["panel"].as_str(),
                        panel["title"].as_str(),
                    ) else {
                        continue;
                    };
                    controls.push(
                        Control::button(
                            format!("panel/{plugin}/{id}"),
                            label,
                            Target::Panel(plugin.into(), id.into()),
                        )
                        .state(panel["selected"].clone()),
                    );
                }
            }
            self.panel_controls(window, &mut controls);
        }
        Surface {
            name: "workbench",
            controls,
        }
    }

    fn catalog_controls(&self, controls: &mut Vec<Control>) {
        let Some(tab) = self.resource_tab else { return };
        let panel = &self.resource_settings;
        let downloads = panel.downloads;
        if self.ui_enabled(Action::Resources) {
            for (category, id, _, label) in self.resource_categories() {
                controls.push(
                    Control::button(id, label, Target::ResourceTab(category))
                        .state(category == tab),
                );
            }
            for (id, label, active) in [
                (
                    "online",
                    self.tr("发现资源", "Discover"),
                    self.browsing_online(),
                ),
                (
                    "installed",
                    self.tr("已安装", "Installed"),
                    !self.browsing_online() && !panel.updates_only,
                ),
                ("updates", self.tr("可更新", "Updates"), panel.updates_only),
                ("downloads", self.tr("下载任务", "Downloads"), downloads),
            ] {
                if id == "updates" && tab == ResourceTab::Plugins {
                    continue;
                }
                controls.push(
                    Control::button(format!("catalog.{id}"), label, Target::ResourceView)
                        .state(active && (id == "downloads" || !downloads)),
                );
            }
        }
        if !downloads && self.ui_enabled(Action::Search) {
            if self.browsing_online() {
                controls.push(Control::button(
                    "search-resources",
                    self.tr("查询", "Search"),
                    Target::SubmitResourceSearch,
                ));
            }
            controls.push(Control::new(
                "catalog.search",
                self.resource_search_placeholder(),
                "textbox",
                Target::ResourceSearch,
            ));
        }
        if downloads && self.ui_enabled(Action::InstallState) {
            self.plugin_task_controls(controls);
        }
        controls.push(Control::scroll(
            "catalog.content",
            self.tr("资源目录", "Resource catalog"),
            &panel.scroll,
        ));
    }

    fn operate_control(
        &mut self,
        request: &Request,
        action: Action,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Reply {
        let args = &request.arguments;
        let surface = self.control_surface(window);
        if matches!(
            action,
            Action::UiTree | Action::UiFind | Action::UiInspect | Action::UiWait
        ) {
            return surface.read(self, action, args);
        }
        if !self.ui_enabled(action) || self.focused_input_is_marked(window) {
            return Err("Control unavailable while composing or disabled".into());
        }
        let id = required(args, "id")?;
        let item = surface
            .controls
            .into_iter()
            .find(|c| c.id == id && c.operation() == Some(action))
            .ok_or("Control or operation unavailable in this view")?;
        item.check_instance(args)?;
        let mut forward = |shell: &mut Shell, delegate: Action, params: Value| {
            let session = shell.session.ok_or("Missing active session")?;
            Action::resolve(delegate.id(), &shell.preferences.disabled_desktop_actions)?;
            delegate.validate(&params)?;
            shell.desktop_action(
                session,
                delegate,
                &Request::new(&request.session, delegate.id(), params),
                None,
                window,
                cx,
            )
        };
        match item.target {
            Target::Command => return forward(self, Action::Commands, json!({"id":id})),
            Target::Section => return forward(self, Action::Settings, json!({"section":id})),
            Target::CloseSettings => return forward(self, Action::CloseSettings, json!({})),
            Target::Panel(plugin, panel) => {
                return forward(
                    self,
                    Action::PluginOpen,
                    json!({"plugin":plugin,"panel":panel}),
                );
            }
            Target::Preference(key) => {
                Action::resolve(
                    Action::WritePrefs.id(),
                    &self.preferences.disabled_desktop_actions,
                )?;
                let value = if action == Action::UiToggle {
                    args["checked"].clone()
                } else {
                    let value = required(args, "value")?;
                    if !item.options.iter().any(|v| v == value) {
                        return Err("Unknown control option".into());
                    }
                    json!(value)
                };
                let saved = self.desktop_preferences(Some(&json!({(key):value})), window, cx)?;
                return Ok(json!({"id":id,"state":saved[key],"status":"saved"}));
            }
            Target::ResourceTab(tab) => self.change_catalog_view(
                tab,
                self.browsing_online(),
                self.resource_settings.updates_only,
                cx,
            ),
            Target::ResourceView => {
                let tab = self.resource_tab.ok_or("Catalog closed")?;
                if id == "catalog.downloads" {
                    self.show_resource_downloads(window, cx);
                } else {
                    self.change_catalog_view(
                        tab,
                        id == "catalog.online",
                        id == "catalog.updates",
                        cx,
                    );
                }
            }
            Target::ResourceSearch | Target::Search | Target::Find | Target::Draft => {
                let text = args["text"].as_str().ok_or("Missing text")?;
                match item.target {
                    Target::ResourceSearch => {
                        self.resource_search.set_value(text);
                        self.resource_search.focus.focus(window);
                    }
                    Target::Search => {
                        self.search.set_value(text);
                        self.search.focus.focus(window);
                    }
                    Target::Find => {
                        self.transcript.search.input.set_value(text);
                        self.transcript.search.input.focus.focus(window);
                        self.repaint_transcript(cx);
                    }
                    _ => {
                        if text.trim().is_empty() || !self.append_plugin_draft(text, cx) {
                            return Err("Draft unavailable".into());
                        }
                        self.focus_composer(window);
                    }
                }
                cx.notify();
                return Ok(json!({"status":"filled","id":id,"submitted":false}));
            }
            Target::SubmitResourceSearch => {
                self.resource_search.focus.focus(window);
                self.search_portal(cx);
            }
            Target::InspectorTab(tab) => {
                self.layout.auto_hide_empty_changes = false;
                self.show_project_tab(tab, cx);
            }
            Target::CloseContext => self.close_session_context(window, cx),
            Target::CloseDrawer => {
                if !self.dismiss_drawer(window) {
                    return Err("Drawer unavailable".into());
                }
            }
            Target::ProjectFile(control) => {
                self.perform_file_control(control, args["value"].as_str(), window, cx)?
            }
            Target::CloseFloating => {
                if !self.dismiss_floating_panel(window) {
                    return Err("Floating panel unavailable".into());
                }
            }
            Target::CloseSearch => self.close_workbench_search(window, cx),
            Target::CloseFind => {
                self.close_transcript_search(window, cx);
            }
            Target::FindStep(previous) => self.step_transcript_search(previous, cx),
            Target::Scroll(scroll) => {
                let delta = args["dy"].as_i64().ok_or("Missing scroll delta")?;
                let y = (scroll.offset().y - px(delta as f32))
                    .clamp(-scroll.max_offset().height, px(0.));
                if id == "conversation" {
                    self.transcript.reading.scroll_to(&scroll, y);
                    self.repaint_transcript(cx);
                } else {
                    scroll.set_offset(gpui::point(scroll.offset().x, y));
                }
                cx.notify();
                return Ok(
                    json!({"status":"scrolled","id":id,"top":-f32::from(scroll.offset().y)}),
                );
            }
            Target::Plugin | Target::Status => {
                return Err("This control cannot be dispatched directly".into());
            }
        }
        cx.notify();
        Ok(json!({"id":id,"status":"dispatched"}))
    }
}

impl Shell {
    pub(super) fn ui_file_target(&self, id: &str, window: &Window) -> Option<String> {
        self.control_surface(window)
            .controls
            .into_iter()
            .find_map(|item| match item.target {
                Target::ProjectFile(FileControl::File(path)) if item.id == id => Some(path),
                _ => None,
            })
    }

    pub(super) fn dispatch_ui(
        &mut self,
        request: Request,
        action: Action,
        respond: impl FnOnce(Reply) + Send + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if action == Action::UiClick
            && let Some(id) = request.arguments["id"]
                .as_str()
                .filter(|id| id.starts_with("tree/file/") || id.starts_with("tree/tab/"))
        {
            let Some(path) = self.ui_file_target(id, window) else {
                return respond(Err("File control unavailable".into()));
            };
            let Some(session) = self.session else {
                return respond(Err("Session unavailable".into()));
            };
            if self.focused_input_is_marked(window) {
                return respond(Err("Finish composing first".into()));
            }
            let Some(query) = Action::File.project_query(&json!({"path":path})) else {
                return respond(Err("File query unavailable".into()));
            };
            return self.dispatch_project_query(session, request, query, respond, window, cx);
        }
        let revision = self.navigation_revision;
        let current = super::caller::Caller::capture(self, &request.session, cx.entity_id());
        let current = move |shell: &Shell,
                            window: &Window,
                            cx: &Context<Self>,
                            request: &Request|
              -> Result<(), String> {
            if shell.navigation_revision != revision {
                return Err("Workbench context changed".into());
            }
            current
                .as_ref()
                .map_err(Clone::clone)?
                .check_foreground(shell, request, window, cx)
        };
        if action == Action::UiWait {
            let owned_page = self.agent_owns_page();
            // Capture before yielding. A new tab or batch item may already own
            // the same public control ID by the time the first poll runs.
            let mut expected = self.control_surface(window).instance(&request.arguments);
            let timeout = request.arguments["timeout_ms"]
                .as_u64()
                .map_or(WAIT_DEFAULT, Duration::from_millis);
            cx.spawn_in(window, async move |this, cx| {
                let end = cx.background_executor().now() + timeout;
                let result = loop {
                    let state = this
                        .update_in(cx, |shell, window, cx| {
                            current(shell, window, cx, &request)?;
                            if owned_page && !shell.agent_owns_page() {
                                return Err("The user took control of this page".into());
                            }
                            let surface = shell.control_surface(window);
                            surface.poll(shell, &request.arguments, &mut expected)
                        })
                        .unwrap_or_else(|_| Err("Workbench closed".into()));
                    if !matches!(state, Ok(Value::Null)) {
                        break state;
                    }
                    let remaining = end.saturating_duration_since(cx.background_executor().now());
                    if remaining.is_zero() {
                        break Err("Timed out waiting for control".into());
                    }
                    cx.background_executor()
                        .timer(WAIT_INTERVAL.min(remaining))
                        .await;
                };
                respond(result);
            })
            .detach();
            return;
        }
        #[cfg(target_os = "macos")]
        if action == Action::UiScreenshot {
            self.capture_ui(request, respond, window, cx);
            return;
        }
        if action == Action::UiClick
            && request.arguments["id"]
                .as_str()
                .is_some_and(|s| s.starts_with("plugin/"))
        {
            if let Err(error) = current(self, window, cx, &request) {
                return respond(Err(error));
            }
            let id = request.arguments["id"]
                .as_str()
                .unwrap_or_default()
                .to_owned();
            let Some(control) = self
                .control_surface(window)
                .controls
                .into_iter()
                .find(|c| c.id == id && matches!(c.target, Target::Plugin))
            else {
                respond(Err("Plugin control unavailable".into()));
                return;
            };
            let answer = window.prompt(
                gpui::PromptLevel::Warning,
                self.tr("允许触发插件控件？", "Allow this plugin control?"),
                Some(&format!("{}\n{id}", control.label)),
                &[
                    gpui::PromptButton::cancel(self.tr("取消", "Cancel")),
                    gpui::PromptButton::new(self.tr("允许一次", "Allow once")),
                ],
                cx,
            );
            cx.spawn_in(window, async move |this, cx| {
                if answer.await != Ok(1) {
                    respond(Err("Plugin action declined".into()));
                    return;
                }
                let result = this
                    .update_in(cx, |shell, window, cx| {
                        current(shell, window, cx, &request)?;
                        if !shell
                            .control_surface(window)
                            .controls
                            .iter()
                            .any(|c| c.id == id && matches!(c.target, Target::Plugin))
                        {
                            return Err("Plugin control expired".into());
                        }
                        shell.activate_panel_control(&id, window)?;
                        Ok(json!({"status":"dispatched","id":id}))
                    })
                    .unwrap_or_else(|_| Err("Workbench closed".into()));
                respond(result);
            })
            .detach();
            return;
        }
        if matches!(action, Action::UiTree | Action::UiFind | Action::UiInspect) {
            respond(
                self.control_surface(window)
                    .read(self, action, &request.arguments),
            );
        } else {
            respond(self.with_agent_navigation(|shell| {
                shell.operate_control(&request, action, window, cx)
            }));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strict_control_arguments_and_plugin_aliases() {
        use super::super::plugin_tools::bind_alias;
        for (action, args) in [
            (Action::UiFind, json!({})),
            (
                Action::UiInspect,
                json!({"id":"files.document","instance":"bad"}),
            ),
            (
                Action::UiSelect,
                json!({"id":"files.mode","instance":false,"value":"source"}),
            ),
            (Action::UiFind, json!({"limit":1})),
            (Action::UiTree, json!({"limit":0})),
            (Action::UiTree, json!({"offset":-1})),
            (Action::UiToggle, json!({"id":"x","checked":"false"})),
            (Action::UiFill, json!({"id":"x","text":"test\n"})),
            (Action::UiFill, json!({"id":"x","text":"界".repeat(1400)})),
            (Action::UiClick, json!({"id":"x","confirm":true})),
            (Action::UiInspect, json!({"id":"x y"})),
            (Action::UiWait, json!({"id":"x","timeout_ms":10001})),
            (Action::UiScroll, json!({"id":"x","dy":1.5})),
        ] {
            assert!(action.validate(&args).is_err());
        }
        let action = "plugin/sample/double";
        let mut request = Request::new(
            "session",
            action,
            json!({"registration":"a".repeat(64),"input":{"x":2}}),
        );
        bind_alias(&mut request).unwrap();
        assert_eq!(request.arguments["plugin"], "sample");
        assert_eq!(request.arguments["name"], "double");
        let resolved = Action::resolve(action, &Default::default()).unwrap();
        assert!(resolved == Action::PluginCallTool);
        resolved.validate(&request.arguments).unwrap();
        assert!(bind_alias(&mut request).is_err());
        assert!(Action::resolve(action, &["plugins.call_tool".to_owned()].into()).is_err());
        for invalid in [
            "plugin/a/../x",
            "plugin/other/",
            "plugin//tool",
            "ui.custom",
        ] {
            assert!(Action::resolve(invalid, &Default::default()).is_err());
        }
    }

    #[cfg(feature = "ui-tests")]
    #[gpui::test]
    fn waits_follow_the_original_transfer_and_document_only(cx: &mut gpui::TestAppContext) {
        use gpui::AppContext;
        cx.update(|cx| {
            gpui_component::init(cx);
            crate::updates::Updates::initialize(vec![], cx);
            let view = cx.new(|cx| {
                Shell::new(
                    crate::data::Snapshot::fixture(),
                    None,
                    gpui::WindowAppearance::Light,
                    cx,
                )
            });
            let shell = view.read(cx);
            for id in ["files.document", "plugins.transfer", "install/sample/1.0.0"] {
                let original = uuid::Uuid::new_v4();
                let next = uuid::Uuid::new_v4();
                let surface = |key, state: &str| Surface {
                    name: "workbench",
                    controls: vec![Control::status(id.into(), "sample".into(), state).bound(key)],
                };
                let mut expected = None;
                let args = json!({"id":id,"state":"done"});
                assert_eq!(
                    surface(original, "loading")
                        .poll(shell, &args, &mut expected)
                        .unwrap(),
                    Value::Null
                );
                assert_eq!(expected, Some(original));
                assert!(
                    surface(next, "done")
                        .poll(shell, &args, &mut expected)
                        .is_err()
                );
                let done = surface(original, "done")
                    .poll(shell, &args, &mut expected)
                    .unwrap();
                assert_eq!(done["element"]["instance"], original.to_string());
                let stale = json!({"id":id,"instance":original.to_string()});
                assert!(
                    surface(next, "done")
                        .read(shell, Action::UiInspect, &stale)
                        .is_err()
                );
                assert!(
                    surface(next, "done")
                        .poll(shell, &stale, &mut None)
                        .is_err()
                );
                let empty = Surface {
                    name: "workbench",
                    controls: Vec::new(),
                };
                assert!(empty.poll(shell, &args, &mut expected).is_err());
                assert!(
                    empty
                        .poll(shell, &json!({"id":id,"state":"absent"}), &mut expected)
                        .unwrap()["element"]
                        .is_null()
                );
            }
        });
    }

    #[cfg(feature = "ui-tests")]
    #[gpui::test]
    fn controls_are_bound_to_the_current_surface_and_preserve_drafts(
        cx: &mut gpui::TestAppContext,
    ) {
        use gpui::AppContext;
        cx.update(|cx| {
            gpui_component::init(cx);
            crate::updates::Updates::initialize(vec![], cx);
        });
        let (_, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| {
                Shell::new(
                    crate::data::Snapshot::fixture(),
                    None,
                    window.appearance(),
                    cx,
                )
            });
            crate::prepare_node_view(&view, window, cx, false);
            Workbench::root(view, window, cx)
        });
        cx.simulate_resize(gpui::size(px(1280.), px(820.)));
        cx.run_until_parked();
        let view = cx.update(|window, cx| {
            Workbench::from_window(window, cx)
                .unwrap()
                .read(cx)
                .active()
        });
        let run = |cx: &mut gpui::VisualTestContext, action: Action, args: Value| {
            let result = cx.update(|window, cx| {
                view.update(cx, |shell, cx| {
                    let request = Request::new(
                        &shell.snapshot.sessions[shell.session.unwrap()].id,
                        action.id(),
                        args,
                    );
                    action.validate(&request.arguments)?;
                    shell.with_agent_navigation(|shell| {
                        shell.operate_control(&request, action, window, cx)
                    })
                })
            });
            cx.run_until_parked();
            result
        };
        let tree = run(cx, Action::UiTree, json!({})).unwrap();
        assert_eq!(tree["surface"], "workbench");
        let page = run(cx, Action::UiTree, json!({"limit":1})).unwrap();
        assert_eq!(page["nextOffset"], 1);
        let second = run(
            cx,
            Action::UiTree,
            json!({"limit":1,"offset":page["nextOffset"]}),
        )
        .unwrap();
        assert_eq!(second["elements"][0], tree["elements"][1]);
        assert!(run(cx, Action::UiTree, json!({"offset":99999})).unwrap()["nextOffset"].is_null());
        let buttons = run(cx, Action::UiFind, json!({"role":"button","limit":1})).unwrap();
        assert_eq!(buttons["nextOffset"], 1);
        run(cx, Action::UiClick, json!({"id":"workbench.context.open"})).unwrap();
        assert_eq!(
            run(cx, Action::UiInspect, json!({"id":"dialog"})).unwrap()["element"]["state"],
            "context"
        );
        run(cx, Action::UiClick, json!({"id":"context.close"})).unwrap();
        cx.simulate_resize(gpui::size(px(560.), px(820.)));
        cx.run_until_parked();
        run(cx, Action::UiClick, json!({"id":"workbench.files.open"})).unwrap();
        assert_eq!(
            run(cx, Action::UiTree, json!({})).unwrap()["surface"],
            "panel"
        );
        run(cx, Action::UiClick, json!({"id":"project-changes"})).unwrap();
        assert_eq!(
            run(cx, Action::UiInspect, json!({"id":"project-changes"})).unwrap()["element"]["state"],
            true
        );
        run(cx, Action::UiClick, json!({"id":"drawer.close"})).unwrap();
        cx.simulate_resize(gpui::size(px(1280.), px(820.)));
        cx.run_until_parked();
        let store = crate::shell::desktop_plugins::Store(serde_json::from_value(json!({"records":[{
            "manifest":{"schemaVersion":2,"id":"test.plugin","version":"1.0.0","name":"Test","engines":{"work":"*"},"contributions":[
                {"type":"ui","slot":"workspace.floating.panel","scope":"session","id":"quick","title":"Quick"}
            ]},"enabled":true,"sha256":"a".repeat(64)
        }]})).unwrap());
        cx.update(|_, cx| view.update(cx, |shell, _| shell.desktop_plugins.set_archives(store)));
        run(cx, Action::UiClick, json!({"id":"panel/test.plugin/quick"})).unwrap();
        assert!(cx.update(|_, cx| view.read(cx).floating_visible()));
        run(cx, Action::UiClick, json!({"id":"floating.close"})).unwrap();
        assert!(!cx.update(|_, cx| view.read(cx).floating_visible()));
        assert!(run(cx, Action::UiClick, json!({"id":"floating.close"})).is_err());
        let draft = json!({"id":"composer.input","text":"测试草稿"});
        assert_eq!(
            run(cx, Action::UiFill, draft.clone()).unwrap()["submitted"],
            false
        );
        assert!(run(cx, Action::UiFill, draft).is_err());
        assert!(
            !run(cx, Action::UiTree, json!({}))
                .unwrap()
                .to_string()
                .contains("测试草稿")
        );
        assert!(run(cx, Action::UiClick, json!({"id":"confirm-plugin-tar"})).is_err());
        for id in ["workbench.settings.open", "settings-appearance"] {
            run(cx, Action::UiClick, json!({"id":id})).unwrap();
        }
        let id = "preferences.animations";
        let state = run(cx, Action::UiInspect, json!({"id":id})).unwrap();
        assert_eq!(state["element"]["role"], "switch");
        assert!(run(cx, Action::UiClick, json!({"id":id})).is_err());
        assert!(
            run(
                cx,
                Action::UiSelect,
                json!({"id":"preferences.color","value":"unknown"})
            )
            .is_err()
        );
        cx.update(|_, cx| {
            view.update(cx, |shell, _| {
                shell
                    .preferences
                    .disabled_desktop_actions
                    .insert("preferences.update".into());
            })
        });
        let read_only = run(cx, Action::UiInspect, json!({"id":id})).unwrap();
        assert_eq!(read_only["element"]["state"], state["element"]["state"]);
        assert!(read_only["element"]["action"].is_null());
        assert!(run(cx, Action::UiToggle, json!({"id":id,"checked":false})).is_err());
        run(cx, Action::UiClick, json!({"id":"settings.close"})).unwrap();
        cx.update(|w, cx| view.update(cx, |shell, cx| shell.open_settings(w, cx)));
        assert_eq!(
            run(cx, Action::UiTree, json!({})).unwrap()["surface"],
            "protected"
        );
        assert!(
            run(
                cx,
                Action::UiWait,
                json!({"id":"preferences.animations","state":"absent"})
            )
            .is_err()
        );
        assert!(run(cx, Action::UiClick, json!({"id":"settings.close"})).is_err());
        cx.update(|_, cx| {
            let shell = view.read(cx);
            assert_eq!(
                shell.drafts.get(&shell.draft_key()).unwrap().input.text,
                "测试草稿"
            );
        });
    }
}
