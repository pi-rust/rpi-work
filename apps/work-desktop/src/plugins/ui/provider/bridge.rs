//! Typed, host-initiated workspace requests. No JS-callable desktop dispatcher.
use super::{Instance, READY, Shell, Store, UiSlot, WATCH, view::Request};
use futures_util::future::{Either, select};
use gpui::{Context, PromptButton, PromptLevel, Window};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};
use tokio::sync::oneshot::Receiver;

pub(super) const READ: &str = "desktop.storage.get";
pub(super) const WRITE: &str = "desktop.storage.set";
pub(super) const DRAFT: &str = "desktop.insertDraft";
const MAX_FILES: usize = 16;
const MAX_SNAPSHOT: usize = 15 * 1024;
const MAX_DRAFT: usize = 4096;
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(3);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    files: Vec<String>,
    active: Option<String>,
    line: Option<u32>,
    sizes: BTreeMap<String, u32>,
    visible: BTreeMap<String, String>,
    display: Option<Display>,
    split: Option<Split>,
}

// Groups contain indexes into the existing file allowlist. Anchors point
// strictly backwards, so no recursion, cycles or native view IDs are needed.
const MAX_GROUPS: usize = 4;
const MAX_TABS: usize = 32;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Split {
    groups: Vec<Group>,
    current: usize,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Group {
    tabs: Vec<usize>,
    selected: usize,
    anchor: Option<usize>,
    edge: Option<Edge>,
    percent: Option<u8>,
}
#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Edge {
    Right,
    Bottom,
}
impl Split {
    fn valid(&self, files: &[String], active: Option<&str>) -> bool {
        if !(2..=MAX_GROUPS).contains(&self.groups.len())
            || self.groups.iter().map(|g| g.tabs.len()).sum::<usize>() > MAX_TABS
            || files
                .iter()
                .enumerate()
                .any(|(i, file)| files[..i].contains(file))
        {
            return false;
        }
        let mut seen = vec![false; files.len()];
        for (i, g) in self.groups.iter().enumerate() {
            match (i, g.anchor, g.edge.as_ref(), g.percent) {
                (0, None, None, None) => (),
                (_, Some(anchor), Some(_), Some(1..=99)) if anchor < i => (),
                _ => return false,
            }
            if !g.tabs.contains(&g.selected) {
                return false;
            }
            for (n, &tab) in g.tabs.iter().enumerate() {
                if tab >= files.len() || g.tabs[..n].contains(&tab) {
                    return false;
                }
                seen[tab] = true;
            }
        }
        seen.iter().all(|&v| v)
            && self
                .groups
                .get(self.current)
                .is_some_and(|g| Some(files[g.selected].as_str()) == active)
    }
}

