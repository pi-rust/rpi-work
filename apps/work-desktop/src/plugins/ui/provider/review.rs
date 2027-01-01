//! User-initiated review of one recorded file. The provider cannot supply edits.
mod patch;
pub(super) mod peers;
mod planned;
mod prompt;
pub(super) mod snapshot;
use self::patch::{Decision, Plan};
use super::{
    Binding, Context, Div, Instance, PromptButton, PromptLevel, READY, Shell, Store, UiScope,
    UiSlot, Window, bridge, follow, view::Request,
};
use crate::{
    data::Node,
    shell::{
        project_files::{Contents, Route},
        tool_preview::MAX_PATCH_BYTES,
    },
};
use gpui::{div, prelude::*};
use std::{
    path::Path,
    rc::Rc,
    time::{Duration, Instant},
};
use uuid::Uuid;
use work_core::api::ProjectFileSave;
use work_plugin_api::{Archive, WORKSPACE_REVIEW};

#[derive(Clone)]
struct Target {
    planned: bool,
    session: Binding,
    nav: u64,
    generation: u64,
    revision: u64,
    started: Instant,
    node: Node,
    root: String,
    project: String,
    path: String,
    plugin: String,
    digest: String,
}
impl Target {
    fn current(&self, shell: &Shell) -> bool {
        self.nav == shell.navigation_revision
            && shell.runtime.frame.as_ref().is_some_and(|f| {
                f.projection.generation == self.generation
                    && f.projection.connection == work_core::ConnectionState::Online
                    && self.session.session.as_deref() == Some(&f.session_id)
            })
            && self.revision == shell.desktop_plugins.archives.revision
            && shell
                .node
                .as_ref()
                .is_some_and(|node| node.same_connection(&self.node))
            && shell.plugin_binding(UiScope::Session).as_ref() == Some(&self.session)
            && shell
                .plugin_ui
                .provider
                .running
                .as_ref()
                .is_some_and(|app| app.started == self.started && app.digest == self.digest)
    }
    fn ready(&self, shell: &Shell, window: &Window) -> bool {
        self.current(shell)
            && shell.runtime.frame.as_ref().is_some_and(snapshot::idle)
            && shell.workspace_review_available()
            && shell.plugin_panel_visible(UiSlot::InspectorTabs, window)
            && shell
                .plugin_ui
                .provider
                .running
                .as_ref()
                .is_some_and(|app| app.view.state() == READY)
            && !shell
                .retained_edits()
                .any(|(e, _)| e.id.project == self.project && e.id.path == self.path)
    }
    fn actionable(&self, shell: &Shell, window: &Window, ticket: Uuid) -> bool {
        self.ready(shell, window)
            && shell
                .plugin_ui
                .provider
                .running
                .as_ref()
                .is_some_and(|a| a.peer_clear(ticket))
    }
    fn authorize(&self) -> Option<work_host::plugins::InspectorAdmission> {
        Store::admit_inspector_call(self.revision, &self.plugin, &self.digest, WORKSPACE_REVIEW)
            .ok()
    }
    fn admit(&self) -> Option<work_host::plugins::InspectorAdmission> {
        let grant = self.authorize()?;
        follow::ordinary_file(Path::new(&self.root), &self.path).then_some(grant)
    }
    fn save_request(&self, expected: &str, proposed: &str) -> ProjectFileSave {
        ProjectFileSave {
            path: self.path.clone(),
            expected_sha256: Archive::digest(expected.as_bytes()),
            content: proposed.to_owned(),
        }
    }
    async fn read(&self) -> Option<String> {
        match self
            .node
            .read_project(self.project.clone(), Route::Source(self.path.clone()))
            .await
            .ok()?
            .ok()?
        {
            Contents::Source(file) if file.path == self.path => Some(file.content),
            _ => None,
        }
    }
}

pub(super) struct Review {
    peers: peers::Watch,
    target: Target,
    plan: Plan,
    ticket: Uuid,
    busy: bool,
}
impl Instance {
    pub(super) fn close_review(&mut self) {
        self.finish_review(false);
    }
    fn finish_review(&mut self, stale: bool) {
        if let Some(old) = self.review.take() {
            self.view
                .event(serde_json::json!({"kind":"reviewClose","ticket":old.ticket.to_string(),"stale":stale}));
        }
    }
    fn display_review(&self) {
        let Some(review) = self.review.as_ref() else {
            return;
        };
        let Some(block) = review.plan.pending() else {
            return;
        };
        self.view.event(
            serde_json::json!({"kind":"review", "verifiedSnapshots":true, "ticket":review.ticket.to_string(),
            "path":review.target.path,"line":review.plan.line(block),"absentBefore":review.target.planned,
            "before":review.plan.render(None,true),"after":review.plan.render(None,false)}),
        );
    }
}

