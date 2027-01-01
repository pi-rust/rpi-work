//! Native workspace contributions. Only the owning workbench mounts panel webviews.
use super::{Shell, Workbench, tools};
use crate::window_menu::{self, Group, Target, WindowMenu};
use gpui::{
    AnyElement, App, Bounds, Context, FocusHandle, Render, TitlebarOptions, WeakEntity, Window,
    WindowBounds, WindowOptions, div, prelude::*, px, size,
};
use work_plugin_api::UiSlot;

pub(super) const BUTTON_WIDTH: f32 = 28.;
const ACTION_WIDTH: f32 = 156.;
const PANEL_WIDTH: f32 = 480.;
const PANEL_HEIGHT: f32 = 540.;
const WINDOW_ERROR_DURATION: std::time::Duration = std::time::Duration::from_secs(4);

#[derive(Clone, PartialEq, Eq)]
pub(in crate::shell) struct NativePanel {
    slot: UiSlot,
    archives: u64,
    navigation: u64,
    pub(super) tools: Option<tools::Panel>,
}

impl NativePanel {
    fn new(shell: &Shell, slot: UiSlot) -> Self {
        Self {
            slot,
            archives: shell.desktop_plugins.archives.revision,
            navigation: shell.navigation_revision,
            tools: None,
        }
    }

    fn title(&self, shell: &Shell) -> &'static str {
        match self.slot {
            tools::LAUNCHER => shell.tr("开发工具", "Developer tools"),
            UiSlot::WorkspaceWindow => shell.tr("插件窗口", "Plugin window"),
            UiSlot::WorkspaceModal => shell.tr("插件对话框", "Plugin dialog"),
            UiSlot::WorkspaceDrawer => shell.tr("插件抽屉", "Plugin drawer"),
            UiSlot::WorkspaceNotificationItems => shell.tr("通知中心", "Notifications"),
            UiSlot::TrayMenu => shell.tr("托盘插件操作与状态", "Tray plugin actions and status"),
            UiSlot::WorkspaceShutdownReview => shell.tr("退出前检查", "Review before quitting"),
            UiSlot::WorkspaceRecentItems => shell.tr("最近使用与恢复", "Recent items and recovery"),
            _ => unreachable!("only native workspace surfaces have launch buttons"),
        }
    }

    pub(super) fn current(&self, shell: &Shell) -> bool {
        self.archives == shell.desktop_plugins.archives.revision
            && self.navigation == shell.navigation_revision
    }

    fn content(&self, shell: &Shell, cx: &Context<Shell>) -> Option<AnyElement> {
        if !self.current(shell) {
            return None;
        }
        if self.slot == tools::LAUNCHER {
            return self.tools.as_ref()?.render(shell, cx);
        }
        shell.system_panel_content(self.slot, cx)
    }
}

impl Target {
    fn new(shell: &Shell, window: gpui::AnyWindowHandle, cx: &Context<Shell>) -> Self {
        Self {
            window: window.window_id(),
            owner: cx.entity_id(),
            archives: shell.desktop_plugins.archives.revision,
            navigation: shell.navigation_revision,
        }
    }

    // Always deliver to the original workbench, even when the gesture came
    // from a separate GPUI window. A retired binding cannot restore a window.
    fn with_owner(
        self,
        cx: &mut App,
        run: impl FnOnce(&mut Shell, &mut Window, &mut Context<Shell>),
    ) {
        if crate::shell::exit_guard::pending(cx) {
            return;
        }
        let Some(handle) = cx
            .windows()
            .into_iter()
            .find(|w| w.window_id() == self.window)
        else {
            return;
        };
        let _ = handle.update(cx, |_, window, cx| {
            let Some(workbench) = Workbench::from_window(window, cx) else {
                return;
            };
            let view = workbench.read(cx).active();
            if view.entity_id() != self.owner {
                return;
            }
            view.update(cx, |shell, cx| {
                if self == Self::new(shell, handle, cx) {
                    run(shell, window, cx);
                }
            });
        });
    }

    // Returning to the workbench must still work while a dialog needs attention.
    // Only commands that would act behind that dialog are blocked.
    pub(in crate::shell) fn with_unobscured_owner(
        self,
        cx: &mut App,
        run: impl FnOnce(&mut Shell, &mut Window, &mut Context<Shell>),
    ) {
        self.with_owner(cx, |shell, window, cx| {
            if shell.native_surface_unobscured()
                && !shell.focused_input_is_marked(window)
                && !shell.composer_is_marked()
            {
                run(shell, window, cx);
            }
        });
    }

