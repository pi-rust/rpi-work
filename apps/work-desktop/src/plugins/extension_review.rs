//! Local TAR reinstallation and optional cleanup are separate user decisions.
use super::{
    Context, HOST_VERSION, InstallationStage, Manifest, Node, Preview, PromptButton, PromptLevel,
    Record, Registration, Shell, Source, Store, Window, canonical_plugin_id,
};
use work_host::plugins::Store as Registry;

fn prebuilt(manifest: &Manifest) -> impl Iterator<Item = &str> {
    manifest
        .resources
        .iter()
        .filter(|r| matches!(r.source, Source::Prebuilt { .. }))
        .map(|r| r.name.as_str())
}

pub(super) fn requires_confirmation(
    preview: &Preview,
    record: Option<&Record>,
    stage: Option<&InstallationStage>,
) -> bool {
    let manifest = preview.archive.manifest();
    if preview.source.is_some()
        || record.is_some_and(|r| r.source.is_some())
        || prebuilt(manifest).next().is_none()
    {
        return false;
    }
    record.is_some_and(|r| {
        r.manifest.version == manifest.version && r.sha256 != preview.archive.sha256()
    }) || matches!(stage,Some(InstallationStage::Finished(Err(error))) if error.contains("requires explicit reinstall confirmation"))
}

pub(super) fn conflicting_extension(manifest: &Manifest, error: &str) -> String {
    let mut names = prebuilt(manifest);
    let first = names.next().unwrap_or_default();
    names
        .find(|name| error.contains(&format!("Extension {name} ")))
        .unwrap_or(first)
        .to_owned()
}

impl Shell {
    pub(super) fn registered_plugin(&self, manifest: &Manifest) -> Option<&Record> {
        self.desktop_plugins
            .archives
            .records()
            .iter()
            .find(|record| {
                canonical_plugin_id(&record.manifest.id) == canonical_plugin_id(&manifest.id)
            })
    }

    pub(super) fn plugin_install_error(&self, error: &str) -> String {
        let workspace = match error {
            "workspace_zip_invalid" => Some(self.tr(
                "请选择完整且未修改的工作区 ZIP。",
                "Select a complete, unmodified workspace ZIP.",
            )),
            "workspace_zip_changed" => Some(self.tr(
                "预览后 ZIP 已变化，请重新选择。",
                "The ZIP changed after review. Select it again.",
            )),
            "workspace_zip_platform" => Some(self.tr(
                "工作区描述无效或不支持本机平台。",
                "Invalid workspace descriptor or unsupported platform.",
            )),
            "workspace_runtime_mismatch" => Some(self.tr(
                "运行包校验失败。请检查 ZIP 和本机已有副本。",
                "Runtime verification failed. Check the ZIP and any installed copy.",
            )),
            "workspace_runtime_io" => Some(self.tr(
                "无法写入运行包，请检查剩余空间和目录权限。",
                "Cannot write the runtime. Check free space and folder permissions.",
            )),
            _ => None,
        };
        if let Some(message) = workspace {
            return message.to_owned();
        }
        if error == "promotion_target_changed" {
            return self
                .tr(
                    "版本或来源已变化，请重新加载版本。",
                    "Release or source changed. Reload releases.",
                )
                .to_owned();
        }
        if error == "plugin_version_pinned" {
            return self
                .tr(
                    "当前版本已固定，请先在版本市场调整更新策略。",
                    "Version pinned. Change the update policy in the release browser first.",
                )
                .to_owned();
        }
        if error == "market_release_changed" {
            return self
                .tr(
                    "发行版本已变更、撤回或暂时无法核验，请重新加载。",
                    "Release changed, was withdrawn or cannot be verified. Reload releases.",
                )
                .to_owned();
        }
        let reasons = [
            (
                "another plugin references",
                "其他插件也依赖这个扩展，已阻止替换。",
            ),
            (
                "saved project configuration",
                "项目默认配置仍在使用该扩展，请先检查项目引用。",
            ),
            (
                "saved session configuration",
                "已有会话配置仍在使用该扩展，请先检查会话引用。",
            ),
            (
                "installed content modified",
                "扩展文件与安装记录的摘要不一致，已保留现有文件。",
            ),
            (
                "requires explicit reinstall confirmation",
                "扩展版本相同但构建内容不同。请核对来源后重装，或使用新版本。",
            ),
            ("cannot downgrade", "已安装版本更高，无法降级。"),
            (
                "installed version",
                "全局版本不匹配，无法确认可替换。请检查已安装版本和引用。",
            ),
            (
                "different installation source",
                "扩展的来源或构建不同，无法确认归属。请检查已安装扩展。",
            ),
            (
                "differs from the previous plugin archive",
                "已安装扩展与原插件归档不符，已阻止替换。",
            ),
            (
                "managed by a different installer",
                "该扩展由其他安装器管理，请先核对来源。",
            ),
            (
                "different archive SHA-256",
                "已登记的同版插件与此归档内容不同，请核对发布版本。",
            ),
        ];
        let detail = reasons
            .iter()
            .find(|(key, _)| error.contains(key))
            .map_or("", |(_, zh)| self.tr(zh, ""));
        if detail.is_empty() {
            error.to_owned()
        } else {
            format!("{detail}\n{error}")
        }
    }

