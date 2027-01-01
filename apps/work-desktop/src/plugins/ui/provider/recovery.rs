//! Opt-in local recovery. The web view never supplies a database key, revision,
//! destination, storage operation or permission. Only the native prompt can arm it.
use super::super::interactive::DesktopCipher;
use super::{
    Context, Instance, PromptButton, PromptLevel, READY, Shell, Store, UiSlot, Window, bridge,
    follow, runtime::ProjectRoot,
};
use gpui::{BackgroundExecutor, Div, div, prelude::*};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    sync::{Arc, Weak},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use work_host::plugins::{InspectorAdmission, VaultCipher};
use work_plugin_api::{Archive, WORKSPACE_RECOVERY};

// Reserve room within the 15 KiB vault document for the record envelope.
const LIMIT: usize = 12 * 1024;
const KEEP: u64 = 7 * 24 * 60 * 60;
const INTERVAL: Duration = Duration::from_secs(2);
fn now() -> Option<u64> {
    Some(SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs())
}
fn allowed(path: &str) -> bool {
    path.len() <= 512
        && bridge::safe_path(path)
        && !path.split('/').any(|s| s.starts_with('.'))
        && !path
            .chars()
            .any(|c| matches!(c,'\u{2028}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
}
#[derive(Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Buffer {
    path: String,
    base: String,
    draft: String,
}
impl Buffer {
    fn valid(&self) -> bool {
        allowed(&self.path)
            && !self.draft.contains('\0')
            && !self.base.contains('\0')
            && serde_json::to_vec(self).is_ok_and(|v| v.len() <= LIMIT)
    }
    fn parse(raw: &str, path: &str) -> Option<Option<Self>> {
        if raw.len() > LIMIT || !allowed(path) {
            return None;
        }
        let val: Value = serde_json::from_str(raw).ok()?;
        if val == json!({"path":path,"clean":true}) {
            return Some(None);
        }
        let b: Self = serde_json::from_str(raw).ok()?;
        (b.path == path && b.valid()).then_some(Some(b))
    }
}
#[derive(Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Saved {
    time: u64,
    buffer: Buffer,
}
impl Saved {
    fn expired(&self, at: u64) -> Option<bool> {
        Some(at.checked_sub(self.time)? >= KEEP)
    }
}
fn record(
    lease: &InspectorAdmission,
    id: &str,
    change: Option<(u64, Option<&Saved>)>,
    cipher: &dyn VaultCipher,
) -> Option<(u64, Option<Saved>)> {
    if let Some((version, value)) = change {
        if value.is_some_and(|v| !v.buffer.valid()) {
            return None;
        }
        let ack = lease
            .workspace_recovery(id, Some(version), value.map(|v| json!(v)), cipher)
            .ok()?;
        if ack["version"].as_u64()? != version + 1 {
            return None;
        }
    }
    let row = lease.workspace_recovery(id, None, None, cipher).ok()?;
    let version = row["version"].as_u64()?;
    let data: Option<Saved> = serde_json::from_value(row.get("value")?.clone()).ok()?;
    if row["found"].as_bool()? != data.is_some()
        || data.as_ref().is_some_and(|v| !v.buffer.valid())
        || change.is_some_and(|(expected, value)| version != expected + 1 || value != data.as_ref())
    {
        return None;
    }
    Some((version, data))
}

// Fixed slots keep the number of encrypted records bounded without a
// plaintext directory of file names. Slot zero retains the existing key.
const SLOTS: usize = 4;
fn slot_identity(project: &str, index: usize) -> Option<String> {
    match index {
        0 => Some(project.to_owned()),
        1..SLOTS => Some(Archive::digest(
            format!("workspace-recovery:{project}:{index}").as_bytes(),
        )),
        _ => None,
    }
}

// A genuinely absent file can be restored as an unnamed copy. Never follow
// links or treat an access error or a non-directory parent as a missing file.
fn missing_original(root: &std::path::Path, path: &str) -> Option<bool> {
    if !allowed(path) {
        return None;
    }
    let mut item = root.to_path_buf();
    let mut parts = path.split('/').peekable();
    while let Some(part) = parts.next() {
        item.push(part);
        match item.symlink_metadata() {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(true),
            Ok(m) if m.is_dir() && parts.peek().is_some() => (),
            Ok(m) if m.is_file() && parts.peek().is_none() => {
                return follow::ordinary_file(root, path).then_some(false);
            }
            _ => return None,
        }
    }
    None
}