    pub(in crate::shell) fn restore(window: &Window) {
        #[cfg(all(not(test), target_os = "macos"))]
        crate::macos::show_window(window);
        #[cfg(all(not(test), target_os = "windows"))]
        crate::windows_tray::restore_workbenches();
        #[cfg(any(test, not(target_os = "macos")))]
        window.activate_window();
    }
}

impl Workbench {
    pub(crate) fn open_window_menu_panel(target: Target, slot: UiSlot, cx: &mut App) {
        if let Some(active) = cx.active_window()
            && active.window_id() != target.window
            && !active.downcast::<NativeWindow>().is_some_and(|handle| {
                handle.read(cx).is_ok_and(|child| {
                    child
                        .owner
                        .upgrade()
                        .is_some_and(|owner| owner.entity_id() == target.owner)
                })
            })
        {
            return;
        }
        target.with_unobscured_owner(cx, |shell, window, cx| {
            if shell.system_panel_content(slot, cx).is_some() {
                Target::restore(window);
                shell.open_native_panel(slot, window, cx);
            }
        });
    }
}

impl Shell {
    pub(super) fn open_native_panel(
        &mut self,
        slot: UiSlot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut panel = NativePanel::new(self, slot);
        if slot == tools::LAUNCHER {
            panel.tools = tools::Panel::open(self, cx);
        }
        if !self.navigation_keyboard_enabled()
            || self.composer_is_marked()
            || panel.content(self, cx).is_none()
        {
            return;
        }
        if slot == UiSlot::WorkspaceWindow {
            // open_window draws synchronously. Release the owner's update first.
            let owner = cx.weak_entity();
            cx.defer(move |cx| NativeWindow::open(owner, panel, cx));
            return;
        }
        self.dismiss_menus_for_search(window);
        self.dismiss_drawer(window);
        self.close_resource_catalog();
        self.composer.inputs.end_drag();
        self.workbench_search.open = true;
        self.workbench_search.native = Some(panel);
        self.workbench_search.close_focus.focus(window);
        cx.notify();
    }

