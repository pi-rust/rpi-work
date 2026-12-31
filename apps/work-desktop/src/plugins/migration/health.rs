//! On-demand, local registration diagnostics. Never start a worker or load plugin code.
use super::{Context, Div, HOST_VERSION, Output, Shell};
use work_host::plugins::{ExportError, Record, Store, catalog::market::requirements};
use work_plugin_api::Archive;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Finding {
    Incompatible,
    Missing,
    Unverified,
    Grants,
    Panel,
    Verified,
}

fn inspect(record: &Record, archive: &Archive) -> Finding {
    if record.sha256 != archive.sha256()
        || !matches!(
            (serde_json::to_value(&record.manifest), serde_json::to_value(archive.manifest())),
            (Ok(saved), Ok(actual)) if saved == actual
        )
    {
        return Finding::Unverified;
    }
    let required = requirements(archive).permissions;
    if required.len() != record.inspector_grants.len()
        || required
            .iter()
            .any(|permission| !record.inspector_grants.contains(*permission))
    {
        return Finding::Grants;
    }
    if record.enabled
        && let Some(bundle) = archive.inspector_bundle()
        && !matches!(record.inspector_bundle(), Ok(Some(installed)) if installed.sha256() == bundle.sha256())
    {
        return Finding::Panel;
    }
    Finding::Verified
}

fn check(record: &Record) -> Finding {
    if record.manifest.validate(HOST_VERSION).is_err() {
        return Finding::Incompatible;
    }
    // The host checks the live registration and cached TAR digest under its lock.
    // Keep at most one temporary copy, including when a later check fails.
    let Ok(dir) = tempfile::tempdir() else {
        return Finding::Unverified;
    };
    let path = dir.path().join("plugin.tar");
    match Store::export_archive(record, &path) {
        Ok(()) => Archive::read(&path, HOST_VERSION).map_or(Finding::Unverified, |(archive, _)| {
            inspect(record, &archive)
        }),
        Err(ExportError::MissingArchive) => Finding::Missing,
        Err(_) => Finding::Unverified,
    }
}

impl Shell {
    pub(super) fn check_market_health(&mut self, hide: bool, cx: &mut Context<Self>) {
        if !self.migration_ready() {
            return;
        }
        if hide {
            self.resource_settings.plugins.migration.output = Output::Idle;
            cx.notify();
            return;
        }
        let store = self.desktop_plugins.archives.clone();
        self.migration_job(
            cx.background_executor().spawn(async move {
                Output::Health(store.revision, store.records().iter().map(check).collect())
            }),
            cx,
        );
    }

    pub(super) fn health_row(&self, record: &Record, finding: &Finding) -> Div {
        let manifest = &record.manifest;
        let mut details = vec![format!("{} v{}", manifest.id, manifest.version)];
        if !record.enabled {
            details.push(self.tr("已停用", "Disabled").into());
        }
        let message = match finding {
            Finding::Incompatible => self.tr("清单无效或不兼容，请检查宿主要求并更换版本", "Invalid or incompatible manifest. Check host requirements and select another version"),
            Finding::Missing => self.tr("缺少缓存归档，如需导出请重新导入原始 TAR", "Archive not cached. Import the original TAR to enable export"),
            Finding::Unverified => self.tr("无法核验注册或归档，请刷新后检查原始 TAR", "Could not verify registration or archive. Refresh and check the original TAR"),
            Finding::Grants => self.tr("授权与所需能力不一致，如需恢复请重新审核并安装", "Grants differ from requested capabilities. Review and reinstall to restore access"),
            Finding::Panel => self.tr("面板缺失或校验失败，请重新安装", "Panel missing or invalid. Reinstall the plugin"),
            Finding::Verified => self.tr("归档、兼容性及授权已核验", "Archive, compatibility and grants verified"),
        };
        details.push(message.into());
        if *finding == Finding::Incompatible {
            details.push(self.plugin_host_requirement(manifest));
        }
        if *finding == Finding::Verified {
            details.push(format!(
                "{} {}",
                self.tr("已授权能力", "Granted capabilities"),
                record.inspector_grants.len()
            ));
            if !record.enabled {
                details.push(self.tr("可在已安装列表启用", "Enable in Installed").into());
            }
            if let Some(bg) = &manifest.background
                && record.enabled
            {
                let worker = if bg.project_actions().is_empty() {
                    self.tr(
                        "声明了后台脚本，未探测运行状态",
                        "Background script declared, runtime not probed",
                    )
                } else if self.desktop_plugins.preferences.safe_mode() {
                    self.tr(
                        "安全模式已暂停项目后台",
                        "Project worker paused by safe mode",
                    )
                } else if self.project_worker_active(&manifest.id) {
                    self.tr("项目后台已启动", "Project worker started")
                } else {
                    self.tr(
                        "项目后台待命，可在本机项目按需启动",
                        "Project worker idle. Start as needed in a local project",
                    )
                };
                details.push(worker.into());
            }
            if manifest.external_dependencies().next().is_some() {
                details.push(
                    self.tr(
                        "请在目标节点核对外部依赖",
                        "Verify external dependencies on the target node",
                    )
                    .into(),
                );
            }
        }
        let color = if matches!(finding, Finding::Verified | Finding::Missing) {
            self.palette.muted
        } else {
            self.palette.danger
        };
        self.text(details.join(" · "), 12., color)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn disabled_registration_verifies_without_running_or_loading_a_panel() {
        let tar =
            include_bytes!("../../../../../examples/work-plugin-token-usage/token-usage-1.0.1.tar");
        let archive = Archive::parse(tar, HOST_VERSION).unwrap();
        let mut record: Record = serde_json::from_value(json!({
            "manifest": archive.manifest(), "sha256": archive.sha256(), "enabled": false,
            "inspector_grants": requirements(&archive).permissions,
        }))
        .unwrap();
        assert_eq!(inspect(&record, &archive), Finding::Verified);
        record.inspector_grants.clear();
        assert_eq!(inspect(&record, &archive), Finding::Grants);
        record.sha256 = "0".repeat(64);
        assert_eq!(inspect(&record, &archive), Finding::Unverified);
        record.manifest.engines.work = ">999.0.0".into();
        assert_eq!(check(&record), Finding::Incompatible);
    }
}
