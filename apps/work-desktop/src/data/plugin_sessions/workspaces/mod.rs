//! Git worktrees owned by a local project and archive digest. Paths are host-selected.
pub(super) mod git;
mod store;
#[cfg(test)]
pub(super) mod tests;
use super::{Policy, Reply, Request, Target, execute, verify_project};
use serde::Deserialize;
use serde_json::{Value, json};
use store::{Owner, Record};
use work_client::WorkspaceClient;

#[derive(Clone)]
pub(crate) struct Binding {
    id: String,
    pub(crate) project: String,
}

#[derive(Deserialize)]
#[serde(
    tag = "capability",
    content = "arguments",
    deny_unknown_fields,
    rename_all_fields = "camelCase"
)]
pub(crate) enum Operation {
    #[serde(rename = "desktop.workspaces.create")]
    Create { base: Option<String> },
    #[serde(rename = "desktop.workspaces.list")]
    List {},
    #[serde(rename = "desktop.workspaces.inspect")]
    Inspect { workspace: String },
    #[serde(rename = "desktop.workspaces.diff")]
    Diff {
        workspace: String,
        #[serde(default)]
        offset: usize,
    },
    #[serde(rename = "desktop.workspaces.apply")]
    Apply {
        workspace: String,
        expected_head: String,
        sha256: String,
    },
    #[serde(rename = "desktop.workspaces.merge")]
    Merge {
        workspace: String,
        expected_head: String,
        commit: String,
    },
    #[serde(rename = "desktop.workspaces.remove")]
    Remove { workspace: String },
    #[serde(rename = "desktop.workspaces.session")]
    Session { workspace: String, tools: Policy },
}

fn oid(value: &str) -> bool {
    matches!(value.len(), 40 | 64) && value.bytes().all(|b| b.is_ascii_hexdigit())
}
impl Operation {
    pub fn parse(capability: &str, args: Value) -> Result<Self, String> {
        let op: Self = serde_json::from_value(json!({"capability":capability,"arguments":args}))
            .map_err(|_| "工作树参数无效。")?;
        let valid = match &op {
            Self::Create { base } => base.as_deref().is_none_or(oid),
            Self::Merge {
                expected_head,
                commit,
                ..
            } => oid(expected_head) && oid(commit),
            Self::Apply {
                expected_head,
                sha256,
                ..
            } => oid(expected_head) && work_plugin_api::is_digest(sha256),
            _ => true,
        };
        if !valid || op.id().is_some_and(|id| !super::tools::is_id(id)) {
            return Err("工作树标识或版本无效。".into());
        }
        Ok(op)
    }
    fn id(&self) -> Option<&str> {
        match self {
            Self::Create { .. } | Self::List {} => None,
            Self::Inspect { workspace }
            | Self::Diff { workspace, .. }
            | Self::Apply { workspace, .. }
            | Self::Merge { workspace, .. }
            | Self::Remove { workspace }
            | Self::Session { workspace, .. } => Some(workspace),
        }
    }
    pub fn review(&self) -> Option<String> {
        Some(match self {
            Self::Create { base } => format!(
                "从 {} 在项目旁创建独立 Git 工作树。仅在信任该仓库及 Git 配置时允许。",
                base.as_deref().unwrap_or("HEAD")
            ),
            Self::Apply {
                workspace,
                expected_head,
                sha256,
            } => format!(
                "将工作树 {workspace} 的差异应用到本项目，保留为未提交修改。\n项目提交 {expected_head}\n差异 SHA-256 {sha256}"
            ),
            Self::Merge {
                workspace,
                expected_head,
                commit,
            } => format!("将工作树 {workspace} 从 {expected_head} 快进合并到 {commit}。"),
            Self::Remove { workspace } => format!("移除干净的工作树 {workspace}，保留分支和提交。"),
            Self::Session { workspace, tools } => format!(
                "在工作树 {workspace} 注册本机项目并创建受限会话。{}",
                tools.tools().summary(None)
            ),
            Self::Diff { workspace, .. } => {
                format!("向插件提供工作树 {workspace} 相对基准提交的差异，可能包含敏感信息。")
            }
            _ => return None,
        })
    }
}

