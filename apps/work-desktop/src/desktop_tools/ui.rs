//! Semantic controls for the current local workbench. Never inject OS events or
//! expose text buffers. Resolve the target again for every operation.
use super::{Action, Reply, Request, Shell, Workbench, required, search};
use crate::shell::resource_settings::ResourceTab;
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
            .all(|b| b.is_ascii_alphanumeric() || b"._-/".contains(&b))
}

enum Target {
    Command,
    Section,
    CloseSettings,
    CloseSearch,
    CloseFind,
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
            target,
        }
    }
    fn button(id: impl Into<String>, label: impl Into<String>, target: Target) -> Self {
        Self::new(id, label, "button", target)
    }
    fn state(mut self, state: impl Into<Value>) -> Self {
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
    fn scroll(id: &str, label: &str, scroll: &ScrollHandle) -> Self {
        Self::new(id, label, "scroll", Target::Scroll(scroll.clone())).state(json!({
            "top": -f32::from(scroll.offset().y), "max": f32::from(scroll.max_offset().height)
        }))
    }
    fn operation(&self) -> Option<Action> {
        match self.role {
            "button" => Some(Action::UiClick),
            "textbox" => Some(Action::UiFill),
            "switch" => Some(Action::UiToggle),
            "select" => Some(Action::UiSelect),
            "scroll" => Some(Action::UiScroll),
            _ => None,
        }
    }
    fn describe(&self, shell: &Shell) -> Value {
        let action = self
            .operation()
            .filter(|a| shell.ui_enabled(*a))
            .map(Action::id);
        let source = if matches!(self.target, Target::Plugin | Target::Panel(..)) {
            "plugin"
        } else {
            "workbench"
        };
        json!({"id":self.id, "label":self.label, "role":self.role, "state":self.state,
            "options":self.options, "action":action, "source":source})
    }
}

struct Surface {
    name: &'static str,
    controls: Vec<Control>,
}
impl Surface {
    fn read(&self, shell: &Shell, action: Action, args: &Value) -> Reply {
        if matches!(action, Action::UiInspect | Action::UiWait) {
            let item = self.controls.iter().find(|item| item.id == args["id"]);
            if action == Action::UiWait {
                let state = args["state"].as_str().unwrap_or("present");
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
        let mut controls = self.controls.iter().filter(|c| {
            role.is_none_or(|r| c.role == r)
                && (c.id.to_lowercase().contains(&query) || c.label.to_lowercase().contains(&query))
        });
        let elements: Vec<_> = controls
            .by_ref()
            .take(MAX_CONTROLS)
            .map(|c| c.describe(shell))
            .collect();
        Ok(json!({"surface":self.name,"elements":elements,"truncated":controls.next().is_some()}))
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
            if self.ui_enabled(Action::ReadPrefs) && self.ui_enabled(Action::WritePrefs) {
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
        if !self.navigation_keyboard_enabled()
            || self.layout.overlay.is_some()
            || self.layout.inspector_fullscreen
        {
            return protected();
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
                        self.search_portal(cx);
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
    pub(super) fn dispatch_ui(
        &mut self,
        request: Request,
        action: Action,
        respond: impl FnOnce(Reply) + Send + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let revision = self.navigation_revision;
        let Some(node) = self.node.clone() else {
            respond(Err("Node unavailable".into()));
            return;
        };
        let current = move |shell: &Shell,
                            window: &Window,
                            cx: &Context<Self>,
                            request: &Request|
              -> Result<(), String> {
            if shell.navigation_revision != revision
                || !Workbench::shows(cx.entity_id(), window, cx)
                || !shell
                    .node
                    .as_ref()
                    .is_some_and(|n| n.same_connection(&node))
            {
                return Err("Workbench context changed".into());
            }
            shell.validated_request(request).map(drop)
        };
        if action == Action::UiWait {
            let timeout = request.arguments["timeout_ms"]
                .as_u64()
                .map_or(WAIT_DEFAULT, Duration::from_millis);
            cx.spawn_in(window, async move |this, cx| {
                let end = cx.background_executor().now() + timeout;
                let result = loop {
                    let state = this
                        .update_in(cx, |shell, window, cx| {
                            current(shell, window, cx, &request)?;
                            shell
                                .control_surface(window)
                                .read(shell, action, &request.arguments)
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
        assert!(run(cx, Action::UiToggle, json!({"id":id,"checked":false})).is_err());
        run(cx, Action::UiClick, json!({"id":"settings.close"})).unwrap();
        cx.update(|w, cx| view.update(cx, |shell, cx| shell.open_settings(w, cx)));
        assert_eq!(
            run(cx, Action::UiTree, json!({})).unwrap()["surface"],
            "protected"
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