impl Shell {
    pub(in crate::shell) fn workspace_review_available(&self) -> bool {
        self.provider_selected()
            && self.plugin_ui.provider.running.as_ref().is_some_and(|app| {
                app.can_review
                    && app.last_state == READY
                    && self.provider_root(&app.surface) == Some(&app.root)
                    && self.provider_granted(&app.surface, &app.digest)
            })
            && self
                .session
                .and_then(|id| self.snapshot.sessions.get(id))
                .is_some_and(|s| s.visible() && !s.project_removed)
    }
    pub(super) fn invalidate_review(&mut self) {
        if self
            .plugin_ui
            .provider
            .running
            .as_ref()
            .and_then(|a| a.conflict.as_ref())
            .is_some_and(|n| !n.target.current(self))
            && let Some(app) = self.plugin_ui.provider.running.as_mut()
        {
            app.conflict = None;
        }
        if self.plugin_ui.provider.running.as_ref().is_some_and(|app| {
            app.captures.iter().any(|c| {
                !c.target.current(self)
                    || self
                        .runtime
                        .frame
                        .as_ref()
                        .is_none_or(|f| !c.valid_frame(f))
            })
        }) && let Some(app) = self.plugin_ui.provider.running.as_mut()
        {
            app.captures.clear();
        }
        if self
            .plugin_ui
            .provider
            .running
            .as_ref()
            .and_then(|app| app.review.as_ref())
            .is_some_and(|r| {
                !r.target.current(self) || !self.runtime.frame.as_ref().is_some_and(snapshot::idle)
            })
            && let Some(app) = self.plugin_ui.provider.running.as_mut()
        {
            app.close_review();
        }
    }
    fn review_warning(&mut self, cx: &mut Context<Self>) {
        self.show_workbench_notice(self.tr("无法核对文件、补丁或授权。请检查磁盘内容和未保存的编辑，使用原始差异查看。", "Cannot verify file, patch or access. Check disk and unsaved edits, then use the recorded diff."),Duration::from_secs(6),cx);
    }
    pub(in crate::shell) fn open_workspace_review(
        &mut self,
        raw: &str,
        patches: &[Rc<str>],
        calls: &[String],
        recorded: Uuid,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(app) = self.plugin_ui.provider.running.as_ref() else {
            return;
        };
        let Some(capture) = app
            .captures
            .iter()
            .find(|c| c.ticket == recorded)
            .filter(|_| self.workspace_recorded(raw, calls) == Some(recorded))
        else {
            return;
        };
        let Some((ticket, before, after)) = capture.pair() else {
            return;
        };
        let target = capture.target.clone();
        let current = move |s: &Shell, w: &Window, t: &Target| {
            t.actionable(s, w, ticket)
                && s.plugin_ui.provider.running.as_ref().is_some_and(|a| {
                    a.review.is_none() && a.captures.iter().any(|c| c.ticket == ticket)
                })
        };
        if !current(self, window, &target)
            || app.review.is_some()
            || patches.is_empty()
            || patches.len() != calls.len()
            || patches.len() > 32
            || patches.iter().map(|p| p.len()).sum::<usize>() > MAX_PATCH_BYTES
            || !bridge::safe_path(&target.path)
            || !(raw == target.path || Path::new(&target.root).join(&target.path) == Path::new(raw))
        {
            self.review_warning(cx);
            return;
        }
        let label = raw.to_owned();
        let patches: Vec<_> = patches.iter().map(ToString::to_string).collect();
        let answer = window.prompt(
            PromptLevel::Info,
            self.tr(
                "允许当前工作区查看此文件及本轮改动？",
                "Share this file and the recorded turn changes with this workspace?",
            ),
            Some(&target.path),
            &[
                PromptButton::ok(self.tr("只读对比", "Compare")),
                PromptButton::cancel(self.tr("取消", "Cancel")),
            ],
            cx,
        );
        let pool = cx.background_executor().clone();
        cx.spawn_in(window, async move |shell, cx| {
            if answer.await != Ok(0) {
                return;
            }
            let guard = target.clone();
            let grant = pool.spawn(async move { guard.admit() }).await;
            let Ok(Ok(true)) = cx.update(|w, cx| shell.update(cx, |s, _| current(s, w, &target)))
            else {
                return;
            };
            let text = if grant.is_some() {
                target.read().await
            } else {
                None
            };
            drop(grant);
            let guard = target.clone();
            let result = pool
                .spawn(async move {
                    let plan = snapshot::checked_plan(&label, &before, &after, &text?, &patches)?;
                    if guard.planned && (!before.is_empty() || plan.len() != 1) {
                        return None;
                    }
                    Some((plan, guard.admit()?))
                })
                .await;
            let _ = cx.update(|window, cx| {
                shell.update(cx, |s, cx| {
                    if !current(s, window, &target) {
                        return;
                    }
                    let Some((plan, _guard)) = result else {
                        s.review_warning(cx);
                        return;
                    };
                    let Some(app) = s.plugin_ui.provider.running.as_mut() else {
                        return;
                    };
                    if app.review.is_some() {
                        return;
                    }
                    app.follow = None;
                    let Some(index) = app.captures.iter().position(|c| c.ticket == ticket) else {
                        return;
                    };
                    let capture = app.captures.remove(index);
                    app.review = Some(Review {
                        peers: capture.peers,
                        target,
                        plan,
                        ticket: Uuid::new_v4(),
                        busy: false,
                    });
                    app.display_review();
                    cx.notify();
                })
            });
        })
        .detach();
    }

