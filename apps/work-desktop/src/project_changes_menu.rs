//! Context actions for the inspector's Git file list.

use gpui::{ClipboardItem, Context, WeakEntity, Window};
use gpui_component::menu::{PopupMenu, PopupMenuItem};
use work_client::GitStatus;
use work_core::api::{ChangedFile, ProjectGitAction};

use super::{DocumentId, Route, Shell, Tab};
use crate::shell::git_plugin::Request;

pub(super) fn change_route(file: &ChangedFile, staged: Option<bool>) -> Option<Route> {
    if file.status == "??" {
        return Some(Route::Source(file.path.clone()));
    }
    (file.staged || file.unstaged).then(|| Route::Diff {
        path: file.path.clone(),
        staged: staged
            .filter(|staged| if *staged { file.staged } else { file.unstaged })
            .unwrap_or(!file.unstaged),
    })
}

impl Shell {
    pub(super) fn show_file_changes(
        &mut self,
        path: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.reveal_inspector(window);
        if self.files.tab == Tab::Changes {
            self.read_project(Some(Route::Changes), cx);
        } else {
            self.show_project_tab(Tab::Changes, cx);
        }
        self.files.git_file_notice = None;
        self.files.change_target = Some((path, None));
    }

    pub(super) fn change_selection(&mut self, status: &GitStatus) -> Option<Route> {
        let Some((path, staged)) = self.files.change_target.take() else {
            return status
                .files
                .iter()
                .find_map(|file| change_route(file, None));
        };
        let route = status
            .files
            .iter()
            .find(|file| file.path == path)
            .and_then(|file| change_route(file, staged));
        if route.is_none() && status.is_repository && self.files.git_file_notice.is_none() {
            self.files.git_file_notice = Some((
                self.tr(
                    "此文件没有未提交的变更。",
                    "This file has no uncommitted changes.",
                )
                .into(),
                false,
            ));
        }
        route
    }

    fn set_file_staged(&mut self, file: ChangedFile, staged: bool, cx: &mut Context<Self>) {
        let Some(node) = self.node.as_ref().filter(|node| node.is_local()) else {
            return;
        };
        let Some(project) = self
            .project
            .and_then(|index| self.snapshot.projects.get(index))
            .filter(|project| !project.removed)
        else {
            return;
        };
        if self.files.git_file_write.is_some()
            || !self
                .files
                .changes
                .as_ref()
                .is_some_and(|status| status.files.contains(&file))
        {
            return;
        }
        let project = project.id.clone();
        let node_name = self.snapshot.node.clone();
        let node_id = self.snapshot.node_id.clone();
        let path = file.path;
        let call = node.project_git(
            project.clone(),
            Request::Mutate(ProjectGitAction::SetFileStaged {
                path: path.clone(),
                original_path: file.original_path,
                staged,
            }),
        );
        self.files.git_file_notice = None;
        self.files.git_file_write = Some(cx.spawn(async move |this, cx| {
            let result = call
                .await
                .map_err(|error| error.to_string())
                .and_then(|result| result.map_err(|error| error.to_string()));
            let _ = this.update(cx, |shell, cx| {
                shell.files.git_file_write = None;
                if shell.snapshot.node != node_name
                    || shell.snapshot.node_id != node_id
                    || shell.files.tab != Tab::Changes
                    || !shell
                        .project
                        .and_then(|index| shell.snapshot.projects.get(index))
                        .is_some_and(|item| item.id == project)
                {
                    cx.notify();
                    return;
                }
                match result {
                    Ok(_) => {
                        shell.read_project(Some(Route::Changes), cx);
                        shell.files.change_target = Some((path, Some(staged)));
                        shell.files.git_file_notice = Some((
                            if staged {
                                shell.tr("文件已暂存。", "File staged.")
                            } else {
                                shell.tr("已取消暂存。", "File unstaged.")
                            }
                            .into(),
                            false,
                        ));
                    }
                    Err(error) => shell.files.git_file_notice = Some((error, true)),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub(super) fn change_file_menu(
        &self,
        menu: PopupMenu,
        file: &ChangedFile,
        shell: WeakEntity<Self>,
    ) -> PopupMenu {
        let path = file.path.clone();
        let mut menu = menu.item(
            PopupMenuItem::new(self.tr("复制相对路径", "Copy Relative Path")).on_click(
                move |_, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(path.clone()));
                },
            ),
        );
        if let Some(project) = self
            .project
            .and_then(|index| self.snapshot.projects.get(index))
        {
            let target = DocumentId {
                project: project.id.clone(),
                path: file.path.clone(),
            };
            let shell = shell.clone();
            menu = menu.item(
                PopupMenuItem::new(self.tr("打开当前源码", "Open Current Source")).on_click(
                    move |_, window, cx| {
                        let _ = shell.update(cx, |shell, cx| {
                            shell.open_tool_source(&target.project, &target.path, None, window, cx)
                        });
                    },
                ),
            );
        }
        menu = self.project_history_menu(menu, &file.path, shell.clone());
        if self.node.as_ref().is_some_and(|node| node.is_local()) {
            menu = menu.separator();
            for (staged, available, label) in [
                (
                    true,
                    file.unstaged || file.status == "??",
                    self.tr("暂存文件", "Stage File"),
                ),
                (false, file.staged, self.tr("取消暂存", "Unstage File")),
            ] {
                let shell = shell.clone();
                let file = file.clone();
                menu = menu.item(
                    PopupMenuItem::new(label)
                        .disabled(!available || self.files.git_file_write.is_some())
                        .on_click(move |_, _, cx| {
                            let _ = shell.update(cx, |shell, cx| {
                                shell.set_file_staged(file.clone(), staged, cx)
                            });
                        }),
                );
            }
        }
        menu
    }
}
