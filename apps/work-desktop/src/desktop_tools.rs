//! Dispatch the embedded extension through the owning workbench and its normal UI actions.
use super::{Shell, mcp_config, project_files::Tab, tool_files, workbench_search as search};
use desktop_tools_protocol::{DIRECTORY, Reply, Request};
use gpui::{Context, Div, Window, div, prelude::*};
use notify::{EventKind, RecursiveMode, Watcher as _};
use serde_json::{Value, json};
use std::path::Path;
use work_host::setup::DesktopSetup;

macro_rules! actions {
    ($( $case:ident => ($name:literal, $args:literal, $help:literal) ),+ $(,)?) => {
        #[derive(Clone, Copy, PartialEq)]
        enum Action { $($case),+ }
        impl Action {
            fn parse(id: &str) -> Option<Self> {
                match id { $( $name => Some(Self::$case), )+ _ => None }
            }
            fn parameters(self) -> &'static str {
                match self { $( Self::$case => $args, )+ }
            }
            fn catalog() -> Vec<Value> {
                vec![$(json!({"action": $name, "arguments": $args, "description": $help})),+]
            }
        }
    }
}
actions! {
    Capabilities => ("capabilities", "", "列出动作、设置分类和当前可用的工作台命令"),
    ReadPrefs => ("preferences.get", "", "读取可修改的桌面偏好"),
    WritePrefs => ("preferences.update", "changes", "批量保存外观、工具活动、通知、审阅及更新偏好，字段见 preferences.get"),
    State => ("workspace.state", "", "获取当前项目、会话和右栏标签"),
    Commands => ("commands.run", "id", "执行 capabilities 返回的工作台命令"),
    Settings => ("settings.open", "section", "打开指定设置分类"),
    CloseSettings => ("settings.close", "", "关闭设置"),
    Projects => ("projects.list", "", "列出本节点的项目"),
    AddProject => ("projects.add", "", "打开添加项目表单"),
    ProjectRename => ("projects.rename", "", "打开当前项目的重命名表单"),
    SessionPin => ("sessions.pin", "pinned", "固定或取消固定当前会话"),
    Sessions => ("sessions.list", "", "列出当前项目的会话"),
    SessionOpen => ("sessions.open", "id", "切换到同项目的指定会话"),
    SessionStatus => ("sessions.status", "", "打开当前会话状态"),
    SessionRename => ("sessions.rename", "", "打开当前会话重命名表单"),
    Fork => ("sessions.fork", "", "从当前会话创建分支会话"),
    Usage => ("sessions.usage", "", "刷新并打开会话用量与上下文"),
    FileTabs => ("files.tabs", "", "列出当前项目已打开的源码标签"),
    FileSave => ("files.save", "", "保存活动源码标签的修改"),
    FileClose => ("files.close", "", "关闭活动源码标签，沿用未保存修改确认"),
    File => ("files.open", "path, line?", "在右栏打开项目文件，可定位行号"),
    Changes => ("changes.open", "", "在右栏查看工作树变更"),
    Git => ("git.open", "", "打开 Git 面板"),
    Review => ("review.run", "", "按桌面当前审阅设置发起工作树审阅"),
    Browser => ("browser.open", "url?", "在右栏新建网页标签"),
    Tabs => ("browser.list", "", "列出网页标签及当前标签"),
    Navigate => ("browser.navigate", "url, id?", "在现有标签里导航到 HTTP(S) 地址"),
    Back => ("browser.back", "id?", "返回上一页"),
    Forward => ("browser.forward", "id?", "前进到下一页"),
    Show => ("browser.select", "id", "显示指定网页标签"),
    Reload => ("browser.reload", "id?", "刷新指定或当前嵌入的网页"),
    Close => ("browser.close", "id?", "关闭指定或当前网页"),
    Resources => ("resources.list", "kind?", "列出已安装的 extension、package、skill 或 plugin"),
    Search => ("resources.search", "kind?, name?", "查询官方目录中的资源"),
    Refresh => ("resources.refresh", "kind?", "刷新资源目录"),
    Install => ("resources.install", "name, kind?, source?, version?", "打开官方资源安装预览，或按本机路径预填安装表单"),
    ResourceChange => ("resources.change", "operation, reference, kind?", "为已安装资源打开 update、reinstall、copy 或 remove 确认页；reference 来自 resources.list"),
    PluginEnabled => ("plugins.set_enabled", "id, enabled", "启用或停用已安装桌面插件"),
    InstallState => ("resources.status", "", "查看安装操作是否仍在执行、等待确认或已结束"),
    Providers => ("providers.list", "", "列出服务商及模型 ID"),
    ProviderAdd => ("providers.add", "definition?", "打开供应商添加向导，可预填 {id,name,api,baseUrl,models}，凭据在桌面输入"),
    ProviderEdit => ("providers.edit", "id", "打开指定模型供应商的管理表单"),
    NodeConnect => ("nodes.connect", "", "打开连接节点表单"),
    NodeRefresh => ("nodes.refresh", "", "刷新本机协同状态"),
    Updates => ("updates.check", "", "检查桌面应用更新"),
    McpList => ("mcp.list", "", "列出本机 MCP 服务器名称及传输类型"),
    McpAdd => ("mcp.add", "name, url", "新增本机 HTTP MCP 服务器配置"),
    McpUpdate => ("mcp.update", "name, url", "更新已有 HTTP MCP 服务器并保留其他配置"),
}
impl Action {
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
    pub(super) fn desktop_tools_directory(&self) -> Div {
        let palette = self.palette;
        let mut list = div().flex().flex_col().gap_1().pl_2();
        for action in Action::catalog() {
            list = list.child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(self.text(
                        action["action"].as_str().unwrap_or_default().to_owned(),
                        12.0,
                        palette.text,
                    ))
                    .child(
                        self.text(
                            action["description"]
                                .as_str()
                                .unwrap_or_default()
                                .to_owned(),
                            12.0,
                            palette.muted,
                        ),
                    ),
            );
        }
        list
    }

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
                            if let Err(error) = desktop_tools_protocol::serve(&root, |request| {
                                shell.handle_desktop_request(request, window, cx)
                            }) {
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
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Reply {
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
        self.desktop_action(session, &request.action, &request.arguments, window, cx)
    }
    fn desktop_action(
        &mut self,
        session: usize,
        name: &str,
        args: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Reply {
        use Action::*;
        let action = Action::parse(name)
            .ok_or("Unknown action. Call capabilities for the available actions.")?;
        action.validate(args)?;
        let project = self
            .project
            .and_then(|i| self.snapshot.projects.get(i))
            .filter(|p| !p.removed);
        let result = match action {
            Capabilities => {
                json!({"actions":Action::catalog(),"commands":search::COMMANDS.iter().map(|c|json!({"id":c.id,"name":c.label.0,"available":c.available(self,window)})).collect::<Vec<_>>(),"settings":Self::desktop_settings_sections()})
            }
            State => {
                let tab = match self.files.tab {
                    Tab::Files => "files",
                    Tab::Changes => "changes",
                    Tab::Git => "git",
                    Tab::Browser(_) => "browser",
                    Tab::Attachment => "attachment",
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
    fn catalog_is_unique_and_matches_executable_argument_contracts() {
        let mut ids = std::collections::HashSet::new();
        for entry in Action::catalog() {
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
        assert!(Action::Reload.validate(&json!({})).is_ok());
        assert!(Action::Reload.validate(&json!({"id":"1"})).is_err());
        assert!(
            Action::File
                .validate(&json!({"path":"code.rs","line":0}))
                .is_err()
        );
    }
}