// Providers define preset IDs. Do not accept a settings tree, free text,
// arbitrary shortcut sequences or filesystem font paths in layout storage.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Display {
    font: Option<String>,
    size: Option<u8>,
    zoom: Option<u16>,
    keymap: Option<String>,
}
impl Display {
    fn valid(&self) -> bool {
        let preset = |s: &String| {
            !s.is_empty()
                && s.len() <= 40
                && s.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        };
        self.font.as_ref().is_none_or(preset)
            && self.keymap.as_ref().is_none_or(preset)
            && self.size.is_none_or(|n| (6..=72).contains(&n))
            && self.zoom.is_none_or(|n| (50..=300).contains(&n))
    }
}
pub(super) fn safe_path(path: &str) -> bool {
    crate::data::plugin_project::visible(path)
        && !path
            .split('/')
            .any(|s| matches!(s.to_ascii_lowercase().as_str(), ".ssh" | ".gnupg"))
}
fn valid_snapshot(value: &Value) -> bool {
    let Ok(s) = serde_json::from_value::<Snapshot>(value.clone()) else {
        return false;
    };
    s.display.as_ref().is_none_or(Display::valid)
        && s.files.len() <= MAX_FILES
        && s.split
            .as_ref()
            .is_none_or(|split| split.valid(&s.files, s.active.as_deref()))
        && s.files.iter().all(|p| safe_path(p))
        && s.active.is_none_or(|p| s.files.contains(&p))
        && s.line != Some(0)
        && s.sizes.len() <= 3
        && s.sizes.iter().all(|(k, v)| {
            matches!(k.as_str(), "left" | "right" | "bottom") && (1..=8192).contains(v)
        })
        && s.visible.len() <= 6
        && s.visible.iter().all(|(k, v)| {
            matches!(
                k.as_str(),
                "left" | "right" | "bottom" | "left-split" | "right-split" | "bottom-split"
            ) && !v.is_empty()
                && v.len() <= 80
                && v.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b))
        })
}
pub(super) fn confirms_file(raw: &str, path: &str) -> bool {
    if raw.len() > MAX_SNAPSHOT || path.split('/').any(|s| s.starts_with('.')) {
        return false;
    }
    serde_json::from_str::<Value>(raw)
        .is_ok_and(|v| valid_snapshot(&v) && v["active"].as_str() == Some(path))
}
fn draft_text(text: &str) -> bool {
    !text.trim().is_empty()
        && text.len() <= MAX_DRAFT
        && !text
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\r' | '\n' | '\t'))
}
// The page can propose only project-relative names. The host formats the
// references, and revalidates the same paths again after native approval.
fn dropped_paths(root: &std::path::Path, raw: &str) -> Option<String> {
    if raw.len() > MAX_DRAFT {
        return None;
    }
    let paths: Vec<String> = serde_json::from_str(raw).ok()?;
    if !(1..=MAX_FILES).contains(&paths.len()) {
        return None;
    }
    let mut lines = Vec::new();
    for (i, path) in paths.iter().enumerate() {
        if paths[..i].contains(path)
            || path.trim() != path
            || path.chars().any(char::is_control)
            || !super::follow::ordinary_file(root, path)
        {
            return None;
        }
        lines.push(format!("@{path}"));
    }
    let text = lines.join("\n");
    draft_text(&text).then_some(text)
}

pub(super) async fn receive(
    rx: Receiver<Option<String>>,
    pool: &gpui::BackgroundExecutor,
) -> Option<String> {
    match select(rx, pool.timer(RESPONSE_TIMEOUT)).await {
        Either::Left((Ok(value), _)) => value,
        _ => None,
    }
}

#[derive(Clone)]
pub(super) struct Resume {
    key: String,
    previous: Value,
}
impl Resume {
    pub(super) fn load(revision: u64, id: &str, digest: &str, identity: &[u8]) -> Option<Self> {
        let key = format!(
            "workspace-v1-{}",
            work_plugin_api::Archive::digest(identity)
        );
        let value = Store::admit_inspector_call(revision, id, digest, READ)
            .ok()?
            .storage(json!({"key":key}))
            .ok()?;
        let previous = value.get("value")?.clone();
        (previous.is_null() || valid_snapshot(&previous)).then_some(Self { key, previous })
    }
    fn save(&self, revision: u64, id: &str, digest: &str, value: &Value) -> Result<(), String> {
        let _read = Store::admit_inspector_call(revision, id, digest, READ)?;
        Store::admit_inspector_call(revision, id, digest, WRITE)?.store_snapshot(
            &self.key,
            &self.previous,
            value,
        )
    }
}
impl Instance {
    pub(super) fn sync_context(&mut self, locale: &'static str, dark: bool, state: i32) {
        if state < READY || self.appearance == Some((locale, dark)) {
            return;
        }
        let mut context = json!({"locale":locale,"theme":if dark{"dark"}else{"light"}});
        if self.appearance.is_none()
            && let Some(resume) = &self.resume
        {
            context["resume"] = resume.previous.clone();
        }
        self.view.context(&context);
        self.appearance = Some((locale, dark));
    }
}

