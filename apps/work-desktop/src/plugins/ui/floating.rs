//! Non-modal plugin surface that never participates in transcript layout.
use super::{Contribution, Shell, UiSlot};
use gpui::{Context, Div, Window, div, prelude::*, px};

const MARGIN: f32 = 16.;
const TOP: f32 = 64.;
const WIDTH: f32 = 420.;
const HEIGHT: f32 = 520.;

impl Shell {
    pub(in crate::shell) fn floating_visible(&self) -> bool {
        self.plugin_ui.dock_open(UiSlot::FloatingPanel)
            && !self.layout.inspector_fullscreen
            && !self.layout.immersive
            && self.layout.overlay.is_none()
            && self.native_surface_unobscured()
    }

    pub(in crate::shell) fn dismiss_floating_panel(&mut self, window: &mut Window) -> bool {
        if !self.floating_visible() {
            return false;
        }
        self.plugin_ui.close_dock(UiSlot::FloatingPanel);
        if let Some(focus) = self
            .plugin_ui
            .floating_return
            .take()
            .and_then(|handle| handle.upgrade())
        {
            focus.focus(window);
        } else {
            self.focus_composer(window);
        }
        true
    }

    pub(in crate::shell) fn floating_overlay(
        &self,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<gpui::Stateful<Div>> {
        if !self.floating_visible() {
            return None;
        }
        let slot = UiSlot::FloatingPanel;
        let surface = self.plugin_ui.surface(slot)?;
        let entry = self.plugin_surface(surface, slot)?;
        let Contribution::Ui { title, .. } = entry.view else {
            return None;
        };
        let viewport = window.viewport_size();
        let width = px(WIDTH).min(viewport.width - px(MARGIN * 2.)).max(px(0.));
        let height = px(HEIGHT)
            .min(viewport.height - px(TOP + MARGIN))
            .max(px(0.));
        let close = self.tr("关闭浮动面板", "Close floating panel");
        Some(
            div()
                .id("floating-plugin")
                .track_focus(self.plugin_ui.floating_focus.get()?)
                .capture_key_down(
                    cx.listener(|shell, event: &gpui::KeyDownEvent, window, cx| {
                        if event.keystroke.key == "escape"
                            && !event.keystroke.modifiers.modified()
                            && !event.is_held
                            && shell.dismiss_floating_panel(window)
                        {
                            cx.stop_propagation();
                            window.prevent_default();
                            cx.notify();
                        }
                    }),
                )
                .debug_selector(|| "floating-plugin".into())
                .absolute()
                .top(px(TOP))
                .right(px(MARGIN))
                .w(width)
                .h(height)
                .flex()
                .flex_col()
                .occlude()
                .overflow_hidden()
                .rounded(px(8.))
                .border_1()
                .border_color(self.palette.line)
                .bg(self.palette.bg)
                .shadow_md()
                .on_scroll_wheel(|_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .flex_none()
                        .px_2()
                        .py_1()
                        .gap_2()
                        .child(
                            self.text(
                                format!("{title} · {}", entry.plugin),
                                13.,
                                self.palette.text,
                            )
                            .flex_1()
                            .min_w_0()
                            .truncate(),
                        )
                        .child(
                            self.navigation_tooltip(
                                self.icon_button("floating-plugin-close", "x", 26.)
                                    .debug_selector(|| "floating-plugin-close".into())
                                    .tab_index(0)
                                    .on_click(cx.listener(|shell, _, window, cx| {
                                        if shell.dismiss_floating_panel(window) {
                                            cx.notify();
                                        }
                                        cx.stop_propagation();
                                    })),
                                close,
                            ),
                        ),
                )
                .children(self.plugin_panel_content(slot, window, cx)),
        )
    }
}

#[cfg(all(test, feature = "ui-tests"))]
#[gpui::test]
fn floating_panel_closes_without_changing_transcript_bounds(cx: &mut gpui::TestAppContext) {
    use crate::shell::workbench::Workbench;
    let cx = super::plugin_tabs_fixture(cx, true, true);
    let view = cx.update(|window, cx| {
        Workbench::from_window(window, cx)
            .unwrap()
            .read(cx)
            .active()
    });
    for (width, escape) in [(1440., true), (540., false)] {
        cx.simulate_resize(gpui::size(px(width), px(650.)));
        cx.run_until_parked();
        let scroll = cx.update(|_, cx| view.read(cx).transcript.scroll.clone());
        let before = (scroll.bounds(), scroll.offset());
        cx.update(|window, cx| {
            view.update(cx, |shell, cx| {
                let target = shell
                    .resolve_panel_target("workspace-demo".into(), "float".into())
                    .unwrap();
                shell.show_plugin_panel(target, window, cx);
            })
        });
        cx.run_until_parked();
        let bounds = cx.debug_bounds("floating-plugin").unwrap();
        assert!(
            bounds.left() >= px(0.) && bounds.right() <= px(width) && bounds.bottom() <= px(650.)
        );
        assert_eq!((scroll.bounds(), scroll.offset()), before);
        if escape {
            cx.simulate_keystrokes("escape");
        } else {
            let close = cx.debug_bounds("floating-plugin-close").unwrap().center();
            cx.simulate_click(close, Default::default());
        }
        cx.run_until_parked();
        cx.update(|_, cx| {
            assert!(
                !view.read(cx).plugin_ui.dock_open(UiSlot::FloatingPanel),
                "width {width}, escape {escape}"
            )
        });
        assert_eq!((scroll.bounds(), scroll.offset()), before);
    }
}

#[cfg(all(test, feature = "ui-tests"))]
#[path = "workspace_native_tests.rs"]
mod workspace_native_tests;
