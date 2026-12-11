//! Dispatch the embedded extension through the owning workbench and its normal UI actions.
use super::{
    Shell, mcp_config, project_files::Tab, tool_files, workbench::Workbench,
    workbench_search as search,
};
use desktop_tools_protocol::{DIRECTORY, Reply, Request};
use gpui::{Context, Window, prelude::*};
use notify::{EventKind, RecursiveMode, Watcher as _};
use serde_json::{Value, json};
use std::{collections::BTreeSet, path::Path};
use work_host::setup::DesktopSetup;

macro_rules! actions {
    ($( $(#[$attr:meta])* $case:ident => ($name:literal, $args:literal, $help:literal, $english:literal) ),+ $(,)?) => {
        #[derive(Clone, Copy, PartialEq)]
        pub(super) enum Action { $($(#[$attr])* $case),+ }
        impl Action {
            pub(super) const ALL: &'static [Self] = &[$($(#[$attr])* Self::$case),+];
            pub(super) fn id(self) -> &'static str {
                match self { $( $(#[$attr])* Self::$case => $name, )+ }
            }
            pub(super) fn description(self) -> (&'static str, &'static str) {
                match self { $( $(#[$attr])* Self::$case => ($help, $english), )+ }
            }
            fn parse(id: &str) -> Option<Self> {
                match id { $( $(#[$attr])* $name => Some(Self::$case), )+ _ => None }
            }
            fn parameters(self) -> &'static str {
                match self { $( $(#[$attr])* Self::$case => $args, )+ }
            }
        }
    }
}
actions! {
    Capabilities => ("capabilities", "", "列出动作、设置分类和当前可用的工作台命令", "List available actions, commands and settings sections"),
    ReadPrefs => ("preferences.get", "", "读取可修改的桌面偏好", "Read editable desktop preferences"),
    WritePrefs => ("preferences.update", "changes", "批量保存外观、工具活动、通知、审阅及更新偏好，字段见 preferences.get", "Save appearance, tool activity, notification, review and update preferences"),
    State => ("workspace.state", "", "获取当前项目、会话和右栏标签", "Show the active project, conversation and inspector tab"),
    Commands => ("commands.run", "id", "执行 capabilities 返回的工作台命令", "Run an available workbench command"),
    Settings => ("settings.open", "section", "打开指定设置分类", "Open a settings section"),
    CloseSettings => ("settings.close", "", "关闭设置", "Close settings"),
    Projects => ("projects.list", "", "列出本节点的项目", "List projects on this node"),
    AddProject => ("projects.add", "", "打开添加项目表单", "Open the Add Project form"),
    ProjectRename => ("projects.rename", "", "打开当前项目的重命名表单", "Open the current project's rename form"),
    SessionPin => ("sessions.pin", "pinned", "固定或取消固定当前会话", "Pin or unpin the current conversation"),
    Sessions => ("sessions.list", "", "列出当前项目的会话", "List conversations in this project"),
    SessionOpen => ("sessions.open", "id", "切换到同项目的指定会话", "Switch to another conversation in this project"),
    SessionStatus => ("sessions.status", "", "打开当前会话状态", "Show the current conversation's status"),
    SessionRename => ("sessions.rename", "", "打开当前会话重命名表单", "Open the current conversation's rename form"),
    Fork => ("sessions.fork", "", "从当前会话创建分支会话", "Fork the current conversation"),
    Usage => ("sessions.usage", "", "刷新并打开会话用量与上下文", "Refresh and open conversation usage and context"),
    FileTabs => ("files.tabs", "", "列出当前项目已打开的源码标签", "List open source file tabs for this project"),
    FileSave => ("files.save", "", "保存活动源码标签的修改", "Save changes to the active source file"),
    FileClose => ("files.close", "", "关闭活动源码标签，沿用未保存修改确认", "Close the active file, prompting for unsaved changes"),
    File => ("files.open", "path, line?", "在右栏打开项目文件，可定位行号", "Open a project file at an optional line number"),
    Changes => ("changes.open", "", "在右栏查看工作树变更", "Show working tree changes in the inspector"),
    Git => ("git.open", "", "打开 Git 面板", "Open the Git panel"),
    Review => ("review.run", "", "按桌面当前审阅设置发起工作树审阅", "Start a working tree review using desktop review settings"),
    Browser => ("browser.open", "url?", "在右栏新建网页标签", "Open a new browser tab in the inspector"),
    Tabs => ("browser.list", "", "列出网页标签及当前标签", "List browser tabs and the selected tab"),
    Navigate => ("browser.navigate", "url, id?", "在现有标签里导航到 HTTP(S) 地址", "Navigate a tab to an HTTP or HTTPS address"),
    Back => ("browser.back", "id?", "返回上一页", "Go back one page"),
    Forward => ("browser.forward", "id?", "前进到下一页", "Go forward one page"),
    Show => ("browser.select", "id", "显示指定网页标签", "Select a browser tab"),
    Reload => ("browser.reload", "id?", "刷新指定或当前嵌入的网页", "Reload a browser tab"),
    #[cfg(target_os="macos")]
    Annotate => ("browser.annotate", "enabled, id?", "开启或取消当前网页的元素批注，开启后等待用户点选", "Start or cancel element annotation in the current page"),
    Viewport => ("browser.viewport", "mode, id?", "调整网页视口：fit 自适应，mobile 最大 390 像素", "Switch between fit-to-window and mobile viewport widths"),
    External => ("browser.open_external", "id?", "在系统默认浏览器打开标签当前的 HTTP(S) 地址", "Open the tab's HTTP or HTTPS address in the system browser"),
    ConsoleErrors => ("browser.console_errors", "id?", "读取当前可见网页的控制台错误和未处理异常", "Read console errors and unhandled exceptions from the visible webpage"),
    Screenshot => ("browser.screenshot", "id?", "截取当前可见网页，返回图片和像素宽高", "Capture the visible page and return its image and dimensions"),
    Click => ("browser.click", "x, y, id?", "点击当前可见网页，坐标以网页截图左上角为原点", "Click the visible page at screenshot coordinates"),
    Scroll => ("browser.scroll", "dy, dx?, id?", "按像素滚动当前网页，正数向下或向右", "Scroll the visible page by a pixel offset"),
    Close => ("browser.close", "id?", "关闭指定或当前网页", "Close a browser tab"),
    Resources => ("resources.list", "kind?", "列出已安装的 extension、package、skill 或 plugin", "List installed extensions, packages, skills or plugins"),
    Search => ("resources.search", "kind?, name?", "查询官方目录中的资源", "Search the official resource catalog"),
    Refresh => ("resources.refresh", "kind?", "刷新资源目录", "Refresh the resource catalog"),
    Install => ("resources.install", "name, kind?, source?, version?", "打开官方资源安装预览，或按本机路径预填安装表单", "Open an installation preview or prefill a local install form"),
    ResourceChange => ("resources.change", "operation, reference, kind?", "为已安装资源打开 update、reinstall、copy 或 remove 确认页；reference 来自 resources.list", "Open confirmation for updating, reinstalling, copying or removing a resource"),
    PluginEnabled => ("plugins.set_enabled", "id, enabled", "启用或停用已安装桌面插件", "Enable or disable an installed desktop plugin"),
    InstallState => ("resources.status", "", "查看安装操作是否仍在执行、等待确认或已结束", "Show installation progress or pending confirmation"),
    Providers => ("providers.list", "", "列出服务商及模型 ID", "List providers and model IDs"),
    ProviderAdd => ("providers.add", "definition?", "打开供应商添加向导，可预填 {id,name,api,baseUrl,models}，凭据在桌面输入", "Open the provider setup wizard"),
    ProviderEdit => ("providers.edit", "id", "打开指定模型供应商的管理表单", "Open settings for a model provider"),
    NodeConnect => ("nodes.connect", "", "打开连接节点表单", "Open the node connection form"),
    NodeRefresh => ("nodes.refresh", "", "刷新本机协同状态", "Refresh local collaboration status"),
    Updates => ("updates.check", "", "检查桌面应用更新", "Check for desktop application updates"),
    McpList => ("mcp.list", "", "列出本机 MCP 服务器名称及传输类型", "List local MCP servers and their transports"),
    McpAdd => ("mcp.add", "name, url", "新增本机 HTTP MCP 服务器配置", "Add a local HTTP MCP server"),
    McpUpdate => ("mcp.update", "name, url", "更新已有 HTTP MCP 服务器并保留其他配置", "Update an HTTP MCP server's address"),
}
impl Action {
    fn catalog(disabled: &BTreeSet<String>) -> Vec<Value> {
        Self::ALL.iter().filter(|action| !disabled.contains(action.id())).map(|action| {
            json!({"action": action.id(), "arguments": action.parameters(), "description": action.description().0})
        }).collect()
    }

    fn resolve(id: &str, disabled: &BTreeSet<String>) -> Result<Self, String> {
        let action = Self::parse(id).ok_or("Unknown desktop action")?;
        if disabled.contains(id) {
            return Err(format!(
                "Desktop action {id} is disabled in Desktop Tools settings"
            ));
        }
        Ok(action)
    }

    fn validate(self, arguments: &Value) -> Result<(), String> {
        let values = arguments.as_object().ok_or("arguments must be an object")?;
        let parameters = self
            .parameters()
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty());
        for key in values.keys() {
            if !parameters.clone().any(|p| p.trim_end_matches('?') == key) {
                return Err(format!("Unknown argument: {key}"));
            }
        }
        for parameter in parameters {
            let name = parameter.trim_end_matches('?');
            let Some(value) = values.get(name) else {
                if name == parameter {
                    return Err(format!("Missing argument: {name}"));
                }
                continue;
            };
            let valid = match name {
                "changes" | "definition" => value.is_object(),
                "enabled" | "pinned" => value.is_boolean(),
                "mode" if self == Self::Viewport => {
                    matches!(value.as_str(), Some("fit" | "mobile"))
                }
                "x" | "y" => value.as_u64().is_some_and(|v| u32::try_from(v).is_ok()),
                "dx" | "dy" => value.as_i64().is_some_and(|v| i32::try_from(v).is_ok()),
                #[cfg(target_os = "macos")]
                "id" if self == Self::Annotate => value.as_u64().is_some_and(|n| n > 0),
                "line" => value
                    .as_u64()
                    .is_some_and(|n| n > 0 && u32::try_from(n).is_ok()),
                "id" if matches!(
                    self,
                    Self::Reload
                        | Self::Back
                        | Self::Forward
                        | Self::Close
                        | Self::Show
                        | Self::Navigate
                        | Self::Viewport
                        | Self::External
                        | Self::Screenshot
                        | Self::ConsoleErrors
                        | Self::Click
                        | Self::Scroll
                ) =>
                {
                    value.as_u64().is_some_and(|n| n > 0)
                }
                _ => value.as_str().is_some_and(|s| !s.trim().is_empty()),
            };
            if !valid {
                return Err(format!("Invalid argument: {name}"));
            }
        }
        Ok(())
    }
}

fn required<'a>(args: &'a Value, key: &str) -> Result<&'a str, String> {
    args[key]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| format!("Missing string argument: {key}"))
}
fn number(args: &Value, key: &str) -> Result<Option<u64>, String> {
    args.get(key)
        .map(|v| {
            v.as_u64()
                .filter(|n| *n > 0)
                .ok_or_else(|| format!("{key} must be a positive integer"))
        })
        .transpose()
}
pub(super) fn project_file(root: &str, path: &str) -> Result<String, String> {
    let relative = tool_files::project_path(path, root).ok_or("Invalid project path")?;
    super::project_files::local_file(Path::new(root), &relative)
        .ok_or("Select an existing file inside this project")?;
    Ok(relative)
}

impl Shell {
    pub(super) fn listen_desktop_tools(
        &mut self,
        owner: &DesktopSetup,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.desktop_tools = None;
        let Some(root) = owner.session_launcher_dir().map(|dir| dir.join(DIRECTORY)) else {
            return;
        };
        let (wake, mut events) = tokio::sync::mpsc::channel(1);
        let start = (|| {
            desktop_tools_protocol::prepare(&root).map_err(notify::Error::io)?;
            let signal = wake.clone();
            let mut watcher =
                notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
                    if !matches!(
                        event,
                        Ok(notify::Event {
                            kind: EventKind::Access(_),
                            ..
                        })
                    ) {
                        let _ = signal.try_send(());
                    }
                })?;
            watcher.watch(&root.join("inbox"), RecursiveMode::NonRecursive)?;
            Ok::<_, notify::Error>(watcher)
        })();
        let watcher = match start {
            Ok(w) => w,
            Err(error) => {
                eprintln!("desktop-tools: {error}");
                return;
            }
        };
        let _ = wake.try_send(());
        self.desktop_tools = Some(cx.spawn_in(window, async move |this, cx| {
            let _watcher = watcher;
            while events.recv().await.is_some() {
                if cx
                    .update(|window, cx| {
                        this.update(cx, |shell, cx| {
                            if let Err(error) =
                                desktop_tools_protocol::serve(&root, |request, response| {
                                    shell.handle_desktop_request(request, response, window, cx)
                                })
                            {
                                eprintln!("desktop-tools inbox: {error}");
                            }
                        })
                    })
                    .is_err()
                {
                    break;
                }
            }
        }));
    }
    fn handle_desktop_request(
        &mut self,
        request: Request,
        response: desktop_tools_protocol::Response,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !Workbench::shows(cx.entity_id(), window, cx) {
            response.send(Err("Open the calling node in the workbench first".into()));
            return;
        }
        let (session, action) = match self.validated_request(&request) {
            Ok(target) => target,
            Err(error) => {
                response.send(Err(error));
                return;
            }
        };
        let args = &request.arguments;
        let interaction = match action {
            Action::Screenshot => Some(super::browser::Interaction::Screenshot),
            Action::ConsoleErrors => Some(super::browser::Interaction::ConsoleErrors),
            Action::Click => Some(super::browser::Interaction::Click {
                x: args["x"].as_u64().unwrap() as u32,
                y: args["y"].as_u64().unwrap() as u32,
            }),
            Action::Scroll => Some(super::browser::Interaction::Scroll {
                dx: args["dx"].as_i64().unwrap_or(0) as i32,
                dy: args["dy"].as_i64().unwrap() as i32,
            }),
            _ => None,
        };
        if let Some(interaction) = interaction {
            match self.target_browser(args).and_then(|id| {
                self.browser_interaction(id, interaction, window)
                    .map(|pending| (id, pending))
            }) {
                Ok((id, pending)) => {
                    let revision = self.navigation_revision;
                    let owner = cx.entity_id();
                    let timeout = cx
                        .background_executor()
                        .timer(desktop_tools_protocol::TIMEOUT);
                    let job = cx.background_spawn(async move {
                        match futures_util::future::select(Box::pin(pending.finish()), timeout)
                            .await
                        {
                            futures_util::future::Either::Left((result, _)) => result,
                            futures_util::future::Either::Right(_) => {
                                Err("Browser operation timed out".into())
                            }
                        }
                    });
                    cx.spawn_in(window, async move |this, cx| {
                        let mut result = job.await;
                        if matches!(action, Action::Screenshot | Action::ConsoleErrors)
                            && result.is_ok()
                            && !cx
                                .update(|window, cx| {
                                    Workbench::shows(owner, window, cx)
                                        && this.upgrade().is_some_and(|view| {
                                            let shell = view.read(cx);
                                            shell.navigation_revision == revision
                                                && (action != Action::ConsoleErrors
                                                    || shell.selected_browser_tab() == Some(id))
                                                && shell.validated_request(&request).is_ok()
                                        })
                                })
                                .unwrap_or(false)
                        {
                            result =
                                Err("The calling session or browser tab changed during capture"
                                    .into());
                        }
                        cx.background_spawn(async move { response.send(result) })
                            .await;
                    })
                    .detach();
                }
                Err(error) => response.send(Err(error)),
            }
        } else {
            response.send(self.desktop_action(session, action, &request.action, args, window, cx));
        }
    }

    fn target_browser(&self, args: &Value) -> Result<u64, String> {
        number(args, "id")?
            .or(self.selected_browser_tab())
            .ok_or_else(|| "Specify a browser tab id".into())
    }

    fn validated_request(&self, request: &Request) -> Result<(usize, Action), String> {
        if !self.node.as_ref().is_some_and(crate::data::Node::is_local) {
            return Err("This window is not connected to the supervised local node".into());
        }
        let session = self
            .session
            .filter(|&i| {
                self.snapshot
                    .sessions
                    .get(i)
                    .is_some_and(|s| s.id == request.session && !s.deleted)
            })
            .ok_or("Open the calling session in the local workbench first")?;
        let action = Action::resolve(&request.action, &self.preferences.disabled_desktop_actions)?;
        action.validate(&request.arguments)?;
        Ok((session, action))
    }
    fn desktop_action(
        &mut self,
        session: usize,
        action: Action,
        name: &str,
        args: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Reply {
        use Action::*;
        let project = self
            .project
            .and_then(|i| self.snapshot.projects.get(i))
            .filter(|p| !p.removed);
        let result = match action {
            Capabilities => {
                json!({"actions":Action::catalog(&self.preferences.disabled_desktop_actions),"commands":search::COMMANDS.iter().map(|c|json!({"id":c.id,"name":c.label.0,"available":c.available(self,window)})).collect::<Vec<_>>(),"settings":Self::desktop_settings_sections()})
            }
            State => {
                let tab = match self.files.tab {
                    Tab::Files => "files",
                    Tab::Changes => "changes",
                    Tab::Git => "git",
                    Tab::Browser(_) => "browser",
                    Tab::Attachment => "attachment",
                    Tab::Search => "search",
                    Tab::FileHistory => "fileHistory",
                };
                json!({"project":project.map(|p|&p.id),"session":self.snapshot.sessions[session].id,
                      "tab":tab,"browserTab":self.files.tab.browser_id()})
            }
            Commands => {
                let id = required(args, "id")?;
                let command = search::COMMANDS
                    .iter()
                    .find(|c| c.id == id && c.available(self, window))
                    .ok_or("Workbench command unavailable")?;
                (command.execute)(self, window, cx);
                json!({"status":"dispatched","id":id})
            }
            ReadPrefs => return self.desktop_preferences(None, window, cx),
            WritePrefs => {
                return self.desktop_preferences(
                    Some(args.get("changes").ok_or("Missing changes")?),
                    window,
                    cx,
                );
            }
            Settings => {
                self.desktop_settings_section(required(args, "section")?, window, cx)?;
                json!({"status":"opened"})
            }
            CloseSettings => {
                self.close_settings(window, cx);
                json!({"status":if self.settings.open{"still_open"}else{"closed"}})
            }
            Projects => {
                json!({"projects":self.snapshot.projects.iter().filter(|p|!p.removed).map(|p|json!({"id":p.id,"name":p.name})).collect::<Vec<_>>()})
            }
            AddProject => {
                self.open_project_form_on_current_node(window, cx);
                json!({"status":"form_requested"})
            }
            ProjectRename => {
                let i = self.project.ok_or("No current project")?;
                self.open_project_rename(i, window, cx);
                json!({"status":"editor_requested"})
            }
            SessionPin => {
                let pinned = args["pinned"]
                    .as_bool()
                    .ok_or("pinned must be true or false")?;
                if self.snapshot.sessions[session].pinned == pinned {
                    return Ok(json!({"status":"unchanged","pinned":pinned}));
                }
                if !self.quick_session_edit_available(session, false) {
                    return Err("Pin is unavailable for this session".into());
                }
                self.quick_session_edit(session, false, cx);
                json!({"status":"requested","pinned":pinned})
            }
            Sessions => {
                json!({"sessions":self.snapshot.sessions.iter().filter(|s|!s.deleted&& project.is_some_and(|p|s.project_id==p.id)).map(|s|json!({"id":s.id,"title":s.title,"archived":s.archived})).collect::<Vec<_>>()})
            }
            SessionOpen => {
                let id = required(args, "id")?;
                let target = self
                    .snapshot
                    .sessions
                    .iter()
                    .position(|s| {
                        s.id == id
                            && !s.deleted
                            && !s.archived
                            && project.is_some_and(|p| s.project_id == p.id)
                    })
                    .ok_or("Unknown active project session")?;
                self.select_session(target, cx);
                json!({"status":"selected","id":id})
            }
            SessionStatus => {
                self.open_session_status(session, window, cx);
                json!({"status":"opened"})
            }
            SessionRename => {
                if !self.can_rename_from_menu(session) {
                    return Err("Cannot rename the current session".into());
                }
                self.open_session_rename(session, window, cx);
                json!({"status":"editor_open"})
            }
            Fork => {
                if !self.can_fork() {
                    return Err("Fork unavailable for the current session".into());
                }
                self.start_fork(None, cx);
                json!({"status":"fork_requested"})
            }
            Usage => {
                self.refresh_session_usage(cx);
                self.open_session_context(window, cx);
                json!({"status":"refresh_requested"})
            }
            FileTabs | FileSave | FileClose => return self.desktop_documents(name, window, cx),
            File => {
                let p = project.ok_or("No project selected")?;
                let path = project_file(&p.path, required(args, "path")?)?;
                let line = number(args, "line")?
                    .map(u32::try_from)
                    .transpose()
                    .map_err(|_| "Invalid line number")?;
                self.open_tool_source(&p.id.clone(), &path, line, window, cx);
                json!({"status":"open_requested","path":path,"line":line})
            }
            Changes | Git => {
                if action == Git && !self.git_plugin_available() {
                    return Err("Git panel unavailable".into());
                }
                self.reveal_inspector(window);
                self.show_project_tab(
                    if action == Changes {
                        Tab::Changes
                    } else {
                        Tab::Git
                    },
                    cx,
                );
                json!({"status":"opened"})
            }
            Review => {
                if !self.can_run_review() {
                    return Err("Review is unavailable in the current session".into());
                }
                self.run_review(cx);
                json!({"status":"review_requested"})
            }
            Browser => {
                let url = args
                    .get("url")
                    .map(|_| {
                        let raw = required(args, "url")?;
                        work_viewmodel::conversation::markdown::safe_href(raw)
                            .ok_or("Only HTTP(S) URLs are supported".to_string())
                    })
                    .transpose()?;
                self.reveal_inspector(window);
                let before = self.browser_ids().len();
                self.add_browser_tab(url, window, cx);
                let ids = self.browser_ids();
                if before == ids.len() {
                    return Err("Embedded browser could not open a tab".into());
                }
                json!({"status":"opened","id":ids.last()})
            }
            Tabs => json!({"tabs":self.browser_ids(),"active":self.files.tab.browser_id()}),
            Screenshot | ConsoleErrors | Click | Scroll => {
                unreachable!("browser readback is dispatched asynchronously")
            }
            #[cfg(target_os = "macos")]
            Annotate => {
                let id = self.target_browser(args)?;
                let enabled = args["enabled"].as_bool().ok_or("Missing enabled")?;
                self.set_browser_annotation(id, enabled, window)?;
                json!({"id":id,"status":if enabled {"selection_requested"}else{"cancelled"} })
            }
            Viewport => {
                let id = self.target_browser(args)?;
                self.set_browser_viewport(id, args["mode"] == "mobile", cx)?;
                json!({"id":id,"status":"applied","mode":args["mode"]})
            }
            External => {
                let id = self.target_browser(args)?;
                self.browser_external(id, cx)?;
                json!({"id":id,"status":"open_requested"})
            }
            Reload | Show | Close | Back | Forward | Navigate => {
                let id = number(args, "id")?
                    .or(self.files.tab.browser_id())
                    .ok_or("Specify a browser tab id")?;
                if !self.browser_ids().contains(&id) {
                    return Err("Unknown browser tab".into());
                }
                let status = match action {
                    Navigate => {
                        let u = work_viewmodel::conversation::markdown::safe_href(required(
                            args, "url",
                        )?)
                        .ok_or("Only HTTP(S) URLs are supported")?;
                        self.desktop_navigate(id, u, window, cx);
                        "navigation_requested"
                    }
                    Back | Forward => {
                        if !self.browser_history(id, action == Forward) {
                            return Err("No history entry in this direction".into());
                        }
                        "navigation_requested"
                    }
                    Reload => {
                        if !self.reload_browser_tab(id) {
                            return Err("Webpage is not loaded".into());
                        }
                        "reload_requested"
                    }
                    Close => {
                        self.close_browser_tab(id, window, cx);
                        "closed"
                    }
                    _ => {
                        self.reveal_inspector(window);
                        self.show_project_tab(Tab::Browser(id), cx);
                        "selected"
                    }
                };
                json!({"status":status,"id":id})
            }
            Resources | Search | Refresh | Install => {
                let kind = args["kind"].as_str().unwrap_or("extension");
                if action == Install && args.get("source").is_some() {
                    return self.desktop_local_install(
                        kind,
                        required(args, "name")?,
                        required(args, "source")?,
                        args["version"].as_str(),
                        window,
                        cx,
                    );
                }
                return self.desktop_resources(name, kind, args["name"].as_str(), window, cx);
            }
            ResourceChange => {
                return self.desktop_resource_change(
                    required(args, "operation")?,
                    required(args, "reference")?,
                    args["kind"].as_str().unwrap_or("extension"),
                    window,
                    cx,
                );
            }
            PluginEnabled => {
                return self.desktop_plugin_enabled(
                    required(args, "id")?,
                    args["enabled"]
                        .as_bool()
                        .ok_or("enabled must be true or false")?,
                    cx,
                );
            }
            InstallState => {
                json!({"pending":self.resource_install_in_progress()||self.plugin_install_pending(),"form_open":self.resource_catalog_form_open()||self.plugin_review_open()})
            }
            Providers | ProviderAdd | ProviderEdit => {
                return self.desktop_providers(name, args, window, cx);
            }
            NodeConnect => {
                self.open_connection_settings(window, cx);
                json!({"status":"form_requested"})
            }
            NodeRefresh => {
                self.refresh_local_sharing(None, cx);
                json!({"status":"refresh_requested"})
            }
            Updates => {
                crate::updates::Updates::check(false, cx);
                json!({"status":"check_requested"})
            }
            McpList | McpAdd | McpUpdate => return mcp_action(action, args),
        };
        cx.notify();
        Ok(result)
    }
}
fn mcp_action(action: Action, args: &Value) -> Reply {
    let path = mcp_config::config_path().map_err(|e| format!("MCP configuration: {e:?}"))?;
    let config = mcp_config::load(&path).map_err(|e| format!("MCP configuration: {e:?}"))?;
    let servers = config["mcpServers"]
        .as_object()
        .ok_or("Invalid MCP configuration")?;
    if action == Action::McpList {
        return Ok(
            json!({"servers":servers.iter().map(|(name,server)|json!({"name":name,"transport":if server.get("command").is_some(){"stdio"}else if mcp_config::http_url(server).is_some(){"http"}else{"other"}})).collect::<Vec<_>>()}),
        );
    }
    let name = required(args, "name")?;
    let url = required(args, "url")?;
    let original = match (action, servers.get(name)) {
        (Action::McpAdd, None) => None,
        (Action::McpAdd, Some(_)) => return Err("An MCP server already uses that name".into()),
        (Action::McpUpdate, Some(value)) if mcp_config::http_url(value).is_some() => Some(value),
        _ => return Err("No existing HTTP MCP server with that name".into()),
    };
    mcp_config::save(&path, name, url, original).map_err(|e| format!("MCP save: {e:?}"))?;
    Ok(json!({"status":"saved","name":name}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_actions_are_absent_from_discovery_and_rejected_before_dispatch() {
        let mut disabled = BTreeSet::from(["browser.click".to_owned()]);
        assert!(Action::resolve("browser.click", &disabled).is_err());
        assert!(
            Action::catalog(&disabled)
                .iter()
                .all(|entry| entry["action"] != "browser.click")
        );
        assert!(Action::resolve("browser.scroll", &disabled).is_ok());
        disabled.extend(Action::ALL.iter().map(|action| action.id().to_owned()));
        assert!(Action::catalog(&disabled).is_empty());
        assert!(
            Action::ALL
                .iter()
                .all(|action| Action::resolve(action.id(), &disabled).is_err())
        );
        disabled.clear();
        assert_eq!(Action::catalog(&disabled).len(), Action::ALL.len());
    }

    #[test]
    fn catalog_is_unique_and_matches_executable_argument_contracts() {
        let mut ids = std::collections::HashSet::new();
        for entry in Action::catalog(&BTreeSet::new()) {
            let id = entry["action"].as_str().unwrap();
            assert!(ids.insert(id.to_owned()));
            assert_eq!(
                Action::parse(id).unwrap().parameters(),
                entry["arguments"].as_str().unwrap()
            );
        }
        assert!(Action::McpAdd.validate(&json!({"name":"docs"})).is_err());
        assert!(
            Action::Install
                .validate(&json!({"name":"x","trust":true}))
                .is_err()
        );
        assert!(Action::Viewport.validate(&json!({"mode":"mobile"})).is_ok());
        assert!(Action::Viewport.validate(&json!({"mode":"wide"})).is_err());
        assert!(Action::Screenshot.validate(&json!({"id":0})).is_err());
        assert!(Action::ConsoleErrors.validate(&json!({"id":1})).is_ok());
        assert!(Action::ConsoleErrors.validate(&json!({"id":0})).is_err());
        assert!(Action::Click.validate(&json!({"x":0,"y":0})).is_ok());
        assert!(Action::Click.validate(&json!({"x":-1,"y":0})).is_err());
        assert!(
            Action::Click
                .validate(&json!({"x":0,"y":4294967296_u64}))
                .is_err()
        );
        assert!(Action::Scroll.validate(&json!({"dy":-240})).is_ok());
        assert!(Action::Scroll.validate(&json!({"dx":5})).is_err());
        assert!(Action::Reload.validate(&json!({})).is_ok());
        assert!(Action::Reload.validate(&json!({"id":"1"})).is_err());
        assert!(
            Action::File
                .validate(&json!({"path":"code.rs","line":0}))
                .is_err()
        );
    }
}