impl Shell {
    pub(super) fn watch_layout(&self, started: Instant, cx: &mut Context<Self>) -> gpui::Task<()> {
        let pool = cx.background_executor().clone();
        cx.spawn(async move |shell, cx| {
            loop {
                pool.timer(WATCH).await;
                let request = shell.update(cx, |s, _| {
                    let app = s.plugin_ui.provider.running.as_ref()?;
                    if app.started != started || app.appearance.is_none() || app.last_state < READY
                        || !s.provider_selected() || s.provider_root(&app.surface) != Some(&app.root) {
                        return None;
                    }
                    let resume = app.resume.clone()?;
                    Some((app.view.read(Request::Snapshot), resume, s.desktop_plugins.archives.revision,
                          app.surface.key.plugin.clone(), app.digest.clone()))
                });
                let Ok(request) = request else { break };
                let Some((rx, resume, revision, id, digest)) = request else { continue };
                let Some(raw) = receive(rx, &pool).await else { continue };
                if raw.len() > MAX_SNAPSHOT { continue; }
                let Ok(value) = serde_json::from_str::<Value>(&raw) else { continue };
                if !valid_snapshot(&value) {continue;}
                let _=shell.update(cx, |s,cx| {
                    if !s.provider_selected() || s.desktop_plugins.archives.revision!=revision {return;}
                    let Some(app)=s.plugin_ui.provider.running.as_mut().filter(|a|a.started==started && a.can_review && a.resume.is_some()) else{return};
                    let active=value.get("active").and_then(Value::as_str).filter(|p|!p.split('/').any(|part|part.starts_with('.')));
                    if app.active_file.as_deref()!=active {
                        app.active_file=active.map(str::to_owned);
                        cx.notify();
                    }
                });
                if value == resume.previous {continue;}
                let current = shell.update(cx, |s, _| {
                    s.plugin_ui.provider.running.as_ref().is_some_and(|app| {
                        app.started == started && s.provider_root(&app.surface) == Some(&app.root)
                            && s.desktop_plugins.archives.revision == revision
                    })
                });
                if !matches!(current, Ok(true)) { continue; }
                let saved = pool.spawn(async move {
                    resume.save(revision, &id, &digest, &value).map(|()| value)
                }).await;
                let _ = shell.update(cx, |s, cx| {
                    let Some(app) = s.plugin_ui.provider.running.as_mut().filter(|app| app.started == started)
                        else { return };
                    if let Ok(next) = saved {
                        if let Some(resume) = &mut app.resume { resume.previous = next; }
                    } else {
                        app.resume = None;
                        app.active_file = None;
                        app.captures.clear();
                        let notice = s.tr(
                            "工作区布局已变化或无法保存，已保留原记录。",
                            "Workspace state changed or could not be saved. The prior snapshot was retained.",
                        );
                        s.show_workbench_notice(notice, Duration::from_secs(5), cx);
                    }
                });
            }
        })
    }