#[derive(Default)]
struct Slot {
    ticket: Option<Arc<()>>,
    status: Option<(String, bool)>,
}
impl Slot {
    fn stop(&mut self) {
        self.ticket = None;
        self.status = None;
    }
}
pub(super) struct Recovery {
    identity: String,
    slots: [Slot; SLOTS],
    selected: usize,
    preview: bool,
    binding: (u64, u64),
}
impl Recovery {
    pub(super) fn new(identity: &str) -> Self {
        Self {
            identity: identity.into(),
            slots: Default::default(),
            selected: 0,
            preview: false,
            binding: (0, 0),
        }
    }
    fn stop(&mut self) {
        self.slots.iter_mut().for_each(Slot::stop);
    }
    fn available(&self, index: usize, path: &str) -> bool {
        self.slots
            .iter()
            .enumerate()
            .all(|(i, slot)| i == index || slot.status.as_ref().is_none_or(|(p, _)| p != path))
    }
}
impl Instance {
    pub(super) fn stop_recovery(&mut self) {
        if let Some(r) = &mut self.recovery {
            r.stop();
            if std::mem::take(&mut r.preview) {
                self.view.event(json!({"kind":"recoveryClose"}));
            }
        }
    }
}
#[derive(Clone)]
struct Target {
    slot: usize,
    ticket: Weak<()>,
    revision: u64,
    nav: u64,
    plugin: String,
    digest: String,
    identity: String,
    root: Arc<ProjectRoot>,
}
impl Target {
    fn current<'a>(&self, s: &'a Shell, w: &Window) -> Option<&'a Instance> {
        let a = s.plugin_ui.provider.running.as_ref()?;
        (self.ticket.upgrade().is_some()
            && self.revision == s.desktop_plugins.archives.revision
            && self.nav == s.navigation_revision
            && Arc::ptr_eq(&self.root, &a.service.project)
            && s.provider_selected()
            && s.provider_root(&a.surface) == Some(&a.root)
            && s.provider_granted(&a.surface, &a.digest)
            // Only an already armed stream can follow the same view across
            // windows. All confirmations and previews stay in the workbench.
            && ((s.plugin_panel_visible(UiSlot::InspectorTabs, w) && crate::background::can_animate(w))
                || (a.recovery.as_ref()?.slots[self.slot].status.is_some() && a.view.separate_focus()))
            && a.review.is_none()
            && a.view.state() >= READY)
            .then_some(a)
    }
    async fn grant(
        &self,
        pool: &BackgroundExecutor,
        path: Option<&str>,
    ) -> Option<InspectorAdmission> {
        let target = self.clone();
        let path = path.map(str::to_owned);
        pool.spawn(async move {
            let lease = Store::admit_inspector_call(
                target.revision,
                &target.plugin,
                &target.digest,
                WORKSPACE_RECOVERY,
            )
            .ok()?;
            if !target.root.current()
                || target.ticket.upgrade().is_none()
                || path
                    .is_some_and(|p| !allowed(&p) || !follow::ordinary_file(target.root.path(), &p))
            {
                return None;
            }
            Some(lease)
        })
        .await
    }
    async fn access(
        &self,
        pool: &BackgroundExecutor,
        change: Option<(u64, Option<Saved>)>,
    ) -> Option<(u64, Option<Saved>)> {
        let lease = self
            .grant(
                pool,
                change
                    .as_ref()
                    .and_then(|(_, data)| data.as_ref().map(|v| v.buffer.path.as_str())),
            )
            .await?;
        let target = self.clone();
        pool.spawn(async move {
            if target.ticket.upgrade().is_none() || !target.root.current() {
                return None;
            }
            record(
                &lease,
                &target.identity,
                change.as_ref().map(|(v, data)| (*v, data.as_ref())),
                &DesktopCipher,
            )
        })
        .await
    }
}
impl Shell {
    pub(super) fn invalidate_recovery(&mut self) {
        if let Some(a) = self.plugin_ui.provider.running.as_mut()
            && let Some(r) = a.recovery.as_mut()
            && (r.slots.iter().any(|slot| slot.ticket.is_some()) || r.preview)
            && r.binding
                != (
                    self.navigation_revision,
                    self.desktop_plugins.archives.revision,
                )
        {
            a.stop_recovery();
        }
    }
    pub(super) fn recovery_controls(&self, cx: &Context<Self>) -> Option<Div> {
        let app = self.plugin_ui.provider.running.as_ref()?;
        let r = app.recovery.as_ref()?;
        if app.last_state < READY || app.review.is_some() {
            return None;
        }
        let index = r.selected;
        let slot = &r.slots[index];
        let mut row = div().flex().flex_wrap().items_center().gap_1();
        let active = r.slots.iter().filter(|slot| slot.status.is_some()).count();
        let label = format!(
            "{} {}/{} · {} {}",
            self.tr("切换位置", "Switch slot"),
            index + 1,
            SLOTS,
            active,
            self.tr("个已启用", "active")
        );
        row = row.child(
            self.button("workspace-recovery-next", &label)
                .on_click(cx.listener(move |s, _, _, cx| {
                    if let Some(a) = s.plugin_ui.provider.running.as_mut()
                        && let Some(r) = a.recovery.as_mut()
                        && r.selected == index
                        && !r
                            .slots
                            .iter()
                            .any(|slot| slot.ticket.is_some() && slot.status.is_none())
                    {
                        if std::mem::take(&mut r.preview) {
                            a.view.event(json!({"kind":"recoveryClose"}));
                        }
                        r.selected = (index + 1) % SLOTS;
                        cx.notify();
                    }
                })),
        );
        if let Some((path, saved)) = &slot.status {
            let label = if *saved {
                self.tr("已有加密副本", "Encrypted copy saved")
            } else {
                self.tr("等待修改", "Waiting for edits")
            };
            row = row.child(
                self.text(format!("{label} · {path}"), 12., self.palette.muted)
                    .truncate(),
            );
        }
        let label = if slot.ticket.is_some() {
            self.tr("停止恢复保护", "Stop recovery")
        } else {
            self.tr("本机恢复…", "Local recovery…")
        };
        Some(
            row.child(
                self.button("workspace-recovery", label)
                    .on_click(cx.listener(move |s, _, w, cx| s.manage_recovery(index, w, cx))),
            ),
        )
    }
    fn manage_recovery(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        if !self.provider_selected() {
            return;
        }
        let Some(a) = self.plugin_ui.provider.running.as_mut() else {
            return;
        };
        let Some(r) = a.recovery.as_mut().filter(|r| r.selected == index) else {
            return;
        };
        if std::mem::take(&mut r.preview) {
            a.view.event(json!({"kind":"recoveryClose"}));
        }
        if r.slots[index].ticket.is_some() {
            r.slots[index].stop();
            cx.notify();
            return;
        }
        let ticket = Arc::new(());
        let Some(identity) = a.service.project.recovery_identity(&r.identity) else {
            return;
        };
        let Some(identity) = slot_identity(&identity, index) else {
            return;
        };
        let t = Target {
            slot: index,
            ticket: Arc::downgrade(&ticket),
            nav: self.navigation_revision,
            revision: self.desktop_plugins.archives.revision,
            plugin: a.surface.key.plugin.clone(),
            digest: a.digest.clone(),
            identity,
            root: a.service.project.clone(),
        };
        r.slots[index].ticket = Some(ticket);
        r.binding = (t.nav, t.revision);
        cx.notify();
        let title=self.tr("检查此项目的本机加密恢复副本？满七天的副本将被清除。","Check this project’s encrypted recovery copy? Copies aged seven days or more will be removed.");
        let slot_label = format!(
            "{} {}/{}",
            self.tr("恢复位置", "Recovery slot"),
            index + 1,
            SLOTS
        );
        let answer = w.prompt(
            PromptLevel::Info,
            title,
            Some(&slot_label),
            &[
                PromptButton::cancel(self.tr("取消", "Cancel")),
                PromptButton::new(self.tr("检查", "Check")),
            ],
            cx,
        );
        let pool = cx.background_executor().clone();
        cx.spawn_in(w, async move |shell, cx| {
            let result = if answer.await == Ok(1) {
                t.run(&shell, cx, pool).await
            } else {
                Some(())
            };

            let _ = shell.update_in(cx, |s, w, cx| {
                if t.ticket.upgrade().is_none() {
                    return;
                }
                let alert = result.is_none() && t.current(s, w).is_some();
                if let Some(a) = s.plugin_ui.provider.running.as_mut()
                    && let Some(r) = a.recovery.as_mut()
                {
                    r.slots[index].stop();
                }
                if alert {
                    let title = s.tr(
                        "恢复操作已停止。请检查普通文本文件、大小、权限和钥匙串。",
                        "Recovery stopped. Check the text file, size, permissions and keychain.",
                    );
                    s.show_workbench_notice(title, Duration::from_secs(6), cx);
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Target {
    async fn run(
        &self,
        shell: &gpui::WeakEntity<Shell>,
        cx: &mut gpui::AsyncWindowContext,
        pool: BackgroundExecutor,
    ) -> Option<()> {
        let t = self;
        shell
            .update_in(cx, |s, w, _| t.current(s, w).map(|_| ()))
            .ok()??;
        let (mut version, saved) = t.access(&pool, None).await?;
        if let Some(saved) = saved {
            let path = &saved.buffer.path;
            let expired = saved.expired(now()?)?;
            let action = if expired {
                2
            } else {
                let prompt=shell.update_in(cx,|s,w,cx|{
                            t.current(s,w)?;
                            let title=s.tr("将此恢复副本交给当前工作区预览，或永久删除它？","Send this recovery copy to the current workspace for preview or permanently delete it?");
                            Some(w.prompt(PromptLevel::Warning,title,Some(path),
                                &[PromptButton::cancel(s.tr("保留","Keep")),PromptButton::new(s.tr("预览副本","Preview copy")),PromptButton::new(s.tr("永久删除","Delete permanently"))],cx))
                        }).ok()??;
                prompt.await.ok()?
            };
            if action == 2 {
                shell
                    .update_in(cx, |s, w, _| t.current(s, w).map(|_| ()))
                    .ok()??;
                t.access(&pool, Some((version, None))).await?;
                shell
                    .update_in(cx, |s, w, cx| {
                        t.current(s, w)?;
                        s.show_workbench_notice(
                            s.tr("本机恢复副本已删除。", "Local recovery copy deleted."),
                            Duration::from_secs(4),
                            cx,
                        );
                        Some(())
                    })
                    .ok()??;
            } else if action == 1 {
                let (checked, copy) = t.access(&pool, None).await?;
                if checked != version || copy.as_ref() != Some(&saved) || saved.expired(now()?)? {
                    return None;
                }
                let _grant = t.grant(&pool, None).await?;
                let root = t.root.clone();
                let check = path.clone();
                let missing = pool
                    .spawn(async move {
                        if !root.current() {
                            return None;
                        }
                        missing_original(root.path(), &check)
                    })
                    .await?;
                shell
                    .update_in(cx, |s, w, _| {
                        let a = t.current(s, w)?;
                        if a.view.state() != READY {
                            return None;
                        }
                        let mut event = json!(saved.buffer);
                        event["kind"] = json!("recovery");
                        if missing {
                            event["missing"] = json!(true);
                        }
                        a.view.event(event);
                        s.plugin_ui
                            .provider
                            .running
                            .as_mut()?
                            .recovery
                            .as_mut()?
                            .preview = true;
                        Some(())
                    })
                    .ok()??;
            }
            return Some(());
        }
        let mut path = String::new();
        for _ in 0..2 {
            let lease = t.grant(&pool, None).await?;
            let rx = shell
                .update_in(cx, |s, w, _| Some(t.current(s, w)?.view.recovery("")))
                .ok()??;
            drop(lease);
            let active = bridge::receive(rx, &pool).await?;
            if !path.is_empty() {
                if path != active {
                    return None;
                }
                break;
            }
            path = active;
            drop(t.grant(&pool, Some(&path)).await?);
            let prompt=shell.update_in(cx,|s,w,cx|{
                        let a=t.current(s,w)?;
                        if !a.recovery.as_ref()?.available(t.slot,&path) {return None;}
                        let title=s.tr("仅在本次工作区可见期间，每两秒将此文件的原文和未保存编辑加密保存在本机？共限 12 KiB。停止或保存文件后保留最后一份副本。","While this workspace is visible, encrypt this file’s original and unsaved edits locally every two seconds? 12 KiB combined. The last copy remains after stopping or saving.");
                        Some(w.prompt(PromptLevel::Info,title,Some(&path),
                            &[PromptButton::cancel(s.tr("取消","Cancel")),PromptButton::new(s.tr("启用保护","Enable recovery"))],cx))
                    }).ok()??;
            if prompt.await != Ok(1) {
                return Some(());
            }
        }
        let mut last = None;
        loop {
            let lease = t.grant(&pool, Some(&path)).await?;
            let rx = shell
                .update_in(cx, |s, w, _| Some(t.current(s, w)?.view.recovery(&path)))
                .ok()??;
            drop(lease);
            let raw = bridge::receive(rx, &pool).await?;
            let data = Buffer::parse(&raw, &path)?;
            shell
                .update_in(cx, |s, w, _| t.current(s, w).map(|_| ()))
                .ok()??;
            if let Some(buffer) = data {
                let digest = Archive::digest(raw.as_bytes());
                if last.as_ref() != Some(&digest) {
                    let save = Saved {
                        time: now()?,
                        buffer,
                    };
                    (version, _) = t.access(&pool, Some((version, Some(save)))).await?;
                    last = Some(digest);
                }
            }
            shell
                .update_in(cx, |s, w, cx| {
                    t.current(s, w)?;
                    let r = s.plugin_ui.provider.running.as_mut()?.recovery.as_mut()?;
                    let next = (path.clone(), last.is_some());
                    let slot = &mut r.slots[t.slot];
                    if slot.status.as_ref() != Some(&next) {
                        slot.status = Some(next);
                        cx.notify();
                    }
                    Some(())
                })
                .ok()??;
            pool.timer(INTERVAL).await;
        }
    }
}

#[cfg(test)]
impl Shell {
    // Called only by workspace_zip_registration's child process with a fresh
    // profile. The cryptographic implementation is real, the keyring is not.
    pub(in crate::shell) fn verify_recovery_fixture(
        lease: InspectorAdmission,
        config: &std::path::Path,
        plugin: &str,
    ) {
        use super::super::interactive::mock_cipher;
        let id = Archive::digest(b"checkout");
        let cipher = mock_cipher();
        let saved = Saved {
            time: 123,
            buffer: Buffer {
                path: "recover.txt".into(),
                base: "original text\n".into(),
                draft: "edited before restart\n".into(),
            },
        };
        assert!(matches!(
            record(&lease, &id, None, &cipher),
            Some((0, None))
        ));
        assert!(matches!(
            record(&lease, &id, Some((0, Some(&saved))), &cipher),
            Some((1, Some(_)))
        ));
        let db = config
            .join("plugin-data-v1")
            .join(format!("{}.sqlite", Archive::digest(plugin.as_bytes())));
        let bytes = std::fs::read(db).unwrap();
        let raw = String::from_utf8_lossy(&bytes);
        for marker in ["edited before restart", "original text", "recover.txt"] {
            assert!(!raw.contains(marker));
        }
        assert!(record(&lease, &id, None, &mock_cipher()).is_none());
        assert!(record(&lease, &id, Some((0, None)), &cipher).is_none());
        assert!(record(&lease, &id, Some((0, Some(&saved))), &cipher).is_none());
        let second_id = slot_identity(&id, 1).unwrap();
        let other = Saved {
            time: 124,
            buffer: Buffer {
                path: "other.txt".into(),
                base: "second original".into(),
                draft: "second edit".into(),
            },
        };
        assert!(matches!(
            record(&lease, &second_id, Some((0, Some(&other))), &cipher),
            Some((1, Some(_)))
        ));
        assert!(record(&lease, &id, None, &cipher).unwrap().1 == Some(saved));
        assert!(matches!(
            record(&lease, &id, Some((1, None)), &cipher),
            Some((2, None))
        ));
        assert!(record(&lease, &second_id, None, &cipher).unwrap().1 == Some(other));
        assert!(matches!(
            record(&lease, &second_id, Some((1, None)), &cipher),
            Some((2, None))
        ));
        println!("Verified independent encrypted copies, revisions and per-file deletion");
        println!(
            "Verified encrypted workspace recovery with mock keyring, stale revisions and authenticated readback"
        );
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recovery_only_accepts_one_named_buffer_with_bounded_text() {
        let path = "src/demo.ts";
        assert!(matches!(
            Buffer::parse(&json!({"path":path,"clean":true}).to_string(), path),
            Some(None)
        ));
        let raw = json!({"path":path,"base":"hello","draft":"你好"}).to_string();
        assert!(Buffer::parse(&raw, "other").is_none());
        let saved = Saved {
            time: 123,
            buffer: Buffer::parse(&raw, path).unwrap().unwrap(),
        };
        assert_eq!(saved.expired(122), None);
        assert_eq!(saved.expired(123 + KEEP - 1), Some(false));
        assert_eq!(saved.expired(123 + KEEP), Some(true));
        for name in [
            "../other",
            ".rpi/test",
            "/outside",
            "a/.ssh/config",
            "a/\u{202e}name",
            &"a".repeat(513),
        ] {
            assert!(
                Buffer::parse(&json!({"path":name,"base":"","draft":""}).to_string(), name)
                    .is_none()
            );
        }
        for val in [
            json!({"path":path,"clean":true,"draft":"x"}),
            json!({"path":path,"base":"","draft":"\0"}),
            json!({"path":path,"base":"","draft":"中".repeat(4096)}),
            json!({"path":path,"base":"","draft":"","version":1}),
        ] {
            assert!(Buffer::parse(&val.to_string(), path).is_none());
        }
    }
    #[test]
    fn slots_are_independent_and_keep_the_original_project_partition() {
        let key = Archive::digest(b"project");
        let ids: std::collections::HashSet<_> = (0..SLOTS)
            .map(|i| slot_identity(&key, i).unwrap())
            .collect();
        assert_eq!(ids.len(), SLOTS);
        assert!(ids.contains(&key));
        assert!(slot_identity(&key, SLOTS).is_none());
        let mut state = Recovery::new("project");
        for slot in &mut state.slots {
            slot.ticket = Some(Arc::new(()));
        }
        let pending: Vec<_> = state
            .slots
            .iter()
            .map(|slot| Arc::downgrade(slot.ticket.as_ref().unwrap()))
            .collect();
        state.slots[0].status = Some(("file.rs".into(), false));
        assert!(!state.available(1, "file.rs"));
        assert!(state.available(1, "other.rs"));
        state.slots[0].stop();
        assert!(state.available(1, "file.rs"));
        assert!(pending[0].upgrade().is_none());
        assert!(pending[1..].iter().all(|w| w.upgrade().is_some()));
        state.stop();
        assert!(pending.iter().all(|w| w.upgrade().is_none()));
    }
    #[test]
    fn missing_original_excludes_links_nonfiles_and_paths_outside_the_project() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        std::fs::create_dir(root.join("src")).unwrap();
        std::fs::write(root.join("src/file.rs"), "text").unwrap();
        std::os::unix::fs::symlink("src", root.join("link")).unwrap();
        std::os::unix::fs::symlink("absent", root.join("dangling")).unwrap();
        assert_eq!(missing_original(&root, "src/file.rs"), Some(false));
        for bad in [
            "src",
            "src/file.rs/other",
            "../other",
            "link/missing",
            "dangling",
            ".env",
            "/other",
        ] {
            assert_eq!(missing_original(&root, bad), None, "{bad}");
        }
        std::fs::rename(root.join("src/file.rs"), root.join("moved.rs")).unwrap();
        for path in ["src/file.rs", "removed/file.rs"] {
            assert_eq!(missing_original(&root, path), Some(true));
        }
    }
    #[test]
    fn stopping_invalidates_old_recovery_callbacks_and_replaced_roots() {
        let mut state = Recovery::new("example");
        state.slots[0].ticket = Some(Arc::new(()));
        let old = Arc::downgrade(state.slots[0].ticket.as_ref().unwrap());
        state.stop();
        state.slots[0].ticket = Some(Arc::new(()));
        assert!(old.upgrade().is_none());
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("root");
        std::fs::create_dir(&path).unwrap();
        let root = ProjectRoot::capture(&path).unwrap();
        let first = root.recovery_identity("example").unwrap();
        assert_ne!(first, root.recovery_identity("other").unwrap());
        std::fs::rename(&path, tmp.path().join("old")).unwrap();
        std::fs::create_dir(&path).unwrap();
        assert!(!root.current());
        assert_ne!(
            first,
            ProjectRoot::capture(&path)
                .unwrap()
                .recovery_identity("example")
                .unwrap()
        );
    }
}
