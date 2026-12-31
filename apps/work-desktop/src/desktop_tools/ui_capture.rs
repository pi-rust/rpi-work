use super::*;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use gpui::{AppContext, PromptButton, PromptLevel};

impl Shell {
    fn capture_allowed(&self, window: &Window, cx: &Context<Self>) -> bool {
        // The host's window visibility gate also checks lock and occlusion.
        Workbench::from_window(window, cx).is_some_and(|view| {
            let workbench = view.read(cx);
            workbench.active().entity_id() == cx.entity_id()
                && workbench
                    .column_layout(f32::from(window.viewport_size().width))
                    .is_none()
        }) && crate::background::can_animate(window)
            && self.files.tab.browser_id().is_none()
            && self.layout.overlay.is_none()
            && !window
                .context_stack()
                .iter()
                .any(|context| context.contains("PopupMenu"))
            && !self.composer_is_marked()
            && (self.navigation_keyboard_enabled()
                || (self.settings.open
                    && self.check_agent_settings_navigation().is_ok()
                    && matches!(
                        self.automation_section(),
                        Some("settings-appearance" | "settings-resource-catalog")
                    )))
    }

    pub(super) fn capture_ui(
        &self,
        request: Request,
        respond: impl FnOnce(Reply) + Send + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.capture_allowed(window, cx) {
            respond(Err("Window capture unavailable in this view".into()));
            return;
        }
        let caller =
            match super::super::caller::Caller::capture(self, &request.session, cx.entity_id()) {
                Ok(caller) => caller,
                Err(error) => return respond(Err(error)),
            };
        let revision = self.navigation_revision;
        let title = self.tr(
            "将当前工作台窗口截图发送给智能体？",
            "Send an image of this workbench window to the agent?",
        );
        let notice = self.tr(
            "截图可能包含会话、项目和草稿。请先确认窗口内没有敏感信息。",
            "The image can include conversations, projects and drafts. Check that no sensitive information is visible.",
        );
        let answer = window.prompt(
            PromptLevel::Warning,
            title,
            Some(notice),
            &[
                PromptButton::cancel(self.tr("取消", "Cancel")),
                PromptButton::new(self.tr("允许一次", "Allow once")),
            ],
            cx,
        );
        let surface = self.control_surface(window).name;
        cx.spawn_in(window, async move |this, cx| {
            let result = async {
                if answer.await != Ok(1) {
                    return Err("Window capture declined".to_owned());
                }
                let check = |shell: &Shell, window: &Window, cx: &Context<Shell>| -> Result<(), String> {
                    if revision != shell.navigation_revision
                        || !shell.capture_allowed(window, cx)
                        || shell.control_surface(window).name != surface
                    {
                        return Err("Window capture expired".into());
                    }
                    caller.check_foreground(shell, &request, window, cx)
                };
                let pending = this.update_in(cx, |shell, window, cx| {
                    check(shell, window, cx)?;
                    crate::macos::capture_window(window)
                }).map_err(|_| "Workbench closed")??;
                let unavailable = "Window capture unavailable. Requires macOS 14 or later and screen capture permission.";
                let image = pending.await.map_err(|_| "Window capture interrupted")?.ok_or(unavailable)?;
                let data = cx.background_spawn(async move { STANDARD.encode(image) }).await;
                this.update_in(cx, |shell, window, cx| check(shell, window, cx)).map_err(|_| "Workbench closed")??;
                Ok(json!({"scope":"workbench","image":{"type":"image","mimeType":"image/jpeg","data":data}}))
            }.await;
            respond(result);
        }).detach();
    }
}

#[cfg(all(test, feature = "ui-tests"))]
#[gpui::test]
fn capture_decline_and_changed_session_return_no_image(cx: &mut gpui::TestAppContext) {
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
    for stale in [false, true] {
        let (tx, rx) = std::sync::mpsc::channel();
        let button = cx.update(|window, cx| {
            let view = Workbench::from_window(window, cx)
                .unwrap()
                .read(cx)
                .active();
            view.update(cx, |shell, cx| {
                shell.node = Some(crate::data::Node::desktop_tool_test_node(
                    "http://127.0.0.1:0",
                ));
                shell.session_tabs.bind_reader("dark");
                let req = Request::new("dark", Action::UiScreenshot.id(), json!({}));
                shell.capture_ui(
                    req,
                    move |reply| {
                        tx.send(reply).unwrap();
                    },
                    window,
                    cx,
                );
                if stale {
                    shell.navigation_revision += 1;
                    shell.tr("允许一次", "Allow once")
                } else {
                    shell.tr("取消", "Cancel")
                }
            })
        });
        cx.run_until_parked();
        assert!(cx.has_pending_prompt());
        cx.simulate_prompt_answer(button);
        cx.run_until_parked();
        assert_eq!(
            rx.try_recv().unwrap().unwrap_err(),
            if stale {
                "Window capture expired"
            } else {
                "Window capture declined"
            }
        );
    }
}
