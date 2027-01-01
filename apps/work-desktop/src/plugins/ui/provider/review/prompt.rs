//! A path picker or confirmation can outlive a hide/show cycle with the same
//! project, session, cursor and no existing capture tickets.
use super::{Binding, Context, PromptButton, PromptLevel, Shell, UiScope, Window};
use std::sync::{Arc, Weak};

pub(super) struct CapturePrompt {
    epoch: Weak<()>,
    session: Binding,
    navigation: u64,
    revision: u64,
}

impl CapturePrompt {
    pub(super) fn start(shell: &mut Shell) -> Option<Self> {
        let session = shell.plugin_binding(UiScope::Session)?;
        let epoch = &mut shell.plugin_ui.provider.capture_epoch;
        Arc::make_mut(epoch);
        Some(Self {
            epoch: Arc::downgrade(epoch),
            session,
            navigation: shell.navigation_revision,
            revision: shell.desktop_plugins.archives.revision,
        })
    }
    pub(super) fn current(&self, shell: &Shell) -> bool {
        self.epoch
            .upgrade()
            .is_some_and(|epoch| Arc::ptr_eq(&epoch, &shell.plugin_ui.provider.capture_epoch))
            && shell.navigation_revision == self.navigation
            && shell.desktop_plugins.archives.revision == self.revision
            && shell.plugin_binding(UiScope::Session).as_ref() == Some(&self.session)
    }
    pub(super) fn confirm(
        shell: &Shell,
        path: &str,
        planned: bool,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) -> impl Future<Output = bool> + use<> {
        let question = if planned {
            shell.tr("核对此路径现在不存在，并记录下轮首次写入和后续编辑的最终内容？此操作不会创建文件。", "Verify this path is absent and record the final text after one write and any subsequent edits next turn? No file will be created now.")
        } else {
            shell.tr("记录此文件现在和下一轮结束时的磁盘内容？仅保留在本窗口内存中。若同项目其他分栏也写入该文件，将在本机显示来源并停止审核。", "Keep this file in window memory now and at the end of the next turn? A write to it in another column of this project will identify the source locally and stop review.")
        };
        let answer = window.prompt(
            PromptLevel::Info,
            question,
            Some(path),
            &[
                PromptButton::ok(shell.tr("记录快照", "Record snapshots")),
                PromptButton::cancel(shell.tr("取消", "Cancel")),
            ],
            cx,
        );
        async move { answer.await == Ok(0) }
    }
}
