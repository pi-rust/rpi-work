//! Native session operations for an approved local project panel. Raw RPC, paths,
//! conversation IDs and resource configuration are never accepted from a panel.
pub(crate) mod catalog;
pub(crate) mod control;
pub(crate) mod feed;
pub(crate) mod models;
pub(crate) mod persistent;
pub(crate) mod resources;
pub(crate) mod secrets;
pub(crate) mod tools;
pub(crate) mod workspaces;
use super::{
    Node, SessionSummary,
    plugin_project::verify_project,
    project_session::{self, Tools},
};
use futures_util::StreamExt;
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::Duration;
use tokio::{sync::mpsc, task::JoinHandle};
use work_client::WorkspaceClient;
use work_core::api::{HostResponse, SessionMutation, SessionPreferences, SessionWrite as Write};
use work_core::api::{NativeSessionResources, WireEvent};

#[derive(Deserialize)]
#[serde(
    tag = "capability",
    content = "arguments",
    deny_unknown_fields,
    rename_all_fields = "camelCase"
)]
pub(crate) enum Request {
    #[serde(skip)]
    Resource(resources::Op),
    #[serde(rename = "desktop.jobs.subscribe")]
    JobUpdates { id: String },
    #[serde(rename = "desktop.events.files")]
    Files { directory: String },
    #[serde(rename = "desktop.events.git")]
    Git {},
    #[serde(skip)]
    Model(models::Op),
    #[serde(rename = "desktop.secrets.request")]
    StoreSecret(secrets::Credential),
    #[serde(rename = "desktop.secrets.use")]
    UseSecret(secrets::Credential),
    #[serde(rename = "desktop.secrets.revoke")]
    RevokeSecret(secrets::Credential),
    #[serde(skip)]
    Persistent(persistent::Op),
    #[serde(skip)]
    Workspace(workspaces::Operation),
    #[serde(rename = "desktop.capabilities.get")]
    Capabilities { handle: Option<String> },
    #[serde(rename = "desktop.tools.list")]
    ListTools {
        handle: String,
        #[serde(skip)]
        names: Vec<String>,
    },
    #[serde(rename = "desktop.tools.call")]
    CallTool(tools::Call),
    #[serde(rename = "desktop.tools.status")]
    ToolStatus {
        #[serde(skip)]
        lookup: Option<(String, String)>,
        handle: String,
        call_id: Option<String>,
        request_id: Option<String>,
    },
    #[serde(rename = "desktop.tools.cancel")]
    CancelTool { handle: String, call_id: String },
    #[serde(rename = "desktop.sessions.list")]
    List {
        #[serde(default)]
        offset: usize,
    },
    #[serde(rename = "desktop.sessions.get")]
    Get { handle: String },
    #[serde(rename = "desktop.sessions.attach")]
    Attach { reference: String },
    #[serde(rename = "desktop.sessions.resume")]
    Resume { reference: String },
    #[serde(rename = "desktop.sessions.fork")]
    Fork { handle: String, title: String },
    #[serde(rename = "desktop.sessions.history")]
    History { handle: String, limit: u64 },
    #[serde(rename = "desktop.sessions.configure")]
    Configure {
        handle: String,
        model: project_session::Model,
    },
    #[serde(rename = "desktop.sessions.archive")]
    Archive { handle: String },
    #[serde(rename = "desktop.sessions.acquire")]
    Acquire { handle: String, seconds: u64 },
    #[serde(rename = "desktop.sessions.releaseControl")]
    ReleaseControl { handle: String },
    #[serde(rename = "desktop.sessions.create")]
    Create { tools: Policy },
    #[serde(rename = "desktop.sessions.open")]
    Open {},
    #[serde(rename = "desktop.sessions.release")]
    Release { handle: String },
    #[serde(rename = "desktop.sessions.observe")]
    Observe { handle: String },
    #[serde(rename = "desktop.sessions.resources")]
    Resources { handle: String },
    #[serde(rename = "desktop.sessions.send")]
    Send { handle: String, text: String },
    #[serde(rename = "desktop.sessions.steer")]
    Steer {
        handle: String,
        run_id: String,
        text: String,
    },
    #[serde(rename = "desktop.sessions.followUp")]
    FollowUp {
        handle: String,
        run_id: String,
        text: String,
    },
    #[serde(rename = "desktop.sessions.stop")]
    Stop { handle: String, run_id: String },
    #[serde(rename = "desktop.events.subscribe")]
    Subscribe { handle: String, after: Option<u64> },
    #[serde(rename = "desktop.events.compaction")]
    Compaction { handle: String, after: Option<u64> },
    #[serde(rename = "desktop.events.turns")]
    Turns { handle: String, after: Option<u64> },
    #[serde(rename = "desktop.events.assistant")]
    Assistant { handle: String, after: Option<u64> },
    #[serde(rename = "desktop.events.tools")]
    Tools { handle: String, after: Option<u64> },
    #[serde(rename = "desktop.events.unsubscribe")]
    Unsubscribe { subscription: String },
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Policy {
    None,
    Read,
    Edit,
    // Only the node may report this existing policy. Plugins cannot request it.
    #[serde(skip)]
    Develop,
}

impl Policy {
    fn tools(self) -> Tools {
        match self {
            Self::None => Tools::None,
            Self::Read => Tools::Read,
            Self::Edit => Tools::Edit,
            Self::Develop => Tools::Develop,
        }
    }
}

impl Request {
    pub(crate) fn parse(capability: &str, arguments: Value) -> Result<Self, String> {
        let invalid = "会话操作参数无效。";
        if !arguments.is_object() {
            return Err(invalid.into());
        }
        if capability != "desktop.jobs.subscribe"
            && [
                "desktop.config.",
                "desktop.jobs.",
                "desktop.state.",
                "desktop.checkpoints.",
            ]
            .iter()
            .any(|prefix| capability.starts_with(prefix))
        {
            return persistent::Op::parse(capability, arguments).map(Self::Persistent);
        }
        if capability.starts_with("desktop.resources.") {
            return resources::Op::parse(capability, arguments).map(Self::Resource);
        }
        if capability.starts_with("desktop.models.") {
            return models::Op::parse(capability, arguments).map(Self::Model);
        }
        if capability.starts_with("desktop.workspaces.") {
            return workspaces::Operation::parse(capability, arguments).map(Self::Workspace);
        }
        let request: Self =
            serde_json::from_value(json!({"capability": capability, "arguments": arguments}))
                .map_err(|_| invalid)?;
        match &request {
            Self::JobUpdates { id } if !tools::is_id(id) => return Err(invalid.into()),
            Self::StoreSecret(c) | Self::UseSecret(c) | Self::RevokeSecret(c) if !c.valid() => {
                return Err(invalid.into());
            }
            Self::List { offset } if *offset > 1_000_000 => return Err(invalid.into()),
            Self::Attach { reference } | Self::Resume { reference } if !tools::is_id(reference) => {
                return Err(invalid.into());
            }
            Self::Fork { title, .. }
                if title.trim().is_empty()
                    || title.len() > 120
                    || title.contains(char::is_control) =>
            {
                return Err(invalid.into());
            }
            Self::History { limit, .. } if !(1..=32).contains(limit) => return Err(invalid.into()),
            Self::Configure { model, .. } if !model.valid() => return Err(invalid.into()),
            Self::Acquire { seconds, .. } if !(1..=300).contains(seconds) => {
                return Err(invalid.into());
            }
            Self::CallTool(call)
                if uuid::Uuid::parse_str(&call.generation).is_err()
                    || call.schema_id.len() != 64
                    || !call.schema_id.bytes().all(|b| b.is_ascii_hexdigit())
                    || json!(call.arguments).to_string().len() > 8192 =>
            {
                return Err(invalid.into());
            }
            Self::ToolStatus {
                call_id,
                request_id,
                ..
            } if call_id.is_some() == request_id.is_some()
                || !call_id
                    .as_deref()
                    .or(request_id.as_deref())
                    .is_some_and(tools::is_id) =>
            {
                return Err(invalid.into());
            }
            Self::Send { text, .. } | Self::Steer { text, .. } | Self::FollowUp { text, .. }
                if text.trim().is_empty()
                    || text.len() > 4096
                    || text.trim_start().starts_with('/')
                    || text
                        .chars()
                        .any(|c| c.is_control() && !matches!(c, '\n' | '\t')) =>
            {
                return Err(invalid.into());
            }
            Self::Stop { run_id, .. }
            | Self::Steer { run_id, .. }
            | Self::FollowUp { run_id, .. }
                if !valid_id(run_id) =>
            {
                return Err(invalid.into());
            }
            Self::Compaction {
                after: Some(cursor),
                ..
            }
            | Self::Subscribe {
                after: Some(cursor),
                ..
            }
            | Self::Assistant {
                after: Some(cursor),
                ..
            }
            | Self::Turns {
                after: Some(cursor),
                ..
            }
            | Self::Tools {
                after: Some(cursor),
                ..
            } if *cursor > 9_007_199_254_740_991 => return Err(invalid.into()),
            _ => {}
        }
        Ok(request)
    }

