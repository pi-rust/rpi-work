//! Local-only invitation editor. Store stable IDs even if the sidebar reorders.
use std::collections::BTreeSet;

use super::*;
use gpui::Div;
use gpui_component::{Disableable, Sizable, checkbox::Checkbox, scroll::ScrollableElement};
use work_core::api::{InvitationScope, InvitationTarget};

const CHOICE_HEIGHT: f32 = 32.;
const CHOICE_LABEL_HEIGHT: f32 = 17.;
const VISIBLE_CHOICES: f32 = 5.;

#[derive(Default)]
pub(super) struct Editor {
    pub(super) scope: InvitationScope,
    pub(super) choices_scroll: gpui::ScrollHandle,
    pub(super) device: Option<(String, u64)>,
}

impl Editor {
    fn set_checked(&mut self, id: &str, checked: bool) {
        let ids = match &mut self.scope.target {
            InvitationTarget::Projects(ids) | InvitationTarget::Sessions(ids) => ids,
            InvitationTarget::All => return,
        };
        if checked {
            ids.insert(id.to_owned());
        } else {
            ids.remove(id);
        }
    }

    pub(super) fn valid(&self, snapshot: &crate::data::Snapshot) -> bool {
        self.scope.valid()
            && match &self.scope.target {
                InvitationTarget::All => true,
                InvitationTarget::Projects(ids) => ids
                    .iter()
                    .all(|id| snapshot.registered_projects().any(|(_, p)| p.id == *id)),
                InvitationTarget::Sessions(ids) => ids.iter().all(|id| {
                    snapshot
                        .sessions
                        .iter()
                        .any(|s| s.id == *id && s.visible() && !s.project_id.is_empty())
                }),
            }
    }
}

impl Shell {
    pub(in crate::shell) fn share_selection(
        &mut self,
        target: InvitationTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.is_local_workbench() || self.local_node_unavailable() {
            return;
        }
        self.open_collaboration_settings(window, cx);
        if !self.collaboration_settings_open() {
            return;
        }
        self.open_share_invitations(window, cx);
        if let Some(inv) = self.node_share.invitations.as_mut() {
            inv.editor.scope.target = target;
        }
    }

    fn change_invitation(&mut self, update: impl FnOnce(&mut Editor), cx: &mut Context<Self>) {
        if let Some(inv) = self.node_share.invitations.as_mut().filter(|i| !i.busy()) {
            inv.clear_link();
            update(&mut inv.editor);
            cx.notify();
        }
    }

    pub(super) fn scope_summary(&self, scope: Option<&InvitationScope>) -> String {
        let Some(scope) = scope else {
            return self
                .tr("旧版邀请 · 原有权限", "Legacy invitation · original access")
                .into();
        };
        let mode = if scope.read_only {
            self.tr("只读", "Read only")
        } else {
            self.tr("可写", "Read and write")
        };
        let label = match &scope.target {
            InvitationTarget::All => self.tr("全部项目", "All projects").to_owned(),
            InvitationTarget::Projects(ids) => {
                format!("{} ({})", self.tr("指定项目", "Projects"), ids.len())
            }
            InvitationTarget::Sessions(ids) => {
                format!("{} ({})", self.tr("指定会话", "Conversations"), ids.len())
            }
        };
        format!("{label} · {mode}")
    }

    fn share_segments(&self) -> Div {
        div()
            .flex()
            .p(px(3.))
            .rounded(px(7.))
            .bg(self.palette.subtle)
    }

