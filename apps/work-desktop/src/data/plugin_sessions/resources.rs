//! Resolve exact catalog entries, never plugin-provided host paths or resource profiles.
use super::{Target, active_run, summary};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use work_client::WorkspaceClient;
use work_core::api::{
    NativeApply, NativeCatalog, NativeKind, NativeOperationStatus, NativeReadiness, NativeResource,
    NativeScope, NativeSelection, NativeSessionResources,
};

#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Item {
    kind: NativeKind,
    scope: NativeScope,
    name: String,
    version: String,
    sha256: String,
}
impl Item {
    fn from(resource: &NativeResource) -> Option<Self> {
        if !resource.is_selectable() {
            return None;
        }
        let item = Self {
            kind: resource.kind,
            scope: resource.scope,
            name: resource.name.clone(),
            version: resource.facts["version"].as_str()?.into(),
            sha256: resource.facts["recordedDigest"].as_str()?.into(),
        };
        item.valid().then_some(item)
    }
    fn valid(&self) -> bool {
        !self.name.is_empty()
            && self.name.len() <= 128
            && !self.name.contains(['/', '\\'])
            && !self.name.contains(char::is_control)
            && self.version.len() <= 128
            && self.version.parse::<semver::Version>().is_ok()
            && work_plugin_api::is_digest(&self.sha256)
    }
}
#[derive(Deserialize)]
#[serde(
    tag = "capability",
    content = "arguments",
    deny_unknown_fields,
    rename_all_fields = "camelCase"
)]
pub(crate) enum Op {
    #[serde(rename = "desktop.resources.list")]
    List { handle: String },
    #[serde(rename = "desktop.resources.resolve")]
    Resolve {
        handle: String,
        dependencies: Vec<work_plugin_api::Dependency>,
    },
    #[serde(rename = "desktop.resources.apply")]
    Apply {
        handle: String,
        expected_revision: u64,
        resources: Vec<Item>,
    },
}
impl Op {
    pub fn parse(capability: &str, args: Value) -> Result<Self, String> {
        let op: Self = serde_json::from_value(json!({"capability":capability,"arguments":args}))
            .map_err(|_| "资源参数无效。")?;
        let valid = match &op {
            Self::List { .. } => true,
            Self::Resolve { dependencies, .. } => {
                (1..=16).contains(&dependencies.len())
                    && dependencies.iter().all(|d| {
                        d.name.len() <= 128
                            && d.version.len() <= 128
                            && d.version.parse::<semver::VersionReq>().is_ok()
                            && d.sha256.as_deref().is_none_or(work_plugin_api::is_digest)
                    })
            }
            Self::Apply { resources, .. } => {
                resources.len() <= 16
                    && resources.iter().all(Item::valid)
                    && resources
                        .iter()
                        .filter(|r| r.kind == NativeKind::Package)
                        .count()
                        == 1
            }
        };
        if !valid {
            return Err("资源版本或摘要无效，请指定一个主包。".into());
        }
        Ok(op)
    }
    pub fn handle(&self) -> &str {
        match self {
            Self::List { handle } | Self::Resolve { handle, .. } | Self::Apply { handle, .. } => {
                handle
            }
        }
    }
    pub fn review(&self) -> Option<String> {
        if let Self::Apply {
            resources,
            expected_revision,
            ..
        } = self
        {
            return Some(format!(
                "替换本会话的主包、技能和扩展，预期配置版本 {expected_revision}。保留工具策略和补充指令。更换主包会取消旧包指令。原生扩展拥有进程权限。\n\n{}",
                json!(resources)
            ));
        }
        None
    }
    pub(super) async fn run(
        self,
        client: &WorkspaceClient,
        project: &str,
        target: &Target,
        admit: impl Future<Output = Result<(), String>>,
    ) -> Result<Value, String> {
        let state = client
            .native_session_resources(&target.id)
            .await
            .map_err(|_| "无法读取资源配置。")?;
        let catalog = client
            .native_catalog(project)
            .await
            .map_err(|_| "无法核对资源目录。")?;
        match self {
            Self::List { .. } => {
                let mut entries = Vec::new();
                let mut size = 0;
                let mut truncated = false;
                let selected = state.configuration.as_ref().map(|c| &c.desired);
                for row in &catalog.resources {
                    let Some(item) = Item::from(row) else {
                        continue;
                    };
                    let active = selected.is_some_and(|d| {
                        d.main_package
                            .iter()
                            .chain(&d.skills)
                            .chain(&d.extensions)
                            .any(|r| r.reference.as_ref() == Some(&row.reference))
                    });
                    let entry = json!({"resource":item,"active":active});
                    size += entry.to_string().len() + 1;
                    if entries.len() >= 128 || size > 48 * 1024 {
                        truncated = true;
                        break;
                    }
                    entries.push(entry);
                }
                Ok(
                    json!({"resources":entries,"truncated":truncated,"revision":state.configuration.map(|c|c.revision),"readiness":state.readiness}),
                )
            }
            Self::Resolve { dependencies, .. } => {
                let rows = dependencies
                    .iter()
                    .map(|d| resolve(&catalog, d))
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(json!({"resources":rows}))
            }
            Self::Apply {
                expected_revision,
                resources,
                ..
            } => {
                if target.policy.is_some()
                    || state
                        .configuration
                        .as_ref()
                        .is_none_or(|c| c.desired.main_package.is_none())
                    || active_run(client, &target.id).await?.is_some()
                {
                    return Err("受限或运行中的会话不能切换资源。".into());
                }
                let selection = selection(&catalog, &state, expected_revision, &resources)?;
                let operation_id = uuid::Uuid::new_v4().to_string();
                let request = NativeApply {
                    operation_id: operation_id.clone(),
                    expected_revision,
                    target: selection,
                    supersedes_operation_id: None,
                };
                summary(client, project, &target.id).await?;
                admit.await?;
                let op: work_core::api::NativeOperation = target
                    .write(
                        client,
                        project,
                        work_core::api::SessionWrite::Resources { request },
                    )
                    .await
                    .map_err(|_| "资源变更结果未知，请先检查配置。")?;
                let after = client
                    .native_session_resources(&target.id)
                    .await
                    .map_err(|_| "资源已提交，请检查配置。")?;
                let revision = after.configuration.as_ref().map(|c| c.revision);
                if op.operation_id != operation_id
                    || op.status != NativeOperationStatus::Applied
                    || op.result_revision != revision
                    || expected_revision.checked_add(1) != revision
                    || after.readiness != NativeReadiness::Verified
                    || after.executable != Some(true)
                {
                    return Err("无法核实资源已生效，请检查会话资源。".into());
                }
                Ok(json!({"revision":revision,"applied":true}))
            }
        }
    }
}
fn resolve(catalog: &NativeCatalog, d: &work_plugin_api::Dependency) -> Result<Item, String> {
    let req = d
        .version
        .parse::<semver::VersionReq>()
        .map_err(|_| "依赖版本无效。")?;
    let mut matches = catalog.resources.iter().filter_map(Item::from).filter(|r| {
        r.kind == d.kind
            && r.name == d.name
            && d.sha256.as_ref().is_none_or(|s| s == &r.sha256)
            && r.version.parse().is_ok_and(|version| req.matches(&version))
    });
    match (matches.next(), matches.next()) {
        (Some(item), None) => Ok(item),
        (None, _) => Err("缺少已验证且版本匹配的资源。".into()),
        _ => Err("多个安装符合条件，请按目录和摘要明确选择。".into()),
    }
}
fn selection(
    catalog: &NativeCatalog,
    state: &NativeSessionResources,
    revision: u64,
    items: &[Item],
) -> Result<NativeSelection, String> {
    let config = state
        .configuration
        .as_ref()
        .filter(|c| c.revision == revision)
        .ok_or("会话资源版本已改变。")?;
    if state.readiness != NativeReadiness::Verified || state.executable != Some(true) {
        return Err("会话当前不可执行。".into());
    }
    let mut result = NativeSelection {
        tools: config.desired.tools.clone(),
        supplementary_instructions: config
            .desired
            .supplementary_instructions
            .clone()
            .ok_or("原指令不可读。")?,
        ..NativeSelection::empty()
    };
    let mut seen = std::collections::BTreeSet::new();
    for item in items {
        let mut rows = catalog
            .resources
            .iter()
            .filter(|r| Item::from(r).as_ref() == Some(item));
        let row = rows.next().ok_or("资源已变化，请重新选择。")?;
        if rows.next().is_some()
            || !seen.insert((work_plugin_api::kind_name(item.kind), &item.name))
        {
            return Err("资源重复或有歧义。".into());
        }
        match item.kind {
            NativeKind::Package => result.main_package = row.reference.clone(),
            NativeKind::Skill => result.skills.push(row.reference.clone()),
            NativeKind::Extension => result.extensions.push(row.reference.clone()),
        }
    }
    if config
        .desired
        .main_package
        .as_ref()
        .is_some_and(|r| r.reference.as_ref() == Some(&result.main_package))
    {
        result.package_instructions = config.desired.package_instructions.clone();
    }
    Ok(result)
}