    pub(crate) fn handle(&self) -> Option<&str> {
        match self {
            Self::Resource(op) => Some(op.handle()),
            Self::Capabilities { handle } => handle.as_deref(),
            Self::CallTool(call) => Some(&call.handle),
            Self::ListTools { handle, .. }
            | Self::CancelTool { handle, .. }
            | Self::ToolStatus { handle, .. }
            | Self::Get { handle }
            | Self::Fork { handle, .. }
            | Self::History { handle, .. }
            | Self::Configure { handle, .. }
            | Self::Archive { handle }
            | Self::Acquire { handle, .. }
            | Self::ReleaseControl { handle }
            | Self::Observe { handle }
            | Self::Resources { handle }
            | Self::Steer { handle, .. }
            | Self::FollowUp { handle, .. }
            | Self::Send { handle, .. }
            | Self::Stop { handle, .. }
            | Self::Assistant { handle, .. }
            | Self::Release { handle }
            | Self::Compaction { handle, .. }
            | Self::Turns { handle, .. }
            | Self::Tools { handle, .. }
            | Self::Subscribe { handle, .. } => Some(handle),
            _ => None,
        }
    }

    pub(crate) fn topic(&self) -> Option<Topic> {
        match self {
            Self::Subscribe { .. } => Some(Topic::Run),
            Self::Compaction { .. } => Some(Topic::Compaction),
            Self::Turns { .. } => Some(Topic::Turn),
            Self::Assistant { .. } => Some(Topic::Assistant),
            Self::Tools { .. } => Some(Topic::Tool),
            _ => None,
        }
    }