    pub(in crate::shell) fn workspace_header(
        &self,
        window: &Window,
        width: f32,
        inspector: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let handle = window.window_handle();
        let active = match cx.active_window() {
            Some(w) if w == handle => true,
            Some(w) => w.downcast::<NativeWindow>().is_some_and(|child| {
                child
                    .read(cx)
                    .is_ok_and(|child| child.owner == cx.weak_entity())
            }),
            None => window.is_window_active() || window_menu::owns_menu(handle.window_id(), cx),
        };
        if !self.desktop_plugins.has_indexed_outlets() {
            if active {
                window_menu::sync(None, None, cx);
                self.sync_tray_actions(false);
            }
            return self.header(window, width, inspector, cx).into_any_element();
        }
        let actions = self.plugin_outlet(UiSlot::WorkspaceTitlebarActions, None, cx);
        let mut buttons = Vec::new();
        let mut surfaces = Group {
            label: self.tr("插件视图", "Plugin views"),
            items: Vec::new(),
        };
        let mut activity = Group {
            label: self.tr("工作区活动", "Workspace activity"),
            items: Vec::new(),
        };
        for (slot, icon) in [
            (tools::LAUNCHER, "terminal-square"),
            (UiSlot::WorkspaceWindow, "arrow-up-right"),
            (UiSlot::WorkspaceModal, "browser-window"),
            (UiSlot::WorkspaceDrawer, "panel-right"),
            (UiSlot::WorkspaceNotificationItems, "bell"),
            (UiSlot::TrayMenu, "plug"),
            (UiSlot::WorkspaceRecentItems, "clock"),
            (UiSlot::WorkspaceShutdownReview, "list-checks"),
        ] {
            let panel = NativePanel::new(self, slot);
            let (visible, id) = if slot == tools::LAUNCHER {
                (
                    tools::Panel::available(self, cx),
                    "workspace-developer-tools",
                )
            } else {
                (panel.content(self, cx).is_some(), slot.wire_name())
            };
            if slot == UiSlot::TrayMenu && window.is_window_active() {
                self.sync_tray_actions(visible);
            }
            if !visible {
                continue;
            }
            let title = panel.title(self);
            if active {
                match slot {
                    UiSlot::WorkspaceWindow | UiSlot::WorkspaceModal | UiSlot::WorkspaceDrawer => {
                        surfaces.items.push((title, slot))
                    }
                    UiSlot::WorkspaceNotificationItems
                    | UiSlot::WorkspaceRecentItems
                    | UiSlot::WorkspaceShutdownReview => activity.items.push((title, slot)),
                    // Other platforms already expose this entry in the same tray menu.
                    UiSlot::TrayMenu if cfg!(target_os = "macos") => {
                        activity.items.push((title, slot))
                    }
                    _ => {}
                }
            }
            buttons.push(
                self.navigation_tooltip(
                    self.navigation_control(self.icon_button(id, icon, BUTTON_WIDTH), true)
                        .debug_selector(move || id.into())
                        .on_click(cx.listener(move |shell, _, window, cx| {
                            if panel == NativePanel::new(shell, slot) {
                                shell.open_native_panel(slot, window, cx);
                            }
                        })),
                    title,
                ),
            );
        }
        if active {
            let groups: Vec<_> = [surfaces, activity]
                .into_iter()
                .filter(|g| !g.items.is_empty())
                .collect();
            let menu = (!groups.is_empty()).then(|| WindowMenu {
                title: self.tr("窗口", "Window"),
                groups,
            });
            let target = menu.as_ref().map(|_| Target::new(self, handle, cx));
            window_menu::sync(menu, target, cx);
        }
        if buttons.is_empty() && actions.is_none() {
            return self.header(window, width, inspector, cx).into_any_element();
        }
        let action_width = if actions.is_some() { ACTION_WIDTH } else { 0. };
        let remaining = width - BUTTON_WIDTH * buttons.len() as f32 - action_width;
        // The header also chooses drawer vs docked navigation. Never make its
        // breakpoint disagree with the geometry used by the workbench body.
        let wrap = remaining <= crate::shell::layout::COMPACT_NAVIGATION_WIDTH;
        let header_width = if wrap { width } else { remaining };
        div()
            .flex()
            .flex_none()
            .bg(self.palette.titlebar)
            .when(wrap, |row| row.flex_col())
            .child(div().w(px(header_width)).child(self.header(
                window,
                header_width,
                inspector,
                cx,
            )))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .min_w_0()
                    .when_some(actions, |row, actions| {
                        row.child(
                            div()
                                .id("workspace-title-actions")
                                .debug_selector(|| "workspace-title-actions".into())
                                .w(px(action_width))
                                .max_h(px(BUTTON_WIDTH))
                                .overflow_x_scroll()
                                .child(actions),
                        )
                    })
                    .children(buttons),
            )
            .into_any_element()
    }

    pub(in crate::shell) fn workspace_activity_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(items) = self.plugin_outlet(UiSlot::WorkspaceActivitybarItems, None, cx) else {
            return self.rail(cx).into_any_element();
        };
        div()
            .flex()
            .flex_col()
            .flex_none()
            .h_full()
            .w(px(crate::shell::layout::WORKBENCH_RAIL_WIDTH))
            .bg(self.palette.titlebar)
            .child(div().flex().flex_1().min_h_0().child(self.rail(cx)))
            .child(
                div()
                    .id("workspace-activity-items")
                    .debug_selector(|| "workspace-activity-items".into())
                    .flex_none()
                    .w_full()
                    .overflow_x_scroll()
                    .child(items),
            )
            .into_any_element()
    }

    pub(in crate::shell) fn workspace_native_panel(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if let Some(tools) = self.workbench_search.native.as_mut()?.tools.as_mut() {
            tools.refresh(self.transcript.rows_revision);
        }
        let panel = self.workbench_search.native.clone()?;
        let Some(content) = panel.content(self, cx) else {
            self.close_workbench_search(window, cx);
            return None;
        };
        let authoring_focus = panel
            .tools
            .as_ref()
            .and_then(|tools| tools.authoring_focus(cx));
        let modal = panel.slot == UiSlot::WorkspaceModal;
        let close = self.navigation_tooltip(
            self.icon_button("workspace-native-close", "x", BUTTON_WIDTH)
                .track_focus(&self.workbench_search.close_focus)
                .debug_selector(|| "workspace-native-close".into())
                .on_click(
                    cx.listener(|shell, _, window, cx| shell.close_workbench_search(window, cx)),
                ),
            self.tr("关闭", "Close"),
        );
        Some(
            div()
                .id("workspace-native-scrim")
                .absolute()
                .inset_0()
                .occlude()
                .bg(gpui::rgba(0x00000030))
                .flex()
                .when(modal, |scrim| scrim.items_center().justify_center().p_3())
                .when(!modal, |scrim| scrim.justify_end())
                .capture_key_down(
                    cx.listener(|shell, event: &gpui::KeyDownEvent, window, cx| {
                        if event.keystroke.key == "escape"
                            && !event.keystroke.modifiers.modified()
                            && !event.is_held
                        {
                            shell.close_workbench_search(window, cx);
                            window.prevent_default();
                            cx.stop_propagation();
                        }
                    }),
                )
                // GPUI delivers text to the input handler only after key propagation.
                // Keep commands and keys outside the focused field inside the drawer.
                .on_key_down(move |event, window, cx| {
                    let key = &event.keystroke;
                    if key.modifiers.platform
                        || key.modifiers.control
                        || key.modifiers.function
                        || key
                            .key_char
                            .as_deref()
                            .is_none_or(|s| s.is_empty() || s.chars().any(char::is_control))
                        || !authoring_focus
                            .as_ref()
                            .is_some_and(|focus| focus.is_focused(window))
                    {
                        cx.stop_propagation();
                    }
                })
                .child(
                    div()
                        .id("workspace-native-panel")
                        .debug_selector(|| "workspace-native-panel".into())
                        .tab_group()
                        .flex()
                        .flex_col()
                        .w_full()
                        .max_w(px(PANEL_WIDTH))
                        .gap_2()
                        .p_3()
                        .when(modal, |card| self.palette.dialog_surface(card.max_h_full()))
                        .when(!modal, |card| {
                            card.h_full()
                                .bg(self.palette.bg)
                                .border_l_1()
                                .border_color(self.palette.line)
                        })
                        .child(
                            div()
                                .flex()
                                .flex_none()
                                .items_center()
                                .justify_between()
                                .child(self.text(panel.title(self), 15., self.palette.text))
                                .child(close),
                        )
                        .when(panel.slot == UiSlot::WorkspaceShutdownReview, |card| {
                            // This optional review never runs in the OS close/quit path.
                            card.child(
                                div()
                                    .flex()
                                    .flex_none()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .child(self.text(
                                        self.tr(
                                            "以下是插件建议，可直接退出。",
                                            "Plugin suggestions are optional.",
                                        ),
                                        12.,
                                        self.palette.muted,
                                    ))
                                    .child(
                                        self.dialog_button(
                                            "review-quit",
                                            self.tr("退出 WorkrPi", "Quit WorkrPi"),
                                            true,
                                            false,
                                        )
                                        .tab_index(0)
                                        .debug_selector(|| "review-quit".into())
                                        .on_click(
                                            cx.listener(move |shell, _, window, cx| {
                                                if shell.workbench_search.native.as_ref()
                                                    == Some(&panel)
                                                {
                                                    shell.close_workbench_search(window, cx);
                                                    crate::shell::exit_guard::quit(cx);
                                                }
                                            }),
                                        ),
                                    ),
                            )
                        })
                        .child(
                            div()
                                .id("workspace-native-content")
                                .min_h_0()
                                .overflow_y_scroll()
                                .child(content),
                        ),
                )
                .into_any_element(),
        )
    }
}