    pub(super) fn review_controls(&self, cx: &Context<Self>) -> Option<Div> {
        let app = self.plugin_ui.provider.running.as_ref()?;
        let review = app.review.as_ref()?;
        if review.peers.pending() {
            return Some(
                div().child(
                    self.button(
                        "workspace-close-paused",
                        self.tr("关闭审核", "Close review"),
                    )
                    .on_click(cx.listener(|s, _, _, cx| {
                        if let Some(app) = s.plugin_ui.provider.running.as_mut() {
                            app.close_review();
                            cx.notify();
                        }
                    })),
                ),
            );
        }
        let at = review.plan.pending()?;
        let mut row = div().flex().flex_wrap().items_center().gap_1().child(
            self.text(
                format!(
                    "{}  {}/{} · L{}",
                    review.target.path,
                    at + 1,
                    review.plan.len(),
                    review.plan.line(at)
                ),
                12.,
                self.palette.muted,
            )
            .truncate(),
        );
        if review.busy {
            return Some(row.child(self.text(
                self.tr("正在核对…", "Checking…"),
                12.,
                self.palette.muted,
            )));
        }
        for (id, zh, en, whole, undo) in [
            ("keep", "保留此块", "Keep block", false, false),
            ("undo", "撤销此块…", "Undo block…", false, true),
            ("keep-all", "保留剩余", "Keep remaining", true, false),
            ("undo-all", "撤销剩余…", "Undo remaining…", true, true),
        ] {
            if whole && at + 1 == review.plan.len() {
                continue;
            }
            let (zh, en) = if review.target.planned {
                if undo {
                    ("移到备份…", "Move to backup…")
                } else {
                    ("保留文件", "Keep file")
                }
            } else {
                (zh, en)
            };
            let ticket = review.ticket;
            row = row.child(
                self.button(
                    gpui::SharedString::from(format!("workspace-review-{id}")),
                    self.tr(zh, en),
                )
                .on_click(
                    cx.listener(move |s, _, w, cx| s.review_decision(ticket, whole, undo, w, cx)),
                ),
            );
        }
        Some(
            row.child(
                self.button(
                    "workspace-review-close",
                    self.tr("关闭审核", "Close review"),
                )
                .on_click(cx.listener(|s, _, _, cx| {
                    if let Some(app) = s.plugin_ui.provider.running.as_mut() {
                        app.close_review();
                        cx.notify();
                    }
                })),
            ),
        )
    }

