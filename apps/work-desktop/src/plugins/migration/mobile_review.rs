//! In-process owner review. Remote clients, including loopback, have no decision path.
use super::{Arc, Context, Div, Output, Path, PathPromptOptions, Shell, div, read_bounded};
use crate::data::Node;
use gpui::{PromptButton, PromptLevel, Window, prelude::*};
use work_core::components::{
    MAX_BUNDLE,
    mobile_review::{Operation, Review},
};

#[derive(Clone)]
pub(super) struct Page {
    node: Node,
    navigation: u64,
    review: Review,
    more: bool,
}

// The file name supplies the package identity and version absent in mobile.json.
// The host validates the original document and keeps it in the immutable preview.
fn preview_file(review: &Review, path: &Path) -> Option<Review> {
    let (id, version) = path
        .file_name()?
        .to_str()?
        .strip_suffix(".json")?
        .split_once('@')?;
    if id != review.plugin() {
        return None;
    }
    let document = String::from_utf8(read_bounded(path, MAX_BUNDLE as u64)?).ok()?;
    review.preview_install(id, version, document).ok()
}

impl Shell {
    fn current_mobile_page(&self, page: &Arc<Page>) -> bool {
        self.navigation_revision == page.navigation
            && self
                .node
                .as_ref()
                .is_some_and(|node| page.node.same_connection(node))
            && matches!(&self.resource_settings.plugins.migration.output, Output::Mobile(current) if Arc::ptr_eq(current, page))
    }

    pub(super) fn open_mobile_review(&mut self, after: Option<&str>, cx: &mut Context<Self>) {
        if !self.migration_ready() {
            return;
        }
        let Some(node) = self.node.clone() else {
            return;
        };
        let reviews = node
            .resource_client()
            .pending_mobile_reviews()
            .unwrap_or_default();
        let next = reviews
            .iter()
            .find(|r| after.is_none_or(|id| r.id() > id))
            .or_else(|| reviews.first());
        self.resource_settings.plugins.migration.output = match next {
            Some(review) => Output::Mobile(Arc::new(Page {
                node,
                navigation: self.navigation_revision,
                review: review.clone(),
                more: reviews.len() > 1,
            })),
            None => Output::MobileInvalid,
        };
        cx.notify();
    }