    pub(super) fn workspace_excerpt(
        &mut self,
        kind: Request,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(app) = self.plugin_ui.provider.running.as_ref() else {
            return;
        };
        if !app.drafts
            || !self.provider_selected()
            || !self.plugin_panel_visible(UiSlot::InspectorTabs, window)
            || app.view.state() < READY
        {
            return;
        }
        let (started, rev, nav) = (
            app.started,
            self.desktop_plugins.archives.revision,
            self.navigation_revision,
        );
        let (plugin, digest) = (app.surface.key.plugin.clone(), app.digest.clone());
        let Some(session) = self.plugin_binding(work_plugin_api::UiScope::Session) else {
            self.show_workbench_notice(
                self.tr(
                    "请先选择当前项目的会话。",
                    "Select a conversation in this project first.",
                ),
                RESPONSE_TIMEOUT,
                cx,
            );
            return;
        };
        let drop_root = matches!(kind, Request::DroppedPaths).then(|| app.root.clone());
        let is_drop = drop_root.is_some();
        let epoch = app.draft_epoch.clone();
        let rx = app.view.read(kind);
        let pool = cx.background_executor().clone();
        cx.spawn_in(window, async move |shell, cx| {
            let current = |s: &Shell, w: &Window| {
                (!is_drop || s.workspace_drop_bounds().is_some())
                    && s.navigation_revision == nav && s.desktop_plugins.archives.revision == rev
                    && s.plugin_binding(work_plugin_api::UiScope::Session).as_ref() == Some(&session)
                    && s.provider_selected() && s.plugin_panel_visible(UiSlot::InspectorTabs, w)
                    && s.plugin_ui.provider.running.as_ref().is_some_and(|app| {
                        app.started == started && app.drafts && std::sync::Arc::ptr_eq(&app.draft_epoch, &epoch)
                            && (!is_drop || app.draft_navigation == Some(nav))
                            && s.provider_root(&app.surface) == Some(&app.root)
                    })
            };
            let result = receive(rx, &pool).await;
            let (result, paths) = if let Some(root) = drop_root {
                let Some(raw) = result else {return};
                let check = (root.clone(),raw.clone(),plugin.clone(),digest.clone());
                let Some(text) = pool.spawn(async move {
                    let (root, raw, plugin, digest) = check;
                    let _guard = Store::admit_inspector_call(rev, &plugin, &digest, DRAFT).ok()?;
                    dropped_paths(std::path::Path::new(&root), &raw)
                }).await else {return};
                (Some(text),Some((root,raw)))
            } else { (result,None) };
            let prompt = cx.update(|window, cx| {
                shell.update(cx, |s, cx| {
                    if !current(s, window) { return None; }
                    let Some(text) = result.filter(|v| draft_text(v)) else {
                        let notice = s.tr(
                            "没有可用内容。请选中代码或打开有诊断的文件，内容最多 4096 字节。",
                            "Select code or open a file with diagnostics. The excerpt limit is 4096 bytes.",
                        );
                        s.show_workbench_notice(notice, RESPONSE_TIMEOUT, cx);
                        return None;
                    };
                    let answer = window.prompt(
                        PromptLevel::Info,
                        s.tr("将以下内容追加到当前草稿？", "Append this excerpt to the current draft?"),
                        Some(&text),
                        &[
                            PromptButton::ok(s.tr("追加到草稿", "Append to draft")),
                            PromptButton::cancel(s.tr("取消", "Cancel")),
                        ], cx,
                    );
                    Some((answer, text))
                })
            });
            let Ok(Ok(Some((answer, text)))) = prompt else { return };
            if answer.await != Ok(0) { return; }
            let admission = pool.spawn(async move {
                let grant = Store::admit_inspector_call(rev, &plugin, &digest, DRAFT)?;
                if let Some((root, raw)) = paths
                    && dropped_paths(std::path::Path::new(&root), &raw).is_none() {
                    return Err(String::from("Dropped paths changed"));
                }
                Ok(grant)
            }).await;
            let _ = cx.update(|window, cx| {
                shell.update(cx, |s, cx| {
                    if !current(s, window) { return; }
                    let ok = admission.is_ok() && s.append_plugin_draft(&text, cx);
                    drop(admission);
                    let message = if ok {
                        s.tr("已追加到草稿，请核对后发送。", "Added to draft. Review before sending.")
                    } else {
                        s.tr("无法追加到草稿，请核对权限和会话。", "Draft unavailable. Check permissions and conversation.")
                    };
                    s.show_workbench_notice(message, RESPONSE_TIMEOUT, cx);
                })
            });
        }).detach();
    }
}