    fn share_segment(
        &self,
        id: (&'static str, usize),
        label: &'static str,
        selected: bool,
        busy: bool,
    ) -> gpui::Stateful<Div> {
        let palette = self.palette;
        self.selectable_button(id, selected)
            .flex_1()
            .min_w_0()
            .px_1()
            .text_size(px(12.))
            .text_color(if selected {
                palette.text
            } else {
                palette.muted
            })
            .when(selected, |button| {
                button
                    .bg(palette.bg)
                    .shadow_sm()
                    .font_weight(FontWeight::MEDIUM)
            })
            .when(busy, |button| button.opacity(0.5).cursor_default())
            .child(label)
    }

    pub(super) fn invitation_editor(&self, editor: &Editor, busy: bool, cx: &Context<Self>) -> Div {
        let palette = self.palette;
        let scope = &editor.scope;
        let targets = [
            (self.tr("全部项目", "All projects"), InvitationTarget::All),
            (
                self.tr("指定项目", "Projects"),
                InvitationTarget::Projects(Default::default()),
            ),
            (
                self.tr("指定会话", "Conversations"),
                InvitationTarget::Sessions(Default::default()),
            ),
        ];
        let options = self
            .share_segments()
            .children(targets.into_iter().enumerate().map(|(i, (label, target))| {
                let selected =
                    std::mem::discriminant(&scope.target) == std::mem::discriminant(&target);
                self.share_segment(("share-target", i), label, selected, busy)
                    .debug_selector(move || format!("share-target-{i}"))
                    .when(!busy && !selected, |button| {
                        button
                            .tab_index(0)
                            .on_click(cx.listener(move |shell, _, _, cx| {
                                shell.change_invitation(
                                    |editor| {
                                        editor.scope.target = target.clone();
                                        editor.choices_scroll.set_offset(Default::default());
                                    },
                                    cx,
                                );
                            }))
                    })
            }));
        let mut heading = div()
            .flex()
            .items_center()
            .justify_between()
            .child(self.text(self.tr("分享范围", "Share scope"), 13., palette.text));
        let mut picker = None;
        if let InvitationTarget::Projects(ids) | InvitationTarget::Sessions(ids) = &scope.target {
            let rows =
                self.share_choices(matches!(scope.target, InvitationTarget::Projects(_)), ids);
            let (status, color) = if rows.is_empty() {
                (String::new(), palette.muted)
            } else if ids.is_empty() {
                (
                    self.tr("请至少选择一项", "Select at least one").to_owned(),
                    palette.muted,
                )
            } else if !editor.valid(&self.snapshot) {
                (
                    self.tr(
                        "请移除不可用项或调整选择",
                        "Remove unavailable items or adjust selection",
                    )
                    .to_owned(),
                    palette.danger,
                )
            } else {
                (
                    format!(
                        "{} {} / {}",
                        self.tr("已选", "Selected"),
                        ids.len(),
                        rows.len()
                    ),
                    palette.muted,
                )
            };
            heading = heading.child(self.text(status, 12., color));
            picker = Some(self.share_choice_list(rows, ids, &editor.choices_scroll, busy, cx));
        }
        let section = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(heading)
            .child(options)
            .children(picker);
        let hint = if scope.read_only {
            self.tr(
                "仅查看消息、历史和实时进度，不能发送或执行任务。",
                "View messages, history and live progress without running tasks.",
            )
        } else {
            self.tr(
                "可发送消息和运行任务。工具使用会话已有的权限，仅向可信设备开放。",
                "Can send messages and run tasks with the conversation’s existing tool permissions. Only share with trusted devices.",
            )
        };
        let permissions = self.share_segments().w(gpui::relative(2. / 3.)).children(
            [true, false].into_iter().enumerate().map(|(i, read_only)| {
                let label = if read_only {
                    self.tr("只读", "Read only")
                } else {
                    self.tr("可写", "Read and write")
                };
                self.share_segment(
                    ("share-permission", i),
                    label,
                    scope.read_only == read_only,
                    busy,
                )
                .debug_selector(move || format!("share-permission-{i}"))
                .when(!busy, |button| {
                    button
                        .tab_index(0)
                        .on_click(cx.listener(move |shell, _, _, cx| {
                            shell.change_invitation(|editor| editor.scope.read_only = read_only, cx)
                        }))
                })
            }),
        );
        div().flex().flex_col().gap_3().child(section).child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(self.text(self.tr("访问权限", "Access"), 13., palette.text))
                        .child(permissions),
                )
                .child(self.text(hint, 12., palette.muted)),
        )
    }

    fn share_choices(&self, projects: bool, ids: &BTreeSet<String>) -> Vec<(String, String)> {
        let mut rows = Vec::new();
        for (_, p) in self.snapshot.registered_projects() {
            if projects {
                rows.push((p.id.clone(), p.name.clone()));
            } else {
                for session in self
                    .snapshot
                    .sessions
                    .iter()
                    .filter(|s| s.project_id == p.id && s.visible())
                {
                    let title = if session.title.is_empty() {
                        self.tr("未命名会话", "Untitled conversation")
                    } else {
                        session.title.as_str()
                    };
                    rows.push((session.id.clone(), format!("{} · {title}", p.name)));
                }
            }
        }
        // Keep unavailable IDs removable when editing an older device grant.
        for id in ids {
            if !rows.iter().any(|(key, _)| key == id) {
                rows.push((
                    id.clone(),
                    format!("{} · {id}", self.tr("已不可用", "Unavailable")),
                ));
            }
        }
        rows
    }

    fn share_choice_list(
        &self,
        rows: Vec<(String, String)>,
        ids: &BTreeSet<String>,
        scroll: &gpui::ScrollHandle,
        busy: bool,
        cx: &Context<Self>,
    ) -> Div {
        let palette = self.palette;
        let choices = div()
            .id("share-choices")
            .debug_selector(|| "share-choices".into())
            .flex()
            .flex_col()
            .min_w_0()
            .max_h(px(CHOICE_HEIGHT * VISIBLE_CHOICES))
            .overflow_y_scroll()
            .track_scroll(scroll)
            .when(rows.is_empty(), |list| {
                list.child(
                    self.text(
                        self.tr("暂无可分享的内容", "Nothing available to share"),
                        12.,
                        palette.muted,
                    )
                    .h(px(CHOICE_HEIGHT))
                    .flex()
                    .items_center()
                    .justify_center(),
                )
            })
            .children(rows.into_iter().enumerate().map(|(i, (id, label))| {
                let checked = ids.contains(&id);
                let label = gpui::SharedString::from(label);
                let color = if busy { palette.muted } else { palette.text };
                div()
                    .flex_none()
                    .min_w_0()
                    .debug_selector(move || format!("share-entry-{i}"))
                    .child(
                        Checkbox::new(("share-choice", i))
                            .small()
                            .w_full()
                            .h(px(CHOICE_HEIGHT))
                            .items_center()
                            .pl_2()
                            .pr_4()
                            .rounded_md()
                            .checked(checked)
                            .disabled(busy)
                            .when(checked, |row| row.bg(palette.selected_bg))
                            .when(!busy, |row| {
                                row.cursor_pointer().hover(|style| style.bg(palette.hover))
                            })
                            .tooltip({
                                let label = label.clone();
                                move |_, cx| {
                                    crate::shell::navigation::tooltip_view(
                                        label.clone(),
                                        palette,
                                        cx,
                                    )
                                }
                            })
                            // Measure ellipsis only after the checkbox has its final width.
                            .child(div().w_full().relative().h(px(CHOICE_LABEL_HEIGHT)).child(
                                self.text(label, 13., color).absolute().inset_0().truncate(),
                            ))
                            .on_click(cx.listener(move |shell, checked, _, cx| {
                                shell.change_invitation(
                                    |editor| editor.set_checked(&id, *checked),
                                    cx,
                                );
                            })),
                    )
            }));
        div()
            .relative()
            .border_1()
            .border_color(palette.line)
            .rounded_lg()
            .p_1()
            .child(choices)
            .vertical_scrollbar(scroll)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn defaults_to_read_only_and_never_widens_a_missing_selection() {
        let mut snapshot = crate::data::Snapshot::fixture();
        let mut editor = Editor::default();
        assert!(editor.scope.read_only && editor.valid(&snapshot));
        editor.scope.target = InvitationTarget::Projects(Default::default());
        assert!(!editor.valid(&snapshot));
        editor.scope.target = InvitationTarget::Sessions([snapshot.sessions[0].id.clone()].into());
        snapshot.sessions.reverse();
        assert!(editor.valid(&snapshot));
        snapshot.sessions.last_mut().unwrap().deleted = true;
        assert!(!editor.valid(&snapshot));
    }
}