    pub(super) fn review_plugin_install(
        &mut self,
        reinstall: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(preview) = self.resource_settings.plugins.preview.clone() else {
            return;
        };
        let manifest = preview.archive.manifest();
        let previous = self.registered_plugin(manifest).cloned();
        if let Some(record) = &previous {
            let revision = self.desktop_plugins.archives.revision;
            let review = if let Some(proof) = self.market_promotion(&preview, record) {
                Some((Registration::Promote(revision,proof), self.tr("从预览版切换到同版本正式版？","Switch this preview to its stable release?"),self.tr("请核对两份归档的摘要。切换后将按正式版清单重新授权，原生资源仍由节点核验。","Check both digests. Review grants for the stable build. Native resources still require node verification."),self.tr("授权并转正式版","Grant and switch to stable")))
            } else if record.permits_rollback(&preview.archive) {
                Some((Registration::Rollback(revision),self.tr("回滚到已核验的历史版本？","Restore this verified previous version?"),self.tr("旧版本可能有已修复的问题。将按本次预览重新授权，不迁移数据。全局资源仍须通过节点检查。","Earlier versions may contain fixed issues. This re-grants the reviewed permissions without migrating data. Node resource checks still apply."),self.tr("授权并回滚","Grant and roll back")))
            } else {
                None
            };
            if let Some((mode, title, warning, ok)) = review {
                let detail = format!(
                    "{} v{} → v{}\n{warning}\nSHA-256 {}\n→ {}",
                    manifest.name,
                    record.manifest.version,
                    manifest.version,
                    record.sha256,
                    preview.archive.sha256()
                );
                let answer = window.prompt(
                    PromptLevel::Warning,
                    title,
                    Some(&detail),
                    &[
                        PromptButton::ok(ok),
                        PromptButton::cancel(self.tr("取消", "Cancel")),
                    ],
                    cx,
                );
                cx.spawn(async move |this, cx| {
                    if answer.await == Ok(0) {
                        let _ = this.update(cx, |shell, cx| {
                            shell.install_plugin(preview, previous, mode, cx)
                        });
                    }
                })
                .detach();
                return;
            }
        }
        if !reinstall {
            self.install_plugin(preview, previous, Registration::Standard, cx);
            return;
        }
        let warning=self.tr(
            "此本地归档与原构建不同。重装将重新授予列出的插件权限，并替换可核验且未被共享的扩展。",
            "This local build differs. Reinstalling grants the listed plugin permissions and replaces verified, unshared extensions.",
        );
        let names = prebuilt(manifest).collect::<Vec<_>>().join(", ");
        let detail = format!(
            "{} {}\n{names}\n{warning}\nSHA-256 {}",
            manifest.name,
            manifest.version,
            preview.archive.sha256()
        );
        let answer = window.prompt(
            PromptLevel::Warning,
            self.tr(
                "信任并重装本地插件？",
                "Trust and reinstall this local plugin?",
            ),
            Some(&detail),
            &[
                PromptButton::ok(self.tr("信任并重装", "Trust and Reinstall")),
                PromptButton::cancel(self.tr("取消", "Cancel")),
            ],
            cx,
        );
        cx.spawn(async move |this, cx| {
            if answer.await == Ok(0) {
                let _ = this.update(cx, |shell, cx| {
                    shell.install_plugin(preview, previous, Registration::Reinstall, cx)
                });
            }
        })
        .detach();
    }