#[cfg(test)]
impl Shell {
    // The caller has installed an archive in the isolated ZIP child registry.
    pub(in crate::shell) fn verify_workspace_layout(revision: u64, id: &str, digest: &str) {
        let open = |identity: &[u8]| Resume::load(revision, id, digest, identity).unwrap();
        let first = open(b"first");
        let other = open(b"first");
        let legacy = json!({"files":["test.rs"],"active":"test.rs","sizes":{},"visible":{}});
        first.save(revision, id, digest, &legacy).unwrap();
        let mut next = legacy.clone();
        next["display"] = json!({"font":"mono","size":16,"zoom":125,"keymap":"standard"});
        assert!(other.save(revision, id, digest, &next).is_err());
        assert_eq!(open(b"first").previous, legacy);
        let left = open(b"first");
        let right = open(b"first");
        let mut competing = next.clone();
        competing["display"]["zoom"] = json!(110);
        let (one, two) = std::thread::scope(|scope| {
            let write = scope.spawn(|| left.save(revision, id, digest, &next));
            let second = right.save(revision, id, digest, &competing);
            (write.join().unwrap(), second)
        });
        assert_ne!(one.is_ok(), two.is_ok());
        assert_eq!(
            open(b"first").previous,
            if one.is_ok() { next } else { competing }
        );
        assert!(open(b"second").previous.is_null());
        assert!(Resume::load(revision, id, "wrong", b"first").is_none());
        println!("Verified concurrent workspace layout writes and independent project state");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn metadata_only() {
        let valid = json!({"files":["src/lib.rs"],"active":"src/lib.rs","line":3,"sizes":{"left":220},"visible":{"left":"project"}});
        assert!(valid_snapshot(&valid));
        assert!(confirms_file(&valid.to_string(), "src/lib.rs"));
        assert!(!confirms_file(&valid.to_string(), "src/main.rs"));
        assert!(!confirms_file("{}", "src/main.rs"));
        for (k, v) in [
            ("files", json!(["../other"])),
            ("files", json!([".env"])),
            ("active", json!("other.rs")),
            ("line", json!(0)),
            ("content", json!("text")),
            ("visible", json!({"left":"/other"})),
        ] {
            let mut data = valid.clone();
            data[k] = v;
            assert!(!valid_snapshot(&data));
            assert!(!confirms_file(&data.to_string(), "src/lib.rs"));
        }
    }
    #[test]
    fn display_presets_are_bounded_and_cannot_embed_settings() {
        let mut layout = json!({"files":[],"sizes":{},"visible":{}});
        assert!(valid_snapshot(&layout));
        for display in [
            json!({"font":"mono-1","size":6,"zoom":50,"keymap":"default"}),
            json!({"size":72,"zoom":300}),
        ] {
            layout["display"] = display;
            assert!(valid_snapshot(&layout));
        }
        for display in [
            json!({"font":"../file"}),
            json!({"size":5}),
            json!({"size":73}),
            json!({"zoom":49}),
            json!({"zoom":301}),
            json!({"keymap":"Cmd+Q"}),
            json!({"keymap":"x".repeat(41)}),
            json!({"commands":[]}),
            json!({"font":{"name":"mono"}}),
        ] {
            layout["display"] = display;
            assert!(!valid_snapshot(&layout));
        }
    }
    #[test]
    fn split_groups_only_reference_known_tabs_and_earlier_anchors() {
        let state = json!({"files":["a.rs","b.rs"],"active":"b.rs","sizes":{},"visible":{},"split":{"current":1,"groups":[{"tabs":[0],"selected":0},{"tabs":[0,1],"selected":1,"anchor":0,"edge":"bottom","percent":60}]}});
        assert!(valid_snapshot(&state));
        for (field, value) in [
            ("anchor", json!(1)),
            ("percent", json!(0)),
            ("percent", json!(100)),
            ("edge", json!("unknown")),
            ("selected", json!(0)),
            ("tabs", json!([1, 1])),
            ("tabs", json!([1, 2])),
            ("tabs", json!([])),
            ("data", json!("text")),
        ] {
            let mut bad = state.clone();
            bad["split"]["groups"][1][field] = value;
            assert!(!valid_snapshot(&bad), "{field}");
        }
        let mut bad = state.clone();
        bad["files"] = json!(["a.rs", "b.rs", "c.rs"]);
        assert!(!valid_snapshot(&bad));
        let mut nested = state.clone();
        for i in 2..5 {
            nested["split"]["groups"]
                .as_array_mut()
                .unwrap()
                .push(json!({"tabs":[1],"selected":1,"anchor":i-1,"edge":"right","percent":50}));
            assert_eq!(valid_snapshot(&nested), i < 4);
        }
    }
    #[test]
    fn dropped_references_reject_links_hidden_paths_stale_files_and_untrusted_text() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let check = |value: Value| dropped_paths(root, &value.to_string());
        for name in ["a.rs", "文件 x", ".env", "a\nb", "a\u{202e}b"] {
            std::fs::write(root.join(name), "fixture").unwrap();
        }
        std::os::unix::fs::symlink(root.join("a.rs"), root.join("link")).unwrap();
        assert_eq!(
            check(json!(["a.rs", "文件 x"])).as_deref(),
            Some("@a.rs\n@文件 x")
        );
        for bad in [
            json!([]),
            json!("a.rs"),
            json!(["a.rs", "a.rs"]),
            json!(["link"]),
            json!(["a.rs", "../a.rs"]),
            json!([".env"]),
            json!(["a\nb"]),
            json!(["a\u{202e}b"]),
            json!([root.join("a.rs")]),
            json!(["a.rs", 7]),
            json!(["x".repeat(MAX_DRAFT)]),
        ] {
            assert!(check(bad).is_none());
        }
        let paths: Vec<_> = (0..=MAX_FILES).map(|i| i.to_string()).collect();
        for name in &paths {
            std::fs::write(root.join(name), "").unwrap();
        }
        assert!(check(json!(paths[..MAX_FILES])).is_some());
        assert!(check(json!(paths)).is_none());
        std::fs::remove_file(root.join("a.rs")).unwrap();
        assert!(check(json!(["a.rs"])).is_none());
    }
    #[test]
    fn excerpt_limits() {
        assert!(draft_text("a\nb"));
        assert!(draft_text(&"x".repeat(4096)));
        assert!(!draft_text(&"文".repeat(1366)));
        assert!(!draft_text("bad\0"));
        assert!(!draft_text("   "));
    }
}