    fn choose_mobile_package(&mut self, page: Arc<Page>, cx: &mut Context<Self>) {
        if !self.migration_ready() || !self.current_mobile_page(&page) {
            return;
        }
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(
                self.tr(
                    "选择本机移动组件 JSON",
                    "Choose local mobile component JSON",
                )
                .into(),
            ),
        });
        let executor = cx.background_executor().clone();
        self.resource_settings.plugins.migration.pending = Some(cx.spawn(async move |this, cx| {
            let preview = match picker.await {
                Ok(Ok(Some(paths))) if paths.len() == 1 => {
                    let review = page.review.clone();
                    executor
                        .spawn(async move { preview_file(&review, &paths[0]) })
                        .await
                }
                Ok(Ok(None)) => Some(page.review.clone()),
                _ => None,
            };
            let _ = this.update(cx, |shell, cx| {
                shell.resource_settings.plugins.migration.pending = None;
                if shell.current_mobile_page(&page) && shell.migration_ready() {
                    shell.resource_settings.plugins.migration.output = match preview {
                        Some(review) => Output::Mobile(Arc::new(Page {
                            review,
                            ..(*page).clone()
                        })),
                        None => Output::MobileInvalid,
                    };
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn mobile_action_name(&self, op: Operation) -> &'static str {
        match op {
            Operation::Install => self.tr("安装并授权所选条目", "Install and grant selected items"),
            Operation::Remove => self.tr("移除组件和全部授权", "Remove component and all grants"),
            Operation::Grants => self.tr("仅保留列出的授权", "Keep only listed grants"),
        }
    }

    fn confirm_mobile_review(
        &mut self,
        page: Arc<Page>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.migration_ready() || !self.current_mobile_page(&page) {
            return;
        }
        let review = &page.review;
        let Some(first) = review.items().first() else {
            return;
        };
        let keep = if review.keep().is_empty() {
            self.tr("无", "None").to_owned()
        } else {
            review.keep().iter().cloned().collect::<Vec<_>>().join(", ")
        };
        let details = format!(
            "{}\n{} {}\nSHA-256 {}\n{} {}",
            review.plugin(),
            self.tr("申请", "Request"),
            review.id(),
            first.sha256,
            self.tr("执行后授权", "Grants after approval"),
            keep
        );
        let reply = window.prompt(
            PromptLevel::Warning,
            self.mobile_action_name(review.operation()),
            Some(&details),
            &[
                PromptButton::ok(self.tr("确认执行", "Confirm change")),
                PromptButton::cancel(self.tr("取消", "Cancel")),
            ],
            cx,
        );
        cx.spawn(async move |this, cx| {
            if reply.await == Ok(0) {
                let _ = this.update(cx, |shell, cx| shell.decide_mobile_review(page, true, cx));
            }
        })
        .detach();
    }

    fn decide_mobile_review(&mut self, page: Arc<Page>, approve: bool, cx: &mut Context<Self>) {
        if !self.migration_ready() || !self.current_mobile_page(&page) {
            return;
        }
        let client = page.node.resource_client();
        let executor = cx.background_executor().clone();
        self.resource_settings.plugins.migration.pending = Some(cx.spawn(async move |this, cx| {
            let review = page.review.clone();
            let result = executor
                .spawn(async move {
                    if approve {
                        client.approve_mobile_review(&review)
                    } else {
                        client.reject_mobile_review(&review)
                    }
                })
                .await;
            let _ = this.update(cx, |shell, cx| {
                shell.resource_settings.plugins.migration.pending = None;
                if shell.current_mobile_page(&page) {
                    shell.resource_settings.plugins.migration.output = if result.is_ok() {
                        Output::MobileDecided
                    } else {
                        Output::MobileInvalid
                    };
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub(super) fn mobile_review_panel(&self, page: &Arc<Page>, cx: &Context<Self>) -> Div {
        let mut pane = div().flex().flex_col().gap_1().min_w_0();
        if !self.current_mobile_page(page) {
            return pane;
        }
        let review = &page.review;
        let ready = self.migration_ready();
        let install = review.operation() == Operation::Install;
        let name = self.mobile_action_name(review.operation());
        pane = pane.child(self.text(
            format!("{} · {} · {}", review.plugin(), name, review.id()),
            13.,
            self.palette.text,
        ));
        if let Some(first) = review.items().first() {
            pane =
                pane.child(self.text(format!("SHA-256 {}", first.sha256), 12., self.palette.text));
        }
        if install {
            let example = format!(
                "{}@{}.json",
                review.plugin(),
                review.install_version().unwrap_or("1.0.0")
            );
            pane = pane.child(self.text(
                format!(
                    "{} {example}",
                    self.tr(
                        "仅选择可信的本机清单，文件名如",
                        "Choose a trusted local manifest named like"
                    )
                ),
                12.,
                self.palette.muted,
            ));
            let page = page.clone();
            pane = pane.child(
                self.catalog_text_action(
                    "mobile-choose",
                    self.tr("选择本机文件", "Choose local file"),
                    ready,
                )
                .when(ready, |b| {
                    b.on_click(cx.listener(move |shell, _, _, cx| {
                        shell.choose_mobile_package(page.clone(), cx)
                    }))
                }),
            );
        }
        for (index, item) in review.items().iter().enumerate() {
            let keep = review.keep().contains(&item.id);
            let label = match (install, keep) {
                (true, true) => self.tr("已勾选，点击取消", "Selected, click to clear"),
                (true, false) => self.tr("未勾选，点击授权", "Unselected, click to grant"),
                (false, true) => self.tr("保留", "Keep"),
                (false, false) => self.tr("撤销", "Revoke"),
            };
            let mut row = div().flex().flex_wrap().items_center().gap_2();
            if install {
                let page = page.clone();
                let id = item.id.clone();
                row = row.child(
                    self.catalog_text_action(("mobile-grant", index), label, ready)
                        .when(ready, |b| {
                            b.on_click(cx.listener(move |shell, _, _, cx| {
                                if shell.current_mobile_page(&page) && shell.migration_ready() {
                                    let mut next = (*page).clone();
                                    if next.review.toggle_install_item(&id).is_ok() {
                                        shell.resource_settings.plugins.migration.output =
                                            Output::Mobile(Arc::new(next));
                                        cx.notify();
                                    }
                                }
                            }))
                        }),
                );
            } else {
                row = row.child(self.text(label, 12., self.palette.text));
            }
            pane = pane.child(row.child(self.text(
                format!("{} · {} · {}", item.id, item.slot, item.operation),
                12.,
                self.palette.text,
            )));
        }
        let can_approve = ready && (!install || !review.keep().is_empty());
        let approve = page.clone();
        let reject = page.clone();
        let next = page.clone();
        pane.child(
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .child(
                    self.catalog_text_action(
                        "mobile-approve",
                        self.tr("核对并执行", "Review and apply"),
                        can_approve,
                    )
                    .when(can_approve, |b| {
                        b.on_click(cx.listener(move |shell, _, window, cx| {
                            shell.confirm_mobile_review(approve.clone(), window, cx)
                        }))
                    }),
                )
                .child(
                    self.catalog_text_action(
                        "mobile-reject",
                        self.tr("拒绝申请", "Reject request"),
                        ready,
                    )
                    .when(ready, |b| {
                        b.on_click(cx.listener(move |shell, _, _, cx| {
                            shell.decide_mobile_review(reject.clone(), false, cx)
                        }))
                    }),
                )
                .when(page.more, |row| {
                    row.child(
                        self.catalog_text_action(
                            "mobile-next",
                            self.tr("下一条申请", "Next request"),
                            ready,
                        )
                        .when(ready, |b| {
                            b.on_click(cx.listener(move |shell, _, _, cx| {
                                if shell.current_mobile_page(&next) {
                                    shell.open_mobile_review(Some(next.review.id()), cx);
                                }
                            }))
                        }),
                    )
                }),
        )
    }
}

#[cfg(test)]
#[path = "mobile_review_tests.rs"]
mod tests;