impl Owner {
    async fn create(
        &self,
        base: Option<String>,
        admit: impl Future<Output = Result<(), String>>,
    ) -> Result<Value, String> {
        if self.ids()?.len() >= 16 {
            return Err("工作树已达 16 个上限。".into());
        }
        let base = match base {
            Some(base) => base,
            None => git::head(&self.root).await?,
        };
        if !oid(&base)
            || git::text(
                &self.root,
                &["rev-parse", "--verify", &format!("{base}^{{commit}}")],
            )
            .await?
                != base
        {
            return Err("无效基准提交。".into());
        }
        let id = uuid::Uuid::new_v4().to_string();
        let path = self.path(&id)?;
        if path.symlink_metadata().is_ok() {
            return Err("目标路径已存在。".into());
        }
        let path = git::sibling(&path)?;
        let branch = format!("workrpi/{id}");
        admit.await?;
        self.save(
            &id,
            &Record {
                base: base.clone(),
                project: None,
            },
        )?;
        git::text(
            &self.root,
            &[
                "worktree", "add", "--quiet", "-b", &branch, "--", &path, &base,
            ],
        )
        .await?;
        self.verify(&id).await?;
        Ok(json!({"workspace":id,"base":base,"branch":branch}))
    }

    async fn deliver(
        &self,
        op: Operation,
        admit: impl Future<Output = Result<(), String>>,
    ) -> Result<Value, String> {
        let id = op.id().ok_or("缺少工作树标识。")?;
        let (record, path) = self.verify(id).await?;
        let source = git::head(&path).await?;
        let target = git::head(&self.root).await?;
        let conflict = "项目或工作树已变化，请重新检查差异。";
        match &op {
            Operation::Inspect { .. } => Ok(
                json!({"base":record.base,"head":source,"projectHead":target,"clean":git::clean(&path).await?,"bound":record.project.is_some(),"canFastForward":git::text(&self.root,&["merge-base","--is-ancestor",&target,&source]).await.is_ok()}),
            ),
            Operation::Diff { offset, .. } => {
                let (hash, patch) = git::patch(&path, &record.base).await?;
                if !patch.is_char_boundary(*offset) {
                    return Err("差异偏移无效。".into());
                }
                let end = patch.floor_char_boundary((offset + 8192).min(patch.len()));
                Ok(
                    json!({"content":&patch[*offset..end],"nextOffset":(end<patch.len()).then_some(end),"sha256":hash,"projectHead":target}),
                )
            }
            Operation::Apply {
                expected_head,
                sha256,
                ..
            } => {
                let (hash, patch) = git::patch(&path, &record.base).await?;
                if patch.is_empty()
                    || hash != *sha256
                    || target != *expected_head
                    || !git::clean(&self.root).await?
                {
                    return Err(conflict.into());
                }
                git::run(
                    &self.root,
                    &["apply", "--check", "--index", "-"],
                    Some(patch.as_bytes()),
                    None,
                )
                .await
                .map_err(|_| "差异与当前项目冲突。")?;
                if git::head(&self.root).await? != target || !git::clean(&self.root).await? {
                    return Err(conflict.into());
                }
                admit.await?;
                git::run(&self.root, &["apply", "-"], Some(patch.as_bytes()), None).await?;
                Ok(json!({"applied":true,"sha256":hash}))
            }
            Operation::Merge {
                expected_head,
                commit,
                ..
            } => {
                if target != *expected_head
                    || source != *commit
                    || !git::clean(&path).await?
                    || !git::clean(&self.root).await?
                {
                    return Err(conflict.into());
                }
                git::text(
                    &self.root,
                    &["merge-base", "--is-ancestor", &target, &source],
                )
                .await
                .map_err(|_| "分支已分叉，请手动解决合并冲突。")?;
                if git::head(&self.root).await? != target || git::head(&path).await? != source {
                    return Err(conflict.into());
                }
                admit.await?;
                git::text(
                    &self.root,
                    &[
                        "merge",
                        "--ff-only",
                        "--no-edit",
                        "--no-overwrite-ignore",
                        &source,
                    ],
                )
                .await?;
                if git::head(&self.root).await? != source {
                    return Err(conflict.into());
                }
                Ok(json!({"merged":true,"head":source}))
            }
            _ => Err("无效工作树操作。".into()),
        }
    }
}
impl Owner {
    async fn remove(
        &self,
        client: &WorkspaceClient,
        id: &str,
        admit: impl Future<Output = Result<(), String>>,
    ) -> Result<Value, String> {
        let record = self.record(id)?;
        let path = self.path(id)?;
        let path_str = store::project_path(&path)?;
        let projects = client
            .projects()
            .await
            .map_err(|_| "无法核验工作树项目。")?;
        if let Some(project) = projects.iter().find(|p| p.path == path_str)
            && (record.project.as_ref() != Some(&project.id)
                || client
                    .sessions()
                    .await
                    .map_err(|_| "无法核验工作树会话。")?
                    .iter()
                    .any(|s| s.project_id.as_ref() == Some(&project.id) && !s.archived))
        {
            return Err("请先归档工作树会话或移除关联项目。".into());
        }
        if path.try_exists().map_err(|_| "无法确认工作树目录。")? {
            self.verify(id).await?;
            if !git::clean(&path).await?
                || !git::run(
                    &path,
                    &[
                        "ls-files",
                        "--others",
                        "--ignored",
                        "--exclude-standard",
                        "-z",
                    ],
                    None,
                    None,
                )
                .await?
                .is_empty()
            {
                return Err("工作树含有未提交、未跟踪或忽略文件，未移除。".into());
            }
            admit.await?;
            git::text(
                &self.root,
                &["worktree", "remove", "--", &git::sibling(&path)?],
            )
            .await?;
        } else {
            admit.await?;
        }
        self.forget(id)?;
        Ok(json!({"removed":true,"branch":format!("workrpi/{id}")}))
    }