    pub(super) fn confirm_plugin_uninstall(
        &mut self,
        record: Record,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        #[cfg(target_os = "macos")]
        if self.protect_workspace(Some(&record.manifest.id), cx) {
            return;
        }
        if self.resource_settings.plugins.pending.is_some() {
            return;
        }
        let names = prebuilt(&record.manifest).collect::<Vec<_>>();
        let client = work_host::client().filter(|c| c.is_local() && !names.is_empty());
        let title = format!(
            "{} {}?",
            self.tr("卸载工作台插件", "Uninstall workbench plugin"),
            record.manifest.name
        );
        let mut buttons = vec![PromptButton::ok(
            self.tr("仅卸载插件", "Remove Plugin Only"),
        )];
        #[cfg(target_os = "macos")]
        let runtime = crate::shell::desktop_plugins::cleanup_runtime(&record);
        #[cfg(not(target_os = "macos"))]
        let runtime: Option<fn() -> bool> = None;
        let can_remove_runtime = runtime.is_some() && client.is_none();
        let removed_runtime = self.tr("已清理工作区运行包。", "Workspace runtime removed.");
        let kept_runtime = self.tr(
            "运行包有改动或无法核验，已保留。",
            "The runtime changed or could not be verified and was retained.",
        );
        let detail = if can_remove_runtime {
            buttons.push(PromptButton::ok(
                self.tr("同时清理此版本运行包", "Also remove this runtime"),
            ));
            self.tr("可同时删除摘要匹配的配套运行包。项目文件和其他版本会保留。","Optionally remove the matching runtime. Project files and other versions are preserved.").to_owned()
        } else if client.is_some() {
            buttons.push(PromptButton::ok(
                self.tr("同时清理独占扩展", "Also Remove Exclusive Extensions"),
            ));
            let warning=self.tr(
                "可同时清理下列随包扩展。共享、被引用或无法核验的扩展会保留。",
                "Optionally remove these bundled extensions. Shared, referenced or unverifiable extensions will be kept.",
            );
            format!("{warning}\n{}", names.join(", "))
        } else {
            self.tr(
                "全局资源将保留，可在资源目录中管理。",
                "Global resources will remain available in the resource catalog.",
            )
            .to_owned()
        };
        buttons.push(PromptButton::cancel(self.tr("取消", "Cancel")));
        let answer = window.prompt(PromptLevel::Warning, &title, Some(&detail), &buttons, cx);
        let message = self.tr("已卸载工作台插件。", "Workbench plugin uninstalled.");
        let kept = self.tr(
            "已保留或未确认移除的扩展",
            "Extensions retained or removal unconfirmed",
        );
        let removed = self.tr("已移除扩展", "Removed extension");
        cx.spawn(async move |this, cx| {
            let (cleanup, remove_runtime) = match answer.await {
                Ok(0) => (None, None),
                Ok(1) if can_remove_runtime => (None, runtime),
                Ok(1) if client.is_some() => (client, None),
                _ => return,
            };
            let _ = this.update(cx, |shell, cx| {
                if shell.resource_settings.plugins.pending.is_some() {
                    return;
                }
                let event = shell.worker_retirement(&record.manifest.id, true, cx);
                shell.run_plugin_write(None, cx, move || {
                    if let Some(event) = event {
                        event.notify();
                    }
                    let mut messages = vec![message.to_owned()];
                    let (store, ()) =
                        Registry::uninstall_reviewed(&record, HOST_VERSION, |identities| {
                            if let Some(remove) = remove_runtime {
                                messages.push(
                                    if remove() {
                                        removed_runtime
                                    } else {
                                        kept_runtime
                                    }
                                    .to_owned(),
                                );
                            }
                            let Some(client) = cleanup else {
                                return;
                            };
                            for name in prebuilt(&record.manifest)
                                .filter(|name| !identities.contains_key(*name))
                            {
                                messages.push(format!("{kept} · {name}"));
                            }
                            if identities.is_empty() {
                                return;
                            }
                            match Node::remove_plugin_extensions(&client, identities) {
                                Ok(results) => {
                                    for (name, result) in results {
                                        messages.push(match result {
                                            Ok(()) => format!("{removed} · {name}"),
                                            Err(error) => format!("{kept} · {name} · {error}"),
                                        });
                                    }
                                }
                                Err(error) => messages.push(format!("{kept} · {error}")),
                            }
                        })?;
                    Ok((Store(store), messages))
                });
            });
        })
        .detach();
    }
}