    pub(crate) fn review(&self, action: &str) -> Option<String> {
        Some(match self {
            Self::StoreSecret(c) => {
                c.review("选择仅含令牌的本机文件并存入系统凭据库。若已存在则替换。")
            }
            Self::UseSecret(c) => {
                c.review("使用系统凭据发送 HTTPS GET。仅向插件返回 HTTP 状态码。")
            }
            Self::RevokeSecret(c) => c.review("从系统凭据库删除此插件的指定令牌。"),
            Self::Resource(op) => return op.review(),
            Self::Model(op) => return op.review(),
            Self::Persistent(op) => return op.review(),
            Self::Workspace(op) => return op.review(),
            Self::CallTool(call) => format!(
                "执行本机会话工具 {action}，结果将返回插件。工具可能读写文件、联网或启动程序。请核对完整参数。\n\n{}",
                json!(call.arguments)
            ),
            Self::Assistant { after, .. } => match after {
                Some(cursor) => format!(
                    "向此面板提供从游标 {cursor} 开始的助手正文，包括仍可回放的历史片段。内容可能包含敏感信息。"
                ),
                None => "向此面板实时提供助手正文。内容可能包含敏感信息。".into(),
            },
            Self::List { .. } => "向插件提供本项目的会话标题、活动状态、归档和更新时间。".into(),
            Self::Attach { .. } => "关联此项目会话，保留原有工具和模型配置。".into(),
            Self::Resume { .. } => {
                "恢复归档或继续中断的会话。继续执行可能使用工具和产生模型费用。".into()
            }
            Self::Fork { title, .. } => {
                format!("从此会话创建分支并关联到面板。分支标题为 {title}。")
            }
            Self::History { limit, .. } => {
                format!("将最近 {limit} 条消息中的用户和助手正文交给插件，可能包含敏感信息。")
            }
            Self::Configure { model, .. } => format!(
                "将本会话的模型改为 {}，不更改全局默认值。",
                project_session::label(Some(model))
            ),
            Self::Archive { .. } => "归档此项目会话。".into(),
            Self::Acquire { seconds, .. } => format!(
                "授予该面板 {seconds} 秒的独占插件执行权。敏感操作仍需审批。手动发送、停止或切换会话会收回控制权。"
            ),
            Self::Create { tools } => format!("新建本机项目会话。{}", tools.tools().summary(None)),
            Self::Open {} => "允许此面板关联当前选中的项目会话。".into(),
            Self::Send { text, .. } => {
                format!("向此会话发送消息，模型可使用会话已启用的工具，可能产生费用。\n\n{text}")
            }
            Self::Steer { run_id, text, .. } => {
                format!("向运行 {run_id} 发送引导消息，可能改变当前任务并产生费用。\n\n{text}")
            }
            Self::FollowUp { run_id, text, .. } => {
                format!("在运行 {run_id} 中排队跟进消息，可能产生额外费用。\n\n{text}")
            }
            Self::Stop { run_id, .. } => format!("请求停止此会话的运行 {run_id}。"),
            _ => return None,
        })
    }
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.' | b':'))
}

#[derive(Clone)]
pub(crate) struct Target {
    pub ticket: Option<std::sync::Arc<control::NodeGrant>>,
    pub id: String,
    pub policy: Option<Policy>,
    pub workspace: Option<workspaces::Binding>,
}

pub(crate) enum Reply {
    Lease(control::NodeGrant),
    Feed(feed::Feed),
    Model(models::Stream),
    Catalog(Vec<catalog::Entry>, Option<usize>),
    Bound(Target),
    Tool(tools::Pending),
    ToolStatus(Option<Value>),
    Value(Value),
    Events {
        topic: Topic,
        after: u64,
        stream: work_client::EventStream,
    },
}

async fn summary(
    client: &WorkspaceClient,
    project: &str,
    id: &str,
) -> Result<SessionSummary, String> {
    let s = client.get_session(id).await.map_err(|_| "会话不可用。")?;
    if s.session_id != id
        || s.project_id.as_deref() != Some(project)
        || s.archived
        || s.pending_resume
    {
        return Err("会话已切换、归档或待恢复。".into());
    }
    Ok(s)
}

fn resource_names(state: &NativeSessionResources) -> Value {
    let mut truncated = false;
    let mut names = |key: &str| {
        let items = state.actual.as_ref()?.get(key)?.as_array()?;
        truncated |= items.len() > 64;
        let mut output = Vec::new();
        for item in items.iter().take(64) {
            if let Some(name) = item
                .as_str()
                .or_else(|| item["name"].as_str())
                .filter(|name| {
                    name.len() <= 128
                        && !name.contains(['/', '\\'])
                        && !name.contains(char::is_control)
                })
            {
                output.push(name);
            } else {
                truncated = true;
            }
        }
        Some(output)
    };
    json!({"readiness":state.readiness,"executable":state.executable,
        "tools":names("modelEffectiveTools"),"skills":names("loadedSkills"),"extensions":names("loadedExtensions"),"truncated":truncated})
}

async fn active_run(client: &WorkspaceClient, id: &str) -> Result<Option<String>, String> {
    let state = client
        .runtime_state(id)
        .await
        .map_err(|_| "无法核对当前运行。")?;
    let Some(active) = state.active_operation else {
        return Ok(None);
    };
    let run = active["runId"]
        .as_str()
        .filter(|id| valid_id(id) && active["lane"].as_str().is_none_or(|lane| lane == "main"));
    run.map(|id| Some(id.to_owned()))
        .ok_or_else(|| "无法确认主会话运行标识。".into())
}

async fn execute(
    client: &WorkspaceClient,
    project: &str,
    target: Option<Target>,
    request: Request,
    admit_write: impl Future<Output = Result<(), String>>,
) -> Result<Reply, String> {
    if let Request::List { offset } = request {
        return catalog::list(client, project, offset).await;
    }
    if let Request::Create { tools } = request {
        let policy = tools.tools();
        admit_write.await?;
        let id = client
            .create_restricted_session(project, policy.names().ok_or("工具范围不可用。")?)
            .await
            .map_err(|_| "未确认会话已创建，请先检查项目。")?;
        summary(client, project, &id).await?;
        project_session::configure(client, &id, None, policy).await?;
        return Ok(Reply::Bound(Target {
            ticket: None,
            id,
            policy: Some(tools),
            workspace: None,
        }));
    }
    if matches!(request, Request::Capabilities { handle: None }) {
        return Ok(Reply::Value(Value::Null));
    }
    let target = target.ok_or("缺少已授权的会话。")?;
    if matches!(request, Request::Resume { .. }) {
        return catalog::resume(client, project, target, admit_write).await;
    }
    let id = &target.id;
    let session = summary(client, project, id).await?;
    let steer = matches!(request, Request::Steer { .. });
    let value = match request {
        Request::Capabilities { .. } => {
            let access = client
                .session_access(id)
                .await
                .map_err(|_| "无法读取会话能力。")?;
            // Return only named SDK features. Raw commands, paths and node IDs stay private.
            json!({"send":access.supports_command("prompt"),
                "queue":access.supports_command("queue_prompt_if_current"),
                "stop":access.supports_command("stop_run_if_current")})
        }
        Request::ListTools { names, .. } => tools::list(client, project, &target, names).await?,
        Request::CallTool(call) => {
            if let Some(policy) = target.policy {
                project_session::configure(client, id, None, policy.tools()).await?;
            }
            return tools::start(client, project, target, call, admit_write)
                .await
                .map(Reply::Tool);
        }
        // Only the owning mount supplies the original generation and ID.
        // Recover after the project and session checks, never by replaying a call.
        Request::ToolStatus { lookup, .. } => {
            return Ok(Reply::ToolStatus(
                tools::recover(client, project, id, lookup).await,
            ));
        }
        Request::CancelTool { .. } => return Err("无效工具取消请求。".into()),
        Request::Open {} | Request::Attach { .. } => return catalog::bind(client, target).await,
        Request::Get { .. } => catalog::metadata(&session),
        Request::History { limit, .. } => {
            let page = client
                .snapshot_with_limit(id, limit)
                .await
                .map_err(|_| "读取历史失败。")?;
            if page.session_id != *id || page.pending_resume {
                return Err("会话已切换。".into());
            }
            let start = page
                .messages
                .len()
                .saturating_sub(usize::try_from(limit).map_err(|_| "无效条数。")?);
            catalog::history(
                &page.messages[start..],
                page.truncated || page.has_more || start > 0,
            )
        }
        Request::Fork { title, .. } => {
            if active_run(client, id).await?.is_some() {
                return Err("请等待会话空闲再创建分支。".into());
            }
            admit_write.await?;
            let branch: SessionMutation = target
                .write(client, project, Write::Fork { title })
                .await
                .map_err(|_| "未确认分支已创建，请先检查项目。")?;
            if branch.source_session_id.as_ref() != Some(id) || branch.session_id == *id {
                return Err("会话分支来源不匹配。".into());
            }
            summary(client, project, &branch.session_id).await?;
            if let Some(policy) = target.policy {
                project_session::configure(client, &branch.session_id, None, policy.tools())
                    .await?;
            }
            return Ok(Reply::Bound(Target {
                ticket: None,
                id: branch.session_id,
                policy: target.policy,
                workspace: target.workspace,
            }));
        }
        Request::Configure { model, .. } => {
            if active_run(client, id).await?.is_some() {
                return Err("请等待会话空闲再切换模型。".into());
            }
            let available = client.models(id).await.map_err(|_| "无法核对模型。")?;
            if !available
                .iter()
                .any(|m| m.id == model.id && m.provider == model.provider)
            {
                return Err("此会话不支持所选模型。".into());
            }
            admit_write.await?;
            target
                .write::<Value>(
                    client,
                    project,
                    Write::SetModel {
                        provider: model.provider.clone(),
                        model: model.id.clone(),
                    },
                )
                .await
                .map_err(|_| "模型设置状态未知，请先检查会话。")?;
            let state = client
                .runtime_state(id)
                .await
                .map_err(|_| "无法核对模型设置。")?;
            if state.model_id.as_ref() != Some(&model.id)
                || state.provider.as_ref() != Some(&model.provider)
            {
                return Err("模型设置未生效。".into());
            }
            json!({"model":model})
        }
        Request::Archive { .. } => {
            if active_run(client, id).await?.is_some() {
                return Err("请等待会话空闲再归档。".into());
            }
            admit_write.await?;
            let row: SessionPreferences = target
                .write(client, project, Write::Archive { archived: true })
                .await
                .map_err(|_| "归档状态未知，请核对会话。")?;
            if !row.archived || row.session_id != *id {
                return Err("未确认归档。".into());
            }
            json!({"archived":true})
        }
        Request::Acquire { seconds, .. } => {
            admit_write.await?;
            return Ok(Reply::Lease(
                target
                    .ticket
                    .as_ref()
                    .ok_or("缺少审批凭证。")?
                    .acquire(seconds)
                    .await?,
            ));
        }
        Request::JobUpdates { .. }
        | Request::Files { .. }
        | Request::Git {}
        | Request::StoreSecret(_)
        | Request::UseSecret(_)
        | Request::RevokeSecret(_)
        | Request::Model(_)
        | Request::Persistent(_)
        | Request::Workspace(_)
        | Request::List { .. }
        | Request::ReleaseControl { .. }
        | Request::Resume { .. } => {
            return Err("无效会话管理请求。".into());
        }
        Request::Observe { .. } => {
            let run_id = active_run(client, id).await?;
            json!({"activity":session.activity, "cursor":session.last_seq,"runId":run_id})
        }
        Request::Resource(op) => Box::pin(op.run(client, project, &target, admit_write)).await?,
        Request::Resources { .. } => {
            let state = client
                .native_session_resources(id)
                .await
                .map_err(|_| "无法读取会话资源。")?;
            resource_names(&state)
        }
        Request::Send { text, .. } => {
            if let Some(policy) = target.policy {
                project_session::configure(client, id, None, policy.tools()).await?;
            }
            if active_run(client, id).await?.is_some() {
                return Err("会话正在运行，未发送。".into());
            }
            admit_write.await?;
            let receipt: HostResponse<Value> = target
                .write(client, project, Write::Prompt { text })
                .await
                .map_err(|_| "发送状态未知，请先检查会话，勿重复发送。")?;
            if !receipt.success {
                return Err("节点拒绝了此消息。".into());
            }
            let data = receipt
                .data
                .ok_or("未收到发送回执，请先检查会话，勿重复发送。")?;
            if data["accepted"] != true || data["disposition"] == "queued" {
                return Err("未确认启动新运行，请先检查会话，勿重复发送。".into());
            }
            // An old runtime may omit runId. A later state read could already
            // identify a successor, so only use the original receipt.
            let run_id = data["runId"].as_str().filter(|id| valid_id(id));
            json!({"accepted":true,"runId":run_id})
        }
        Request::Steer { run_id, text, .. } | Request::FollowUp { run_id, text, .. } => {
            const QUEUE: &str = "queue_prompt_if_current";
            if !client
                .session_access(id)
                .await
                .map_err(|_| "无法核对排队能力。")?
                .supports_command(QUEUE)
            {
                return Err("当前运行时不支持按运行 ID 排队。".into());
            }
            if let Some(policy) = target.policy {
                project_session::configure(client, id, None, policy.tools()).await?;
            }
            let queue = if steer { "steer" } else { "followUp" };
            admit_write.await?;
            let receipt: HostResponse<Value> = target
                .write(
                    client,
                    project,
                    Write::Queue {
                        run_id: run_id.clone(),
                        text,
                        follow_up: !steer,
                    },
                )
                .await
                .map_err(|_| "排队状态未知，请先检查会话，勿重复发送。")?;
            if !receipt.success {
                return Err("运行已切换或当前阶段不接受排队消息。".into());
            }
            let data = receipt.data.unwrap_or_default();
            if data["accepted"] != true
                || data["disposition"] != "queued"
                || data["runId"] != run_id
                || data["queue"] != queue
                || !data["entryId"].as_str().is_some_and(valid_id)
            {
                return Err("排队回执无法核验，请先检查会话。".into());
            }
            json!({"queued":true,"runId":run_id,"entryId":data["entryId"],"queue":queue})
        }
        Request::Stop { run_id, .. } => {
            const STOP: &str = "stop_run_if_current";
            if !client
                .session_access(id)
                .await
                .map_err(|_| "无法核对停止能力。")?
                .supports_command(STOP)
            {
                return Err("当前运行时不支持按运行 ID 停止，请在会话中手动停止。".into());
            }
            admit_write.await?;
            let reply: Value = target
                .write(
                    client,
                    project,
                    Write::Stop {
                        run_id: run_id.clone(),
                    },
                )
                .await
                .map_err(|_| "停止请求未确认，请查看会话。")?;
            if reply["runId"] != run_id || reply["stopped"] != true {
                return Err("指定运行已结束、已切换或无法停止。".into());
            }
            json!({"requested":true,"runId":run_id})
        }
        Request::Compaction { after, .. }
        | Request::Subscribe { after, .. }
        | Request::Assistant { after, .. }
        | Request::Tools { after, .. }
        | Request::Turns { after, .. } => {
            let after = after.unwrap_or(session.last_seq);
            if after > session.last_seq {
                return Err("会话游标已失效，请重新读取状态。".into());
            }
            let stream = client
                .subscribe(id, after)
                .await
                .map_err(|_| "无法订阅会话，请重新读取状态。")?;
            return Ok(Reply::Events {
                topic: request.topic().ok_or("无效事件类型。")?,
                after,
                stream,
            });
        }
        Request::Release { .. } | Request::Create { .. } | Request::Unsubscribe { .. } => {
            return Err("无效会话请求。".into());
        }
    };
    Ok(Reply::Value(value))
}

#[derive(Clone, Copy)]
pub(crate) enum Topic {
    Compaction,
    Assistant,
    Run,
    Turn,
    Tool,
}

impl Topic {
    pub(crate) fn grant(self) -> &'static str {
        match self {
            Self::Compaction => "desktop.events.compaction",
            Self::Assistant => "desktop.events.assistant",
            Self::Run => "desktop.events.subscribe",
            Self::Turn => "desktop.events.turns",
            Self::Tool => "desktop.events.tools",
        }
    }