struct NativeWindow {
    owner: WeakEntity<Shell>,
    panel: NativePanel,
    focus: FocusHandle,
    _subscriptions: [gpui::Subscription; 4],
}

impl NativeWindow {
    fn open(owner: WeakEntity<Shell>, panel: NativePanel, cx: &mut App) {
        let Some(view) = owner.upgrade() else { return };
        let Some(workbench) = view
            .read(cx)
            .workbench
            .as_ref()
            .and_then(WeakEntity::upgrade)
        else {
            return;
        };
        if workbench.read(cx).active() != view
            || panel != NativePanel::new(view.read(cx), panel.slot)
        {
            return;
        }
        for handle in cx
            .windows()
            .into_iter()
            .filter_map(|h| h.downcast::<Self>())
        {
            if handle
                .read(cx)
                .is_ok_and(|existing| existing.owner == owner && existing.panel == panel)
                && handle
                    .update(cx, |_, window, _| window.activate_window())
                    .is_ok()
            {
                return;
            }
        }
        let bounds = Bounds::centered(None, size(px(PANEL_WIDTH), px(PANEL_HEIGHT)), cx);
        let options = WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some(panel.title(view.read(cx)).into()),
                ..Default::default()
            }),
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            ..Default::default()
        };
        let result = cx.open_window(options, |window, cx| {
            cx.new(|cx: &mut Context<Self>| {
                let subscriptions = [
                    cx.observe_in(&view, window, |this, owner, window, cx| {
                        let shell = owner.read(cx);
                        if this.panel != NativePanel::new(shell, this.panel.slot)
                            || !shell.has_plugin_slot(this.panel.slot)
                        {
                            window.remove_window();
                        } else {
                            cx.notify();
                        }
                    }),
                    cx.observe_in(&workbench, window, |this, workbench, window, cx| {
                        if workbench.read(cx).active() != this.owner {
                            window.remove_window();
                        }
                    }),
                    cx.observe_release_in(&workbench, window, |_, _, window, _| {
                        window.remove_window()
                    }),
                    cx.observe_release_in(&view, window, |_, _, window, _| window.remove_window()),
                ];
                let focus = cx.focus_handle();
                focus.focus(window);
                Self {
                    owner,
                    panel,
                    focus,
                    _subscriptions: subscriptions,
                }
            })
        });
        if result.is_err() {
            view.update(cx, |shell, cx| {
                shell.show_workbench_notice(
                    shell.tr("无法打开插件窗口", "Could not open plugin window"),
                    WINDOW_ERROR_DURATION,
                    cx,
                )
            });
        }
    }
}