#[cfg(test)]
pub(super) async fn live(client: &WorkspaceClient, project: &str, restricted: &Target) {
    use std::future::ready;
    use work_core::api::{NativeCreate, NodeApi};
    let mut id = String::new();
    for developer in [true, false] {
        // This fixture owns the temporary project. Each new session leases its
        // scope, so release the idle hosts before installing the next package.
        let release = NodeApi::native_release(client, project, NativeScope::Project)
            .await
            .unwrap();
        assert!(release.blocked.is_empty());
        id = client
            .native_create(
                project,
                NativeCreate {
                    developer,
                    selection: None,
                },
            )
            .await
            .unwrap();
    }
    let target = Target {
        ticket: None,
        id,
        policy: None,
        workspace: None,
    };
    let list = || Op::List { handle: "h".into() };
    let catalog = list()
        .run(client, project, &target, ready(Ok(())))
        .await
        .unwrap();
    assert!(!catalog.to_string().contains("path"));
    let item = catalog["resources"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["resource"]["name"] == "rpi-work-developer")
        .unwrap();
    assert_eq!(item["active"], false);
    let mut dep = json!({"name":"rpi-work-developer","kind":"package","version":"^1"});
    let resolve = |dep| Op::Resolve {
        handle: "h".into(),
        dependencies: vec![serde_json::from_value(dep).unwrap()],
    };
    let selected = resolve(dep.clone())
        .run(client, project, &target, ready(Ok(())))
        .await
        .unwrap();
    assert_eq!(selected["resources"][0], item["resource"]);
    dep["version"] = json!("^99");
    assert!(
        resolve(dep)
            .run(client, project, &target, ready(Ok(())))
            .await
            .is_err()
    );
    let apply = || {
        Op::parse("desktop.resources.apply",json!({"handle":"h","expectedRevision":catalog["revision"],"resources":selected["resources"]})).unwrap()
    };
    assert!(
        apply()
            .run(client, project, restricted, ready(Ok(())))
            .await
            .is_err()
    );
    let mut reattached = restricted.clone();
    reattached.policy = None;
    let restricted_revision = client
        .native_session_resources(&restricted.id)
        .await
        .unwrap()
        .configuration
        .unwrap()
        .revision;
    let change=Op::parse("desktop.resources.apply",json!({"handle":"h","expectedRevision":restricted_revision,"resources":selected["resources"]})).unwrap();
    assert!(
        matches!(change.run(client,project,&reattached,ready(Ok(()))).await,Err(reason) if reason.contains("受限"))
    );
    assert!(
        matches!(apply().run(client,project,&target,ready(Err("revoked".into()))).await,Err(error) if error=="revoked")
    );
    assert_eq!(
        apply()
            .run(client, project, &target, ready(Ok(())))
            .await
            .unwrap()["applied"],
        true
    );
    assert!(
        apply()
            .run(client, project, &target, ready(Ok(())))
            .await
            .is_err()
    );
    let after = list()
        .run(client, project, &target, ready(Ok(())))
        .await
        .unwrap();
    assert!(
        after["resources"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["resource"] == item["resource"] && r["active"] == true)
    );
}