    fn project(self, event: &WireEvent) -> Option<Value> {
        if event.data.get("lane").is_some_and(|lane| lane != "main") {
            return None;
        }
        let run = event.data["runId"].as_str().filter(|id| valid_id(id));
        let cursor = event.seq.filter(|n| *n <= 9_007_199_254_740_991)?;
        let mut value = json!({"kind":event.event_type,"cursor":cursor,"runId":run});
        match (self, event.event_type.as_str()) {
            (Self::Compaction, "compaction_progress") => {
                value["active"] = json!(event.data["active"].as_bool()?);
            }
            (Self::Run, "agent_settled")
                if matches!(event.data["outcome"].as_str(), Some("error" | "failed")) =>
            {
                value["failed"] = json!(true);
            }
            (Self::Run, "agent_start" | "agent_end" | "agent_settled")
            | (Self::Turn, "turn_start") => (),
            (Self::Turn, "turn_end") => {
                value["pendingMessages"] = json!(
                    event.data["pendingMessages"]
                        .as_u64()
                        .and_then(|n| u32::try_from(n).ok())
                );
            }
            (Self::Assistant, "message_update") => {
                // The outer delta can mirror reasoning and tool JSON. Accept
                // only a text delta with matching nested and outer tags.
                let inner = &event.data["assistantMessageEvent"];
                if event.data["eventType"] != "text_delta" || inner["type"] != "text_delta" {
                    return None;
                }
                let text = inner["delta"].as_str()?;
                if event.data["delta"] != text {
                    return None;
                }
                let mut end = text.len().min(8192);
                while !text.is_char_boundary(end) {
                    end -= 1;
                }
                value["kind"] = json!("text_delta");
                value["text"] = json!(&text[..end]);
                value["truncated"] = json!(end < text.len());
                value["messageId"] =
                    json!(event.data["messageId"].as_str().filter(|id| valid_id(id)));
                value["contentIndex"] = json!(
                    event.data["contentIndex"]
                        .as_u64()
                        .and_then(|n| u32::try_from(n).ok())
                );
            }
            (Self::Tool, "tool_execution_start" | "tool_execution_end") => {
                value["name"] = json!(event.data["toolName"].as_str().filter(|id| valid_id(id))?);
                value["toolCallId"] =
                    json!(event.data["toolCallId"].as_str().filter(|id| valid_id(id)));
                if event.event_type == "tool_execution_end" {
                    value["isError"] = json!(event.data["isError"].as_bool());
                }
            }
            _ => return None,
        }
        Some(value)
    }
}

