//! A foreground session may ask for a position. Only a host prompt can release it.
use super::{
    Context, Instance, PromptButton, PromptLevel, READY, Shell, Store, UiSlot, Window, bridge,
    follow, view::Request,
};
use gpui::App;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{path::Path, sync::Arc};
use work_core::ConnectionState;
use work_plugin_api::WORKSPACE_CONTEXT;

const UNAVAILABLE: &str = "Workspace editor context unavailable or changed";
// Keep the complete relative path visible in the native confirmation.
const PATH_LIMIT: usize = 512;

#[derive(Deserialize, Serialize, PartialEq, Eq, Debug)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Position {
    path: String,
    line: u32,
    column: u32,
    selection: Option<[u32; 2]>,
    dirty: bool,
    read_only: bool,
}
impl Position {
    fn parse(raw: &str) -> Option<Self> {
        let pos: Self = serde_json::from_str(raw).ok()?;
        let unsafe_display = pos.path.chars().any(|c| {
            matches!(c, '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        });
        let selection_invalid = pos.selection.is_some_and(|[first, last]| {
            first == 0
                || first > last
                || pos.line < first
                || pos.line > last.saturating_add(1)
                || (pos.line > last && pos.column != 1)
        });
        if pos.path.len() > PATH_LIMIT
            || !bridge::safe_path(&pos.path)
            || pos.path.split('/').any(|part| part.starts_with('.'))
            || unsafe_display
            || pos.line == 0
            || pos.column == 0
            || selection_invalid
        {
            return None;
        }
        Some(pos)
    }
    fn verify(&self, current: &Self) -> Result<Value, String> {
        if self != current {
            return Err(UNAVAILABLE.to_owned());
        }
        serde_json::to_value(self).map_err(|_| UNAVAILABLE.to_owned())
    }
    fn confirm(
        &self,
        s: &Shell,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) -> impl Future<Output = bool> + use<> {
        let title = s.tr(
            "向当前会话分享此文件位置和状态？不含正文。",
            "Share this file position and status with the current conversation? No file contents.",
        );
        let answer = window.prompt(
            PromptLevel::Warning,
            title,
            Some(&self.preview(s)),
            &[
                PromptButton::cancel(s.tr("取消", "Cancel")),
                PromptButton::new(s.tr("允许一次", "Allow once")),
            ],
            cx,
        );
        async move { answer.await == Ok(1) }
    }
    fn preview(&self, s: &Shell) -> String {
        let selection = self.selection.map_or_else(
            || s.tr("无选区", "No selection").to_owned(),
            |[a, b]| format!("{} L{a}–L{b}", s.tr("选区", "Selection")),
        );
        let dirty = if self.dirty {
            s.tr("未保存", "Unsaved")
        } else {
            s.tr("已保存", "Saved")
        };
        let mode = if self.read_only {
            s.tr("只读", "Read-only")
        } else {
            s.tr("可编辑", "Editable")
        };
        format!(
            "{}\nL{} · {} {}\n{selection} · {dirty} · {mode}",
            self.path,
            self.line,
            s.tr("列", "Column"),
            self.column
        )
    }
}

struct Binding {
    epoch: Arc<()>,
    nav: u64,
    generation: u64,
    revision: u64,
    plugin: String,
    digest: String,
    root: String,
}
impl Binding {
    fn capture(s: &Shell) -> Option<Self> {
        let app = s.plugin_ui.provider.running.as_ref()?;
        Some(Self {
            epoch: app.context_epoch.clone()?,
            nav: s.navigation_revision,
            generation: s.runtime.frame.as_ref()?.projection.generation,
            revision: s.desktop_plugins.archives.revision,
            plugin: app.surface.key.plugin.clone(),
            digest: app.digest.clone(),
            root: app.root.clone(),
        })
    }
    fn current<'a>(&self, s: &'a Shell, w: &Window) -> Option<&'a Instance> {
        let app = s.plugin_ui.provider.running.as_ref()?;
        let f = s.runtime.frame.as_ref()?;
        let session = s.snapshot.sessions.get(s.session?)?;
        (self.nav == s.navigation_revision
            && self.revision == s.desktop_plugins.archives.revision
            && Arc::ptr_eq(&self.epoch, app.context_epoch.as_ref()?)
            && f.access.is_some()
            && f.projection.connection == ConnectionState::Online
            && f.projection.generation == self.generation
            && f.session_id == session.id
            && !session.project_removed
            && session.visible()
            && s.provider_selected()
            && s.provider_root(&app.surface) == Some(&self.root)
            && s.provider_granted(&app.surface, &self.digest)
            && s.plugin_panel_visible(UiSlot::InspectorTabs, w)
            && crate::background::can_animate(w)
            && app.view.state() >= READY
            && app.review.is_none())
        .then_some(app)
    }
    fn admit(&self) -> Option<work_host::plugins::InspectorAdmission> {
        Store::admit_inspector_call(self.revision, &self.plugin, &self.digest, WORKSPACE_CONTEXT)
            .ok()
    }
}

impl Shell {
    pub(in crate::shell) fn share_workspace_context(
        &self,
        check: impl Fn(&Shell, &Window, &App) -> Result<(), String> + 'static,
        respond: impl FnOnce(Result<Value, String>) + Send + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(binding) = Binding::capture(self).filter(|b| b.current(self, window).is_some())
        else {
            return respond(Err(UNAVAILABLE.into()));
        };
        let binding = Arc::new(binding);
        let pool = cx.background_executor().clone();
        cx.spawn_in(window, async move |shell, cx| {
            let result = async {
                let mut approved: Option<Position> = None;
                loop {
                    let target = binding.clone();
                    let grant = pool
                        .spawn(async move { target.admit() })
                        .await
                        .ok_or(UNAVAILABLE)?;
                    let rx = shell
                        .update_in(cx, |s, w, cx| {
                            check(s, w, cx)?;
                            let app = binding.current(s, w).ok_or(UNAVAILABLE)?;
                            Ok::<_, String>(app.view.read(Request::EditorContext))
                        })
                        .map_err(|_| UNAVAILABLE)??;
                    drop(grant);
                    let raw = bridge::receive(rx, &pool).await.ok_or(UNAVAILABLE)?;
                    let pos = Position::parse(&raw).ok_or(UNAVAILABLE)?;
                    let target = binding.clone();
                    let path = pos.path.clone();
                    let grant = pool
                        .spawn(async move {
                            let grant = target.admit()?;
                            follow::ordinary_file(Path::new(&target.root), &path).then_some(grant)
                        })
                        .await
                        .ok_or(UNAVAILABLE)?;
                    let prompt = shell
                        .update_in(cx, |s, w, cx| {
                            check(s, w, cx)?;
                            binding.current(s, w).ok_or(UNAVAILABLE)?;
                            Ok::<_, String>(approved.is_none().then(|| pos.confirm(s, w, cx)))
                        })
                        .map_err(|_| UNAVAILABLE)??;
                    if let Some(prompt) = prompt {
                        drop(grant);
                        if !prompt.await {
                            return Err("Workspace context declined".to_owned());
                        }
                        approved = Some(pos);
                    } else {
                        return Ok((approved.ok_or(UNAVAILABLE)?.verify(&pos)?, grant));
                    }
                }
            }
            .await;
            match result {
                Ok((value, _grant)) => respond(Ok(value)),
                Err(error) => respond(Err(error)),
            }
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample() -> Value {
        json!({"path":"src/示例.rs","line":5,"column":1,"selection":[1,4],"dirty":true,"readOnly":false})
    }
    #[test]
    fn verify_only_the_confirmed_metadata() {
        let expected = sample();
        let pos = Position::parse(&expected.to_string()).unwrap();
        assert_eq!(pos.verify(&pos).unwrap(), expected);
        for (key, value) in [
            ("path", json!("src/other.rs")),
            ("line", json!(4)),
            ("dirty", json!(false)),
            ("readOnly", json!(true)),
            ("selection", Value::Null),
        ] {
            let mut changed = expected.clone();
            changed[key] = value;
            assert!(
                pos.verify(&Position::parse(&changed.to_string()).unwrap())
                    .is_err()
            );
        }
    }
    #[test]
    fn invalid_or_private_workspace_metadata_is_rejected() {
        for path in [
            ".env",
            "src/.config/file",
            "../other",
            "/outside",
            "target/cache",
            "src/a\nb",
            "src/\u{202e}file",
            &"文".repeat(171),
        ] {
            let mut data = sample();
            data["path"] = json!(path);
            assert!(Position::parse(&data.to_string()).is_none());
        }
        for (key, value) in [
            ("line", json!(0)),
            ("column", json!(0)),
            ("column", json!(2)),
            ("selection", json!([4, 3])),
            ("selection", json!([1, 2, 3])),
            ("selection", json!([1, 2])),
            ("content", json!("never return")),
            ("dirty", json!(1)),
        ] {
            let mut data = sample();
            data[key] = value;
            assert!(Position::parse(&data.to_string()).is_none());
        }
    }
}

#[cfg(all(test, feature = "ui-tests"))]
#[gpui::test]
fn editor_context_requires_a_fresh_approval_for_each_request(cx: &mut gpui::TestAppContext) {
    use crate::shell::workbench::Workbench;
    use gpui::AppContext;
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::updates::Updates::initialize(vec![], cx);
    });
    let (_, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| {
            Shell::new(
                crate::data::Snapshot::fixture(),
                None,
                window.appearance(),
                cx,
            )
        });
        crate::prepare_node_view(&view, window, cx, false);
        Workbench::root(view, window, cx)
    });
    cx.run_until_parked();
    for (allow, changed) in [(false, false), (true, true), (true, false)] {
        let (tx, rx) = std::sync::mpsc::channel();
        let label = cx.update(|window, cx| {
            let view = Workbench::from_window(window, cx)
                .unwrap()
                .read(cx)
                .active();
            view.update(cx, |s, cx| {
                let pos = Position {
                    path: "src/lib.rs".into(),
                    line: 12,
                    column: 1,
                    selection: Some([9, 11]),
                    dirty: true,
                    read_only: false,
                };
                let preview = pos.preview(s);
                assert!(
                    preview.contains("src/lib.rs")
                        && preview.contains("L12")
                        && preview.contains("L9–L11")
                );
                let answer = pos.confirm(s, window, cx);
                cx.spawn(async move |_, _| {
                    let result = if answer.await {
                        let mut second =
                            Position::parse(&serde_json::to_string(&pos).unwrap()).unwrap();
                        if changed {
                            second.column += 1;
                            second.selection = None;
                        }
                        pos.verify(&second).ok()
                    } else {
                        None
                    };
                    tx.send(result).unwrap();
                })
                .detach();
                if allow {
                    s.tr("允许一次", "Allow once")
                } else {
                    s.tr("取消", "Cancel")
                }
            })
        });
        cx.run_until_parked();
        assert!(cx.has_pending_prompt());
        assert!(rx.try_recv().is_err());
        cx.simulate_prompt_answer(label);
        cx.run_until_parked();
        let result = rx.try_recv().unwrap();
        assert_eq!(result.is_some(), allow && !changed);
    }
}