#[cfg(all(test, feature = "ui-tests"))]
#[gpui::test]
fn workspace_drop_uses_the_message_field_and_preserves_existing_text(
    cx: &mut gpui::TestAppContext,
) {
    use crate::shell::workbench::Workbench;
    let cx = super::super::plugin_tabs_fixture(cx, false, false);
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("main.rs"), "private contents").unwrap();
    let references = dropped_paths(dir.path(), r#"["main.rs"]"#).unwrap();
    cx.run_until_parked();
    let view = cx.update(|window, cx| {
        Workbench::from_window(window, cx)
            .unwrap()
            .read(cx)
            .active()
    });
    cx.update(|_, cx| {
        view.update(cx, |shell, cx| {
            let bounds = shell.workspace_drop_bounds().expect("message field");
            assert!(bounds.size.width > gpui::px(0.) && bounds.size.height > gpui::px(0.));
            assert_eq!(bounds, shell.test_composer_bounds());
            shell.project_form.open = true;
            assert!(shell.workspace_drop_bounds().is_none());
            shell.project_form.open = false;
            let key = shell.draft_key();
            shell.drafts.edit(key).input.replace(None, "original");
            assert!(shell.append_plugin_draft(&references, cx));
            assert_eq!(
                shell.drafts.get(&key).unwrap().input.text,
                "original\n@main.rs"
            );
        });
    });
}