impl Node {
    pub(crate) fn panel_session<F: Future<Output = Result<(), String>> + Send + 'static>(
        &self,
        project: String,
        root: String,
        access: persistent::Access,
        target: Option<Target>,
        request: Request,
        admit_write: impl Fn() -> F + Send + 'static,
    ) -> JoinHandle<Result<Reply, String>> {
        let client = self.client.clone();
        self.runtime.spawn(async move {
            tokio::time::timeout(Duration::from_secs(90), async {
                verify_project(&client, &project, &root).await?;
                if let Request::Files { directory } = request {
                    return tokio::task::spawn_blocking(move || {
                        feed::Feed::files(&root, &directory).map(Reply::Feed)
                    })
                    .await
                    .map_err(|_| "文件监听中断。")?;
                }
                if let Request::JobUpdates { id } = request {
                    return Ok(Reply::Feed(feed::Feed::jobs(access, id)));
                }
                if let Request::Git {} = request {
                    return feed::Feed::git(&root).await.map(Reply::Feed);
                }
                if let Request::StoreSecret(c) | Request::UseSecret(c) | Request::RevokeSecret(c) =
                    request
                {
                    admit_write().await?;
                    return c.perform(access, admit_write).await.map(Reply::Value);
                }
                if let Request::Model(op) = request {
                    return op.run(client, access, admit_write()).await;
                }
                if let Request::Persistent(op) = request {
                    admit_write().await?;
                    return tokio::task::spawn_blocking(move || op.run(access).map(Reply::Value))
                        .await
                        .map_err(|_| "持久操作中断。")?;
                }
                if matches!(request, Request::Workspace(_))
                    || target.as_ref().is_some_and(|t| t.workspace.is_some())
                {
                    return workspaces::dispatch(
                        &client,
                        &project,
                        &root,
                        &access.digest,
                        target,
                        request,
                        admit_write,
                    )
                    .await;
                }
                execute(&client, &project, target, request, admit_write()).await
            })
            .await
            .map_err(|_| "会话操作超时，请先核对结果。")?
        })
    }

    pub(crate) fn panel_events(
        &self,
        topic: Topic,
        mut stream: work_client::EventStream,
        sender: mpsc::Sender<Value>,
    ) -> JoinHandle<()> {
        self.runtime.spawn(async move {
            while let Some(Ok(event)) = stream.next().await {
                if matches!(
                    event.event_type.as_str(),
                    "resync" | "resync_required" | "session_closed"
                ) {
                    break;
                }
                if let Some(value) = topic.project(&event)
                    && sender.send(value).await.is_err()
                {
                    return;
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_names_and_routing_come_only_from_the_panel() {
        let args = json!({"handle":"h", "generation":uuid::Uuid::new_v4().to_string(),
            "schemaId":"a".repeat(64),"arguments":{"path":"note.txt"}});
        let request = Request::parse("desktop.tools.call", args.clone()).unwrap();
        let review = request.review("read").unwrap();
        assert!(review.contains("read") && review.contains("note.txt"));
        for (key, value) in [
            ("name", json!("bash")),
            ("command", json!("stop")),
            ("callId", json!("other")),
            ("schemaId", json!("")),
            ("generation", json!("stale")),
            ("arguments", json!([])),
            ("arguments", json!({"x":"a".repeat(8192)})),
        ] {
            let mut altered = args.clone();
            altered[key] = value;
            assert!(
                Request::parse("desktop.tools.call", altered).is_err(),
                "{key}"
            );
        }
        assert!(
            Request::parse("desktop.tools.list", json!({"handle":"h","names":["bash"]})).is_err()
        );
        assert!(
            Request::parse(
                "desktop.tools.cancel",
                json!({"handle":"h","callId":"c","sessionId":"other"})
            )
            .is_err()
        );
    }

    #[test]
    fn tool_receipt_keys_are_strict_and_queries_have_one_selector() {
        let key = uuid::Uuid::new_v4().to_string();
        let mut args =
            json!({"handle":"h","generation":key,"schemaId":"a".repeat(64),"arguments":{}});
        for invalid in [
            Value::Null,
            json!(""),
            json!("other"),
            json!(uuid::Uuid::nil().to_string()),
        ] {
            args["requestId"] = invalid;
            assert!(Request::parse("desktop.tools.call", args.clone()).is_err());
        }
        args["requestId"] = json!(key);
        assert!(Request::parse("desktop.tools.call", args).is_ok());
        for selector in ["requestId", "callId"] {
            assert!(
                Request::parse("desktop.tools.status", json!({"handle":"h",(selector):key}))
                    .is_ok()
            );
        }
        for invalid in [
            json!({"handle":"h"}),
            json!({"handle":"h","callId":key,"requestId":key}),
            json!({"handle":"h","requestId":"not-a-key"}),
            json!({"handle":"h","requestId":key,"sessionId":"foreign"}),
            json!({"handle":"h","callId":key,"lookup":[key,key]}),
        ] {
            assert!(Request::parse("desktop.tools.status", invalid).is_err());
        }
    }

    #[test]
    fn bound_requests_reject_routing_overrides_and_unreviewed_input() {
        for (name, args) in [
            ("create", json!({"tools":"read"})),
            ("open", json!({})),
            ("observe", json!({"handle":"example"})),
            ("resources", json!({"handle":"example"})),
            ("send", json!({"handle":"example","text":"hello"})),
            ("steer", json!({"handle":"h","text":"go","runId":"run"})),
            (
                "followUp",
                json!({"handle":"h","text":"more","runId":"run"}),
            ),
            ("stop", json!({"handle":"example","runId":"run-1"})),
        ] {
            let cap = format!("desktop.sessions.{name}");
            let request = Request::parse(&cap, args.clone()).unwrap();
            assert_eq!(
                request.review("test").is_some(),
                matches!(
                    name,
                    "create" | "open" | "send" | "stop" | "steer" | "followUp"
                )
            );
            for field in [
                "sessionId",
                "projectId",
                "path",
                "node",
                "bypass",
                "command",
            ] {
                let mut extra = args.clone();
                extra[field] = json!("foreign");
                assert!(Request::parse(&cap, extra).is_err());
            }
        }
        for text in ["".into(), "  /run".into(), "x".repeat(4097), "x\0y".into()] {
            assert!(
                Request::parse("desktop.sessions.send", json!({"handle":"x","text":text})).is_err()
            );
        }
        assert!(Request::parse("desktop.sessions.create", json!({"tools":"develop"})).is_err());
        assert!(Request::parse("desktop.sessions.stop", json!({"handle":"x"})).is_err());
        assert!(
            Request::parse("desktop.events.subscribe", json!({"handle":"x","after":-1})).is_err()
        );
        assert!(Request::parse("desktop.events.unsubscribe", json!({"subscription":"s"})).is_ok());
    }

    #[test]
    fn management_requests_are_typed_and_never_choose_a_node_or_session() {
        assert!(Request::parse("desktop.sessions.create", json!({"tools":"develop"})).is_err());
        for (name, input) in [
            ("list", json!({})),
            ("get", json!({"handle":"h"})),
            (
                "attach",
                json!({"reference":uuid::Uuid::new_v4().to_string()}),
            ),
            (
                "resume",
                json!({"reference":uuid::Uuid::new_v4().to_string()}),
            ),
            ("fork", json!({"handle":"h","title":"branch"})),
            ("history", json!({"handle":"h","limit":4})),
            ("archive", json!({"handle":"h"})),
            ("acquire", json!({"handle":"h","seconds":20})),
            ("releaseControl", json!({"handle":"h"})),
            (
                "configure",
                json!({"handle":"h","model":{"provider":"local","id":"model"}}),
            ),
        ] {
            let action = format!("desktop.sessions.{name}");
            let request = Request::parse(&action, input.clone()).unwrap();
            assert_eq!(
                request.review(name).is_some(),
                !matches!(name, "get" | "releaseControl")
            );
            for field in ["sessionId", "nodeId", "path", "projectId", "tools", "force"] {
                let mut attempt = input.clone();
                attempt[field] = json!("other");
                assert!(Request::parse(&action, attempt).is_err());
            }
        }
        for (name, input) in [
            ("acquire", json!({"handle":"h","seconds":301})),
            ("history", json!({"handle":"h","limit":33})),
            ("attach", json!({"reference":"raw-id"})),
            ("fork", json!({"handle":"h","title":"\nunsafe"})),
        ] {
            assert!(Request::parse(&format!("desktop.sessions.{name}"), input).is_err());
        }
    }

    #[test]
    fn text_stream_is_opt_in_and_excludes_reasoning_tool_input_and_snapshots() {
        let request =
            Request::parse(Topic::Assistant.grant(), json!({"handle":"h","after":3})).unwrap();
        assert!(request.review("x").unwrap().contains("游标 3"));
        let mut event = WireEvent {
            id: None,
            seq: Some(4),
            event_type: "message_update".into(),
            data: json!({
            "lane":"main","messageId":"m","contentIndex":1,"eventType":"text_delta","delta":"ok",
            "assistantMessageEvent":{"type":"text_delta","delta":"ok","partial":"private"},"message":"private"}),
        };
        assert_eq!(
            Topic::Assistant.project(&event).unwrap(),
            json!({"kind":"text_delta","cursor":4,"runId":null,"text":"ok","messageId":"m","contentIndex":1,"truncated":false})
        );
        for topic in [Topic::Run, Topic::Turn, Topic::Tool] {
            assert!(topic.project(&event).is_none());
        }
        for tag in ["thinking_delta", "toolcall_delta"] {
            event.data["assistantMessageEvent"]["type"] = json!(tag);
            assert!(Topic::Assistant.project(&event).is_none());
        }
        event.data["assistantMessageEvent"]["type"] = json!("text_delta");
        event.data["delta"] = json!("草".repeat(3000));
        assert!(Topic::Assistant.project(&event).is_none());
        event.data["assistantMessageEvent"]["delta"] = event.data["delta"].clone();
        let frame = Topic::Assistant.project(&event).unwrap();
        assert_eq!(frame["truncated"], true);
        assert_eq!(frame["text"].as_str().unwrap().len(), 8190);
    }

    #[test]
    fn event_topics_are_separately_granted_and_never_forward_payloads() {
        let mut event = WireEvent {
            id: None,
            seq: Some(3),
            event_type: "tool_execution_end".into(),
            data: json!({"runId":"r","toolName":"read","toolCallId":"t","isError":true,
                "lane":"main","result":"private","args":{"path":"secret"},"message":"private","pendingMessages":2}),
        };
        for topic in [Topic::Run, Topic::Tool, Topic::Turn, Topic::Compaction] {
            let request = Request::parse(topic.grant(), json!({"handle":"h","after":0})).unwrap();
            assert_eq!(request.topic().unwrap().grant(), topic.grant());
            assert!(
                Request::parse(
                    topic.grant(),
                    json!({"handle":"h","after":9007199254740992_u64})
                )
                .is_err()
            );
        }
        assert!(Topic::Run.project(&event).is_none() && Topic::Turn.project(&event).is_none());
        assert_eq!(
            Topic::Tool.project(&event).unwrap(),
            json!({"kind":"tool_execution_end","cursor":3,"runId":"r","name":"read","toolCallId":"t","isError":true})
        );
        event.data["lane"] = json!("child");
        assert!(Topic::Tool.project(&event).is_none());
        event.event_type = "turn_end".into();
        assert!(Topic::Turn.project(&event).is_none());
        event.data["lane"] = json!("main");
        assert_eq!(
            Topic::Turn.project(&event).unwrap(),
            json!({"kind":"turn_end","cursor":3,"runId":"r","pendingMessages":2})
        );
        assert!(Topic::Run.project(&event).is_none() && Topic::Tool.project(&event).is_none());
        event.event_type = "compaction_progress".into();
        event.data["active"] = json!(true);
        assert_eq!(
            Topic::Compaction.project(&event).unwrap(),
            json!({"kind":"compaction_progress","cursor":3,"runId":"r","active":true})
        );
        event.data["lane"] = json!("child");
        assert!(Topic::Compaction.project(&event).is_none());
    }

    #[test]
    fn only_main_lifecycle_and_resource_names_cross_the_bridge() {
        let mut event = WireEvent {
            id: None,
            seq: Some(12),
            event_type: "agent_settled".into(),
            data: json!({"runId":"a","finalText":"private","lane":"main","arguments":{}}),
        };
        assert_eq!(
            Topic::Run.project(&event),
            Some(json!({"kind":"agent_settled","cursor":12,"runId":"a"}))
        );
        event.data["lane"] = json!("child");
        assert!(Topic::Run.project(&event).is_none());
        event.event_type = "tool_execution_start".into();
        event.data = Value::Null;
        assert!(Topic::Run.project(&event).is_none());
        let state=serde_json::from_value(json!({"readiness":"verified","operations":[],"actual":{
            "modelEffectiveTools":["read"],"registeredTools":["bash"],"loadedSkills":[{"name":"test","path":"private"}],"loadedExtensions":["/private/path"],"content":"private"
        }})).unwrap();
        assert_eq!(
            resource_names(&state),
            json!({"readiness":"verified","tools":["read"],"skills":["test"],"extensions":[],"executable":null,"truncated":true})
        );
    }

    #[test]
    #[ignore = "run via tests/e2e/project-sessions.py --panel with a loopback provider"]
    fn native_lifecycle() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().canonicalize().unwrap();
        let root = base.join("project");
        std::fs::create_dir(&root).unwrap();
        let rt = Node::runtime().unwrap();
        rt.block_on(async {
            let local = work_client::LocalWorkspace::with_session_dir(
                std::env::var_os("PROJECT_FIXTURE_RPI").unwrap().into(),
                base.join("node"),
                Some(base.join("history")),
            )
            .unwrap();
            let client = WorkspaceClient::Local(std::sync::Arc::new(local));
            let project = client
                .create_project("test", root.to_str(), false)
                .await
                .unwrap()
                .id;
            let Reply::Bound(target) = execute(
                &client,
                &project,
                None,
                Request::Create {
                    tools: Policy::Read,
                },
                std::future::ready(Ok(())),
            )
            .await
            .unwrap() else {
                panic!()
            };
            let call = |req| {
                execute(
                    &client,
                    &project,
                    Some(target.clone()),
                    req,
                    std::future::ready(Ok(())),
                )
            };
            assert!(
                execute(
                    &client,
                    "other",
                    Some(target.clone()),
                    Request::Open {},
                    std::future::ready(Ok(()))
                )
                .await
                .is_err()
            );
            let Reply::Catalog(rows, None) = execute(
                &client,
                &project,
                None,
                Request::List { offset: 0 },
                std::future::ready(Ok(())),
            )
            .await
            .unwrap() else {
                panic!()
            };
            let row = rows.iter().find(|row| row.target.id == target.id).unwrap();
            assert!(!row.metadata.to_string().contains(&target.id));
            let bind = |request| {
                execute(
                    &client,
                    &project,
                    Some(row.target.clone()),
                    request,
                    std::future::ready(Ok(())),
                )
            };
            let Reply::Bound(opened) = Box::pin(bind(Request::Open {})).await.unwrap() else {
                panic!()
            };
            assert!(matches!(opened.policy, Some(Policy::Read)));
            let Reply::Bound(attached) = Box::pin(bind(Request::Attach {
                reference: uuid::Uuid::new_v4().to_string(),
            }))
            .await
            .unwrap() else {
                panic!()
            };
            assert!(matches!(attached.policy, Some(Policy::Read)));
            let Reply::Value(meta) = call(Request::Get { handle: "h".into() }).await.unwrap()
            else {
                panic!()
            };
            assert_eq!(meta["archived"], false);
            let configure = |id: &str| Request::Configure {
                handle: "h".into(),
                model: project_session::Model {
                    provider: "fixture".into(),
                    id: id.into(),
                },
            };
            assert!(call(configure("unavailable")).await.is_err());
            for id in ["analyst", "fixture"] {
                let Reply::Value(updated) = call(configure(id)).await.unwrap() else {
                    panic!()
                };
                assert_eq!(updated["model"]["id"], id);
            }
            let lookup = || Request::ToolStatus {
                lookup: None,
                handle: "h".into(),
                call_id: Some(uuid::Uuid::new_v4().to_string()),
                request_id: None,
            };
            assert!(matches!(call(lookup()).await, Ok(Reply::ToolStatus(None))));
            assert!(
                execute(
                    &client,
                    "other",
                    Some(target.clone()),
                    lookup(),
                    std::future::ready(Ok(()))
                )
                .await
                .is_err()
            );
            let Reply::Value(resources) = call(Request::Resources { handle: "x".into() })
                .await
                .unwrap()
            else {
                panic!()
            };
            assert_eq!(resources["tools"], json!(["read"]));
            if let Ok(expected) = std::env::var("SESSION_TOOLS_EXPECTED") {
                let Reply::Value(catalog) = call(Request::ListTools {
                    handle: "h".into(),
                    names: vec!["read".into(), "bash".into()],
                })
                .await
                .unwrap() else {
                    panic!()
                };
                assert_eq!(catalog["supported"], expected == "1");
                if expected == "1" {
                    assert_eq!(catalog["tools"].as_array().unwrap().len(), 1);
                    let tool = &catalog["tools"][0];
                    assert_eq!(tool["name"], "read");
                    std::fs::write(root.join("note.txt"), "panel tool receipt").unwrap();
                    let request = || {
                        let mut req = Request::parse(
                            "desktop.tools.call",
                            json!({
                                "handle":"h","generation":catalog["generation"],
                                "schemaId":tool["schemaId"],"arguments":{"path":"note.txt"}
                            }),
                        )
                        .unwrap();
                        let Request::CallTool(input) = &mut req else {
                            panic!()
                        };
                        input.name = "read".into();
                        req
                    };
                    let denied = execute(
                        &client,
                        &project,
                        Some(target.clone()),
                        request(),
                        std::future::ready(Err("revoked".into())),
                    )
                    .await;
                    assert!(matches!(denied,Err(reason) if reason == "revoked"));
                    let Reply::Tool(pending) = call(request()).await.unwrap() else {
                        panic!()
                    };
                    let result = pending.result.await.unwrap();
                    if std::env::var("SESSION_RECEIPT_EXPECTED").as_deref() == Ok("1") {
                        let recovery = Request::ToolStatus {
                            handle: "h".into(),
                            call_id: Some(pending.id.clone()),
                            request_id: None,
                            lookup: Some((pending.id.clone(), pending.generation.clone())),
                        };
                        let Reply::ToolStatus(Some(recovered)) = call(recovery).await.unwrap()
                        else {
                            panic!("lost tool result")
                        };
                        assert_eq!(result, recovered);
                    }
                    assert_eq!(result["callId"], pending.id);
                    assert_eq!(result["isError"], false, "{result}");
                    assert!(
                        result["text"]
                            .as_str()
                            .unwrap()
                            .contains("panel tool receipt")
                    );
                }
            }
            let Reply::Events { mut stream, .. } = call(Request::Subscribe {
                handle: "x".into(),
                after: None,
            })
            .await
            .unwrap() else {
                panic!()
            };
            let Reply::Events {
                stream: mut turns,
                topic,
                ..
            } = call(Request::Turns {
                handle: "x".into(),
                after: None,
            })
            .await
            .unwrap()
            else {
                panic!()
            };
            let Reply::Events {
                stream: mut assistant,
                topic: assistant_topic,
                ..
            } = call(Request::Assistant {
                handle: "x".into(),
                after: None,
            })
            .await
            .unwrap()
            else {
                panic!()
            };
            // A revocation during asynchronous project and resource checks must
            // win before the write. The provider fixture counts actual requests.
            assert!(
                execute(
                    &client,
                    &project,
                    Some(target.clone()),
                    Request::Send {
                        handle: "x".into(),
                        text: "must not be sent".into()
                    },
                    std::future::ready(Err("revoked".into()))
                )
                .await
                .is_err()
            );
            let Reply::Value(receipt) = call(Request::Send {
                handle: "x".into(),
                text: "panel-test".into(),
            })
            .await
            .unwrap() else {
                panic!()
            };
            assert_eq!(receipt["accepted"], true);
            let run_id = tokio::time::timeout(Duration::from_secs(10), async {
                loop {
                    let Reply::Value(state) =
                        call(Request::Observe { handle: "x".into() }).await.unwrap()
                    else {
                        panic!()
                    };
                    if let Some(id) = state["runId"].as_str() {
                        break id.to_owned();
                    }
                    tokio::time::sleep(Duration::from_millis(40)).await;
                }
            })
            .await
            .unwrap();
            tokio::time::timeout(Duration::from_secs(5), async {
                while let Some(event) = turns.next().await {
                    if let Some(projected) = topic.project(&event.unwrap()) {
                        assert_eq!(projected["kind"], "turn_start");
                        return;
                    }
                }
                panic!("missing turn start")
            })
            .await
            .unwrap();
            tokio::time::timeout(Duration::from_secs(5), async {
                while let Some(event) = assistant.next().await {
                    if let Some(projected) = assistant_topic.project(&event.unwrap()) {
                        assert_eq!(projected["text"], "panel-answer".repeat(512));
                        return;
                    }
                }
                panic!("missing assistant text")
            })
            .await
            .unwrap();
            tokio::time::sleep(Duration::from_millis(250)).await;
            let stop = |run_id| Request::Stop {
                handle: "x".into(),
                run_id,
            };
            let supported = client
                .session_access(&target.id)
                .await
                .unwrap()
                .supports_command("stop_run_if_current");
            if let Ok(expected) = std::env::var("SESSION_RUN_ID_EXPECTED") {
                assert_eq!(supported, expected == "1");
            }
            let Reply::Value(features) = call(Request::Capabilities {
                handle: Some("h".into()),
            })
            .await
            .unwrap() else {
                panic!()
            };
            let queue = features["queue"].as_bool().unwrap();
            if let Ok(expected) = std::env::var("SESSION_QUEUE_EXPECTED") {
                assert_eq!(queue, expected == "1");
            }
            assert_eq!(
                features,
                json!({"send":true,"stop":supported,"queue":queue})
            );
            for kind in ["steer", "followUp"] {
                let submit = |run: &str| {
                    Request::parse(
                        &format!("desktop.sessions.{kind}"),
                        json!({"handle":"x","runId":run,"text":"fixture"}),
                    )
                    .unwrap()
                };
                assert!(call(submit("stale")).await.is_err());
                if queue {
                    let denied = execute(
                        &client,
                        &project,
                        Some(target.clone()),
                        submit(&run_id),
                        std::future::ready(Err("revoked".into())),
                    )
                    .await;
                    assert!(matches!(denied,Err(reason) if reason=="revoked"));
                    let Reply::Value(queued) = call(submit(&run_id)).await.unwrap() else {
                        panic!()
                    };
                    assert_eq!(queued["queue"], kind);
                    assert_eq!(queued["runId"], run_id);
                } else {
                    assert!(call(submit(&run_id)).await.is_err());
                }
            }
            assert!(call(stop("stale".into())).await.is_err());
            assert_eq!(
                active_run(&client, &target.id).await.unwrap().as_ref(),
                Some(&run_id)
            );
            if supported {
                assert_eq!(receipt["runId"], run_id);
                let denied = execute(
                    &client,
                    &project,
                    Some(target.clone()),
                    stop(run_id.clone()),
                    std::future::ready(Err("revoked".into())),
                )
                .await;
                assert!(matches!(denied,Err(reason) if reason == "revoked"));
                let Reply::Value(stopped) = call(stop(run_id.clone())).await.unwrap() else {
                    panic!()
                };
                assert_eq!(stopped, json!({"requested":true,"runId":run_id}));
            } else {
                assert!(receipt["runId"].is_null());
                assert!(call(stop(run_id.clone())).await.is_err());
                assert_eq!(
                    active_run(&client, &target.id).await.unwrap().as_ref(),
                    Some(&run_id)
                );
                // Fixture cleanup mirrors a user stopping the session manually.
                let _: Value = client
                    .command_data(&target.id, "stop_run", json!({}))
                    .await
                    .unwrap();
            }
            tokio::time::timeout(Duration::from_secs(10), async {
                while let Some(event) = stream.next().await {
                    if Topic::Run
                        .project(&event.unwrap())
                        .is_some_and(|e| e["kind"] == "agent_settled")
                    {
                        return;
                    }
                }
                panic!("missing settlement");
            })
            .await
            .unwrap();
            assert!(call(stop(run_id)).await.is_err());
            let Reply::Value(history) = call(Request::History {
                handle: "h".into(),
                limit: 10,
            })
            .await
            .unwrap() else {
                panic!()
            };
            assert!(
                history["messages"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|message| message["role"] == "user"
                        && message["text"].as_str().unwrap().contains("panel-test"))
            );
            let Reply::Bound(fork) = Box::pin(execute(
                &client,
                &project,
                Some(attached),
                Request::Fork {
                    handle: "h".into(),
                    title: "branch".into(),
                },
                std::future::ready(Ok(())),
            ))
            .await
            .unwrap() else {
                panic!()
            };
            assert_ne!(fork.id, target.id);
            assert!(matches!(fork.policy, Some(Policy::Read)));
            assert_eq!(
                summary(&client, &project, &fork.id)
                    .await
                    .unwrap()
                    .title
                    .as_deref(),
                Some("branch")
            );
            let archive = || Request::Archive { handle: "h".into() };
            assert!(
                execute(
                    &client,
                    &project,
                    Some(target.clone()),
                    archive(),
                    std::future::ready(Err("revoked".into()))
                )
                .await
                .is_err()
            );
            assert!(!client.get_session(&target.id).await.unwrap().archived);
            let Reply::Value(result) = call(archive()).await.unwrap() else {
                panic!()
            };
            assert_eq!(result["archived"], true);
            assert!(call(Request::Observe { handle: "x".into() }).await.is_err());
            assert!(call(lookup()).await.is_err());
            let resume = || Request::Resume {
                reference: uuid::Uuid::new_v4().to_string(),
            };
            assert!(
                execute(
                    &client,
                    "foreign",
                    Some(target.clone()),
                    resume(),
                    std::future::ready(Ok(()))
                )
                .await
                .is_err()
            );
            let Reply::Bound(restored) = Box::pin(bind(resume())).await.unwrap() else {
                panic!()
            };
            assert_eq!(restored.id, target.id);
            assert!(matches!(restored.policy, Some(Policy::Read)));
            workspaces::tests::live(&client, &project, &root).await;
            Box::pin(resources::live(&client, &project, &target)).await;
            assert!(!client.get_session(&target.id).await.unwrap().archived);
        });
    }
}
