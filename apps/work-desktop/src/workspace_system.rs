//! The platform only sees one host command. Resolve the current workspace and
//! rebuild all plugin actions after the gesture, including after a tray restore.
use super::{Shell, Workbench};
use gpui::{AnyElement, App, Context, div, prelude::*, px};
use work_plugin_api::UiSlot;

const STRIP_HEIGHT: f32 = 76.;

impl Workbench {
    pub(crate) fn open_tray_actions(cx: &mut App) {
        Self::open_system_panel(UiSlot::TrayMenu, cx);
    }

    #[cfg(any(
        target_os = "macos",
        target_os = "windows",
        all(test, feature = "ui-tests")
    ))]
    pub(crate) fn open_notification_actions(cx: &mut App) {
        Self::open_system_panel(UiSlot::WorkspaceNotificationItems, cx);
    }

    fn open_system_panel(slot: UiSlot, cx: &mut App) {
        if crate::shell::exit_guard::pending(cx) {
            return;
        }
        let Some((target, view)) = cx
            .windows()
            .into_iter()
            .filter_map(|window| {
                let root = window.downcast::<gpui_component::Root>()?;
                let view = crate::workbench(root.read(cx).ok()?, cx)?;
                Some((window, view))
            })
            .max_by_key(|(window, _)| Some(*window) == cx.active_window())
        else {
            return;
        };
        let _ = target.update(cx, |_, window, cx| {
            // Notification clicks already restore their window through the OS.
            // A stale tray event must never activate a retired workspace.
            if slot == UiSlot::TrayMenu {
                let available = view.update(cx, |shell, cx| {
                    shell.native_surface_unobscured()
                        && shell.system_panel_content(slot, cx).is_some()
                });
                if !available {
                    return;
                }
                #[cfg(all(not(test), target_os = "macos"))]
                crate::macos::show_window(window);
                #[cfg(all(not(test), target_os = "windows"))]
                crate::windows_tray::restore_workbenches();
                #[cfg(any(test, not(target_os = "macos")))]
                window.activate_window();
            }
            view.update(cx, |shell, cx| {
                if !Workbench::shows(cx.entity_id(), window, cx)
                    || !shell.native_surface_unobscured()
                    || (slot == UiSlot::WorkspaceNotificationItems
                        && shell
                            .plugin_outlet(UiSlot::NotificationActions, None, cx)
                            .is_none())
                {
                    return;
                }
                shell.open_native_panel(slot, window, cx);
            });
        });
    }
}

impl Shell {
    pub(super) fn sync_tray_actions(&self, visible: bool) {
        #[cfg(target_os = "linux")]
        use crate::linux_tray as platform;
        #[cfg(target_os = "macos")]
        use crate::macos as platform;
        #[cfg(target_os = "windows")]
        use crate::windows_tray as platform;
        platform::set_plugin_label(
            visible.then(|| self.tr("插件操作与状态…", "Plugin actions and status…")),
        );
    }

    pub(super) fn system_panel_content(
        &self,
        slot: UiSlot,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let (first, second) = match slot {
            UiSlot::TrayMenu => (UiSlot::TrayMenu, UiSlot::TrayStatusItems),
            UiSlot::WorkspaceNotificationItems => (slot, UiSlot::NotificationActions),
            UiSlot::WorkspaceRecentItems => (slot, UiSlot::WorkspaceRecoveryActions),
            _ => return self.plugin_outlet(slot, None, cx),
        };
        let primary = self.plugin_outlet(first, None, cx);
        let Some(extra) = self.plugin_outlet(second, None, cx) else {
            return primary;
        };
        let title = match second {
            UiSlot::TrayStatusItems => self.tr("插件状态", "Plugin status"),
            UiSlot::WorkspaceRecoveryActions => self.tr("恢复操作", "Recovery actions"),
            _ => self.tr("通知操作", "Notification actions"),
        };
        Some(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .children(primary)
                .child(self.text(title, 12., self.palette.muted))
                .child(extra)
                .into_any_element(),
        )
    }

    pub(in crate::shell) fn workspace_strip(
        &self,
        slot: UiSlot,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        if !self.has_plugin_slot(slot) {
            return None;
        }
        let startup = slot == UiSlot::WorkspaceStartupItems;
        if startup
            && self
                .workbench
                .as_ref()?
                .upgrade()?
                .read(cx)
                .startup_dismissed
        {
            return None;
        }
        let items = self.plugin_outlet(slot, None, cx)?;
        let label = match slot {
            UiSlot::WorkspaceStartupItems => self.tr("启动提示", "Startup notices"),
            UiSlot::WorkspaceRecoveryActions => self.tr("恢复操作", "Recovery actions"),
            _ => self.tr("工作区状态", "Workspace status"),
        };
        Some(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap_2()
                .px_2()
                .bg(self.palette.titlebar)
                .child(self.text(label, 12., self.palette.muted).flex_none())
                .child(
                    div()
                        .id(slot.wire_name())
                        .flex_1()
                        .min_w_0()
                        .max_h(px(STRIP_HEIGHT))
                        .overflow_y_scroll()
                        .child(items),
                )
                .when(startup, |row| {
                    row.child(
                        self.navigation_tooltip(
                            self.navigation_control(
                                self.icon_button(
                                    "dismiss-startup-notices",
                                    "x",
                                    super::native::BUTTON_WIDTH,
                                ),
                                true,
                            )
                            .debug_selector(|| "dismiss-startup-notices".into())
                            .on_click(cx.listener(
                                |shell, _, window, cx| {
                                    if !shell.navigation_keyboard_enabled() {
                                        return;
                                    }
                                    if let Some(workbench) =
                                        shell.workbench.as_ref().and_then(|weak| weak.upgrade())
                                    {
                                        workbench
                                            .update(cx, |state, _| state.startup_dismissed = true);
                                        shell.focus_composer(window);
                                        cx.notify();
                                    }
                                },
                            )),
                            self.tr("关闭启动提示", "Dismiss startup notices"),
                        ),
                    )
                })
                .into_any_element(),
        )
    }
}