#[cfg(test)]
#[test]
#[ignore = "run via tests/e2e/plugin-extensions.py in a temporary local node"]
fn local_extension_lifecycle() {
    use super::{Archive, save_plugin_archive};
    let root = std::path::PathBuf::from(std::env::var_os("WORK_EXTENSION_FIXTURE").unwrap());
    for (key, dir) in [
        ("RPI_CODING_AGENT_DIR", "agent"),
        ("RPI_WORK_CONFIG_DIR", "config"),
        ("RPI_WORK_DATA_DIR", "data"),
    ] {
        assert_eq!(std::env::var_os(key).unwrap(), root.join(dir));
    }
    let load = |name: &str| {
        let (archive, bytes) =
            Archive::read(&root.join(format!("{name}.tar")), HOST_VERSION).unwrap();
        Preview {
            #[cfg(target_os = "macos")]
            workspace: None,
            archive,
            bytes,
            source: None,
        }
    };
    let _owner = work_host::plugins::start_resource_owner().unwrap();
    let client = work_host::client().unwrap();
    let install = |preview: &Preview, prior: Option<&Record>, reinstall: bool| {
        save_plugin_archive(
            preview,
            prior,
            Some(client.clone()),
            if reinstall {
                Registration::Reinstall
            } else {
                Registration::Standard
            },
            || {},
        )
    };
    let original = load("old");
    let (store, first) = install(&original, None, false).unwrap();
    assert!(!first[0].reused);
    let old = &store.records()[0];
    let (_, repeat) = install(&original, Some(old), false).unwrap();
    assert!(repeat[0].reused);
    let current = load("new");
    let (store, upgrade) = install(&current, Some(old), false).unwrap();
    assert!(!upgrade[0].reused);
    let registered = &store.records()[0];
    let rebuilt = load("rebuilt");
    assert!(requires_confirmation(&rebuilt, Some(registered), None));
    assert!(install(&rebuilt, Some(registered), false).is_err());
    let (store, replacement) = install(&rebuilt, Some(registered), true).unwrap();
    assert_ne!(replacement[0].sha256, upgrade[0].sha256);
    let registered = &store.records()[0];
    let (shared, _) = install(&load("consumer"), None, false).unwrap();
    let failure = install(&current, Some(registered), true).err().unwrap();
    assert!(failure.contains("another plugin references"), "{failure}");
    let consumer = shared
        .records()
        .iter()
        .find(|r| r.manifest.id == "consumer")
        .unwrap();
    Registry::uninstall_retaining_extensions(consumer, HOST_VERSION).unwrap();
    Registry::uninstall_retaining_extensions(registered, HOST_VERSION).unwrap();
    let (store, upgrade) = install(&load("latest"), None, false).unwrap();
    assert!(!upgrade[0].reused);
    let (_, removed) =
        Registry::uninstall_reviewed(&store.records()[0], HOST_VERSION, |identities| {
            Node::remove_plugin_extensions(&client, identities).unwrap()
        })
        .unwrap();
    assert_eq!(removed, [("test-extension".to_owned(), Ok(()))]);
    assert!(!install(&original, None, false).unwrap().1[0].reused);
}