    fn review_decision(
        &mut self,
        ticket: Uuid,
        whole: bool,
        undo: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(app) = self.plugin_ui.provider.running.as_ref() else {
            return;
        };
        let Some(r) = app
            .review
            .as_ref()
            .filter(|r| r.ticket == ticket && !r.busy)
        else {
            return;
        };
        if !r.target.actionable(self, window, ticket) {
            self.review_warning(cx);
            return;
        }
        let Some(at) = r.plan.pending() else { return };
        let part = (!whole).then_some(at);
        let target = r.target.clone();
        let expected = r.plan.render(None, false);
        let proposed = r.plan.render(part, undo);
        if target.planned
            && undo
            && (!target.backup_available(self) || !proposed.is_empty() || r.plan.len() != 1)
        {
            self.review_warning(cx);
            return;
        }
        let answer = undo.then(|| {
            let path = target.backup().map_or_else(
                || target.path.clone(),
                |dest| format!("{} → {}", target.path, dest.path),
            );
            let label = format!("{}\n{}", path, r.plan.preview(part));
            window.prompt(
                PromptLevel::Warning,
                if target.planned {
                    self.tr("预登记时原路径不存在。将当前文件移动到同目录备份？不会覆盖已有文件。", "This path was absent when recorded. Move the current file to a backup in the same folder? Existing files will not be replaced.")
                } else if whole {
                    self.tr(
                        "撤销剩余改动并写入磁盘？",
                        "Undo all remaining changes on disk?",
                    )
                } else {
                    self.tr("撤销当前块并写入磁盘？", "Undo this block on disk?")
                },
                Some(&label),
                &[
                    PromptButton::cancel(self.tr("取消", "Cancel")),
                    PromptButton::ok(if target.planned {
                        self.tr("确认移动", "Confirm move")
                    } else {
                        self.tr("确认撤销", "Confirm undo")
                    }),
                ],
                cx,
            )
        });
        let pool = cx.background_executor().clone();
        cx.spawn_in(window, async move |shell, cx| {
            if let Some(answer) = answer
                && answer.await != Ok(1)
            {
                return;
            }
            let Ok(Ok(Some(rx))) = cx.update(|w, cx| {
                shell.update(cx, |s, _| {
                    let app = s.plugin_ui.provider.running.as_ref()?;
                    let r = app.review.as_ref()?;
                    (r.ticket == ticket && !r.busy && target.actionable(s, w, ticket))
                        .then(|| app.view.read(Request::Review))
                })
            }) else {
                return;
            };
            let active = bridge::receive(rx, &pool).await;
            let owner = target.clone();
            let admission = pool
                .spawn(async move {
                    let grant = owner.admit()?;
                    if owner.planned && undo && !owner.backup()?.missing_leaf() {
                        return None;
                    }
                    Some(grant)
                })
                .await;
            let Ok(Ok(true)) = cx.update(|w, cx| {
                shell.update(cx, |s, cx| {
                    if !target.actionable(s, w, ticket)
                        || admission.is_none()
                        || active.as_deref() != Some(ticket.to_string().as_str())
                    {
                        s.review_warning(cx);
                        return false;
                    }
                    let Some(r) = s
                        .plugin_ui
                        .provider
                        .running
                        .as_mut()
                        .and_then(|app| app.review.as_mut())
                        .filter(|r| r.ticket == ticket && !r.busy)
                    else {
                        return false;
                    };
                    r.busy = true;
                    cx.notify();
                    true
                })
            }) else {
                return;
            };
            let valid = target.read().await.as_ref() == Some(&expected);
            let write = if valid && undo {
                cx.update(|w, cx| {
                    shell.update(cx, |s, _| {
                        let current = s.plugin_ui.provider.running.as_ref()?.review.as_ref()?;
                        if current.ticket != ticket || !target.actionable(s, w, ticket) {
                            return None;
                        }
                        if target.planned {
                            if !target.backup_available(s) {
                                return None;
                            }
                            return Some(target.node.mutate_project_file(
                                target.project.clone(),
                                target.move_request(&expected)?,
                            ));
                        }
                        Some(target.node.save_project_file(
                            target.project.clone(),
                            target.save_request(&expected, &proposed),
                        ))
                    })
                })
                .ok()
                .and_then(Result::ok)
                .flatten()
            } else {
                None
            };
            let success = match write {
                Some(work) if target.planned => {
                    if !matches!(work.await, Ok(Ok(()))) {
                        false
                    } else {
                        let moved = target.clone();
                        pool.spawn(async move { moved.verify_move(&expected).await })
                            .await
                    }
                }
                Some(work) => {
                    matches!(work.await, Ok(Ok(())))
                        && target.read().await.as_ref() == Some(&proposed)
                }
                None => valid && !undo,
            };
            drop(admission);
            let _ = cx.update(|_, cx| {
                shell.update(cx, |s, cx| {
                    if !target.current(s) {
                        return;
                    }
                    let Some(app) = s.plugin_ui.provider.running.as_mut() else {
                        return;
                    };
                    let Some(r) = app.review.as_mut().filter(|r| r.ticket == ticket) else {
                        return;
                    };
                    if !success {
                        app.close_review();
                        s.review_warning(cx);
                        cx.notify();
                        return;
                    }
                    r.plan
                        .decide(part, if undo { Decision::Undo } else { Decision::Keep });
                    if r.plan.pending().is_none() {
                        app.close_review();
                    } else {
                        r.ticket = Uuid::new_v4();
                        r.busy = false;
                        app.display_review();
                    }
                    if undo {
                        s.request_changes_refresh();
                    }
                    cx.notify();
                })
            });
        })
        .detach();
    }
}

