//! An explicit directory selection authorizes one new package. Revalidate the
//! snapshot after the picker and after download, before accepting the write.
use super::*;

impl Shell {
    pub(super) fn offline_status(&self) -> Option<Div> {
        let state = &self.resource_settings.plugins.market;
        let (message, color) = if state.export.is_some() {
            (
                self.tr("正在准备离线安装包…", "Preparing offline package…"),
                self.palette.muted,
            )
        } else if state.exported? {
            (self.tr("已保存离线安装包。在另一台设备选择新建的 workrpi-offline 子目录并加载版本。", "Offline package saved. Choose the new workrpi-offline directory on the other device and load releases."), self.palette.info)
        } else {
            (
                self.tr(
                    "无法保存离线安装包，请重新加载版本并检查目标目录。",
                    "Could not save package. Reload releases and check the destination.",
                ),
                self.palette.danger,
            )
        };
        Some(div().child(self.text(message, 12., color)))
    }

    pub(super) fn export_market_release(
        &mut self,
        request: uuid::Uuid,
        position: usize,
        cx: &mut Context<Self>,
    ) {
        if !self.market_ready() {
            return;
        }
        let Some(release) = self
            .market_selection(request, position)
            .filter(|r| !r.metadata().preview && r.can_review(HOST_VERSION))
            .cloned()
        else {
            return;
        };
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(
                self.tr(
                    "在此目录中新建离线安装包",
                    "Create offline package in this directory",
                )
                .into(),
            ),
        });
        let network = self.download_network().clone();
        let background = cx.background_executor().clone();
        let state = &mut self.resource_settings.plugins.market;
        state.exported = None;
        state.export = Some(cx.spawn(async move |this, cx| {
            let result = match picker.await {
                Ok(Ok(None)) => None,
                Ok(Ok(Some(mut paths))) if paths.len() == 1 => {
                    let path = paths.remove(0);
                    let current = |shell: &mut Self, _: &mut Context<Self>| {
                        shell.market_selection(request, position).is_some()
                    };
                    if this.update(cx, current).unwrap_or(false) {
                        let package = background
                            .spawn(async move {
                                tokio::runtime::Builder::new_current_thread()
                                    .enable_all()
                                    .build()
                                    .map_err(|_| Error::Unavailable)?
                                    .block_on(release.offline_package(&network, HOST_VERSION))
                            })
                            .await;
                        if this.update(cx, current).unwrap_or(false) {
                            Some(match package {
                                Ok(package) => {
                                    background
                                        .spawn(async move { package.save(&path).is_ok() })
                                        .await
                                }
                                Err(_) => false,
                            })
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                }
                _ => Some(false),
            };
            let _ = this.update(cx, |shell, cx| {
                let state = &mut shell.resource_settings.plugins.market;
                if state
                    .snapshot
                    .as_ref()
                    .is_some_and(|s| s.request == request)
                {
                    state.export = None;
                    state.exported = result;
                    cx.notify();
                }
            });
        }));
        cx.notify();
    }
}