impl Render for NativeWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = self
            .owner
            .update(cx, |shell, cx| {
                let workbench = shell.workbench.as_ref()?.upgrade()?;
                if workbench.read(cx).active().entity_id() != cx.entity_id() {
                    return None;
                }
                if !self.panel.current(shell) {
                    return None;
                }
                let target = Target::new(shell, workbench.read(cx).window, cx);
                let (actions, content) = shell.plugin_window_contents(target, cx)?;
                let toolbar = div()
                    .id("workspace-window-toolbar")
                    .debug_selector(|| "workspace-window-toolbar".into())
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_1()
                    .p_1()
                    .bg(shell.palette.titlebar)
                    .border_b_1()
                    .border_color(shell.palette.line)
                    .child(
                        shell
                            .button(
                                "workspace-window-owner",
                                shell.tr("回到工作台", "Workbench"),
                            )
                            .debug_selector(|| "workspace-window-owner".into())
                            .flex_none()
                            .tab_index(0)
                            .on_click(move |_, _, cx| {
                                target.with_owner(cx, |_, window, _| Target::restore(window))
                            }),
                    )
                    .child(
                        div()
                            .id("workspace-window-actions")
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .overflow_x_scroll()
                            .children(actions),
                    )
                    .child(
                        shell.navigation_tooltip(
                            shell
                                .icon_button("workspace-window-close", "x", BUTTON_WIDTH)
                                .debug_selector(|| "workspace-window-close".into())
                                .flex_none()
                                .tab_index(0)
                                .on_click(|_, window, _| window.remove_window()),
                            shell.tr("关闭", "Close"),
                        ),
                    );
                Some(
                    div()
                        .id("workspace-native-window")
                        .debug_selector(|| "workspace-native-window".into())
                        .track_focus(&self.focus)
                        .size_full()
                        .bg(shell.palette.bg)
                        .text_color(shell.palette.text)
                        .font(shell.preferences.body_font())
                        .flex()
                        .flex_col()
                        .tab_group()
                        .capture_key_down(|event, window, cx| {
                            let modifiers = event.keystroke.modifiers;
                            match event.keystroke.key.as_str() {
                                "escape" if !modifiers.modified() => window.remove_window(),
                                "tab"
                                    if !modifiers.control
                                        && !modifiers.platform
                                        && !modifiers.alt =>
                                {
                                    if modifiers.shift {
                                        window.focus_prev();
                                    } else {
                                        window.focus_next();
                                    }
                                }
                                _ => return,
                            }
                            window.prevent_default();
                            cx.stop_propagation();
                        })
                        .child(toolbar)
                        .child(
                            div()
                                .id("workspace-window-body")
                                .flex_1()
                                .min_h_0()
                                .p_3()
                                .overflow_y_scroll()
                                .children(content),
                        )
                        .into_any_element(),
                )
            })
            .ok()
            .flatten();
        content.unwrap_or_else(|| {
            window.defer(cx, |window, _| window.remove_window());
            div().into_any_element()
        })
    }
}