    async fn session<F: Future<Output = Result<(), String>>>(
        &self,
        client: &WorkspaceClient,
        id: String,
        tools: Policy,
        admit: impl Fn() -> F,
    ) -> Result<Reply, String> {
        let (mut record, path) = self.verify(&id).await?;
        let root = store::project_path(&path)?;
        let project = if let Some(project) = record.project.as_ref() {
            project.clone()
        } else {
            if client
                .projects()
                .await
                .map_err(|_| "无法检查项目。")?
                .iter()
                .any(|p| p.path == root)
            {
                return Err("工作树已由其他项目使用。".into());
            }
            admit().await?;
            let result = client
                .create_project(&format!("Workspace {}", &id[..8]), path.to_str(), false)
                .await
                .map_err(|_| "工作树项目注册失败。")?;
            if result.path != root {
                return Err("工作树路径不匹配。".into());
            }
            record.project = Some(result.id.clone());
            self.save(&id, &record)?;
            result.id
        };
        verify_project(client, &project, root).await?;
        let Reply::Bound(mut target) =
            execute(client, &project, None, Request::Create { tools }, admit()).await?
        else {
            return Err("缺少新会话。".into());
        };
        target.workspace = Some(Binding { id, project });
        Ok(Reply::Bound(target))
    }
}

pub(super) async fn dispatch<F: Future<Output = Result<(), String>>>(
    client: &WorkspaceClient,
    project: &str,
    root: &str,
    digest: &str,
    target: Option<Target>,
    request: Request,
    admit: impl Fn() -> F,
) -> Result<Reply, String> {
    let config = work_client::native_config_directory().ok_or("缺少工作树配置目录。")?;
    let owner = Owner::open(&config, root, project, digest).await?;
    if let Request::Workspace(op) = request {
        let result = match op {
            Operation::Create { base } => owner.create(base, admit()).await?,
            Operation::List {} => {
                let mut rows = Vec::new();
                for id in owner.ids()? {
                    let path = owner.path(&id)?;
                    rows.push(json!({"workspace":id,"present":path.is_dir()}));
                }
                json!({"workspaces":rows})
            }
            Operation::Remove { workspace } => owner.remove(client, &workspace, admit()).await?,
            Operation::Session { workspace, tools } => {
                return owner.session(client, workspace, tools, admit).await;
            }
            _ => owner.deliver(op, admit()).await?,
        };
        return Ok(Reply::Value(result));
    }
    let binding = target
        .as_ref()
        .and_then(|t| t.workspace.clone())
        .ok_or("缺少工作树绑定。")?;
    let path = owner.bound(&binding).await?;
    verify_project(client, &binding.project, &path).await?;
    execute(client, &binding.project, target, request, admit()).await
}