#[cfg(all(test, feature = "ui-tests"))]
mod tests {
    use super::*;
    #[test]
    fn selected_block_uses_the_reviewed_digest_and_reads_back_from_the_local_node() {
        let dir = tempfile::tempdir().unwrap();
        let node = Node::share_test_node(dir.path());
        let root = dir.path().join("sample");
        std::fs::create_dir(&root).unwrap();
        let file = root.join("demo.txt");
        let disk = "new\nunchanged\nsecond\n";
        std::fs::write(&file, disk).unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let project=node.resource_client().create_project("sample",root.to_str(),false).await.unwrap();
            let target=Target{planned:false,session:Binding{node:"local".into(),project:Some(project.id.clone()),session:Some("sample".into()),scope:UiScope::Session},nav:1,generation:0, revision:1,started:Instant::now(),node:node.clone(),root:root.to_string_lossy().into_owned(),project:project.id,path:"demo.txt".into(),plugin:"test".into(),digest:"0".repeat(64)};
            let patch="--- demo.txt\n+++ demo.txt\n@@ -1,3 +1,3 @@\n-old\n+new\n unchanged\n-first\n+second\n";
            let text=target.read().await.unwrap();
            let snapshot="old\nunchanged\nfirst\n";
            std::fs::write(&file,snapshot).unwrap();
            let original=target.read().await.unwrap();
            std::fs::write(&file,disk).unwrap();
            let end=target.read().await.unwrap();
            let plan=snapshot::checked_plan(&target.path,&original,&end,&text,&[patch.to_owned()]).unwrap();
            let expected=plan.render(None,false);
            let proposed=plan.render(Some(0),true);
            let save=||node.save_project_file(target.project.clone(),target.save_request(&expected,&proposed));
            std::fs::write(&file,"another writer\n").unwrap();
            assert!(save().await.unwrap().is_err());
            assert_eq!(std::fs::read_to_string(&file).unwrap(),"another writer\n");
            std::fs::write(&file,disk).unwrap();
            save().await.unwrap().unwrap();
            assert_eq!(target.read().await.as_deref(),Some("old\nunchanged\nsecond\n"));
            assert_eq!(std::fs::read_to_string(&file).unwrap(),proposed);
            // A pre-existing empty file must remain an ordinary file after undo.
            std::fs::write(&file, "").unwrap();
            let empty = target.read().await.unwrap();
            assert!(empty.is_empty());
            let added = "--- demo.txt\n+++ demo.txt\n@@ -0,0 +1 @@\n+added\n".to_owned();
            std::fs::write(&file, "added\n").unwrap();
            let changed = target.read().await.unwrap();
            let plan = snapshot::checked_plan(&target.path,&empty,&changed,&changed,&[added]).unwrap();
            let undo = || node.save_project_file(target.project.clone(),target.save_request(&changed,&plan.render(None,true)));
            std::fs::write(&file, "changed during review").unwrap();
            assert!(undo().await.unwrap().is_err());
            assert_eq!(target.read().await.as_deref(), Some("changed during review"));
            std::fs::write(&file, &changed).unwrap();
            undo().await.unwrap().unwrap();
            assert!(file.is_file());
            assert_eq!(target.read().await.as_deref(), Some(""));
            assert_eq!(std::fs::metadata(&file).unwrap().len(),0);
        });
    }
}
