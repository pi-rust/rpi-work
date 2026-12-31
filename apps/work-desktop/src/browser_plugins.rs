//! Host controls for browser plugins. Webpage data stays behind the bound panel bridge.
use super::{AnyElement, Context, PopupMenuItem, Shell, UiSlot};
use gpui::{div, prelude::*, px};

// Leave room for the native view even with several contributions in a narrow inspector.
const TOOLBAR_MAX_HEIGHT: f32 = 96.;
const INSPECTOR_MAX_HEIGHT: f32 = 160.;
const PAGE_CONTROLS: &[UiSlot] = &[
    UiSlot::BrowserAddressActions,
    UiSlot::BrowserHistoryActions,
    UiSlot::BrowserBookmarksProviders,
    UiSlot::BrowserPageActions,
    UiSlot::BrowserContextMenu,
    UiSlot::BrowserSelectionActions,
    UiSlot::BrowserScreenshotActions,
    UiSlot::BrowserDownloadActions,
];

impl Shell {
    pub(super) fn browser_plugin_outlet(
        &self,
        slot: UiSlot,
        id: u64,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        // Never let the menu of a background tab act on the foreground page.
        if self.selected_browser_tab() != Some(id) {
            return None;
        }
        let outlet = self.plugin_outlet(slot, Some(&id.to_string()), cx)?;
        Some(
            div()
                .debug_selector(move || slot.wire_name().to_owned())
                .min_w_0()
                .child(outlet)
                .into_any_element(),
        )
    }

    pub(super) fn browser_plugin_tab_menu(
        &self,
        id: u64,
        cx: &Context<Self>,
    ) -> Option<PopupMenuItem> {
        let slot = UiSlot::BrowserTabMenu;
        let _ = self.browser_plugin_outlet(slot, id, cx)?;
        let owner = cx.weak_entity();
        // PopupMenu is a separate view. Revalidate the tab and registration on redraw.
        Some(PopupMenuItem::element(move |_, cx| {
            div().children(
                owner
                    .update(cx, |shell, cx| shell.browser_plugin_outlet(slot, id, cx))
                    .ok()
                    .flatten(),
            )
        }))
    }

    pub(super) fn browser_plugin_contents(
        &self,
        id: u64,
        page: AnyElement,
        cx: &Context<Self>,
    ) -> AnyElement {
        // One toolbar per active page, including tiled layouts and native macOS address bars.
        let controls = PAGE_CONTROLS
            .iter()
            .filter_map(|&slot| self.browser_plugin_outlet(slot, id, cx))
            .collect::<Vec<_>>();
        let sections = self.browser_plugin_outlet(UiSlot::BrowserInspectorSections, id, cx);
        if controls.is_empty() && sections.is_none() {
            return page;
        }
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .when(!controls.is_empty(), |body| {
                body.child(
                    div()
                        .id(("browser-plugin-controls", id))
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_1()
                        .px_2()
                        .py_1()
                        .border_b_1()
                        .border_color(self.palette.line)
                        .max_h(px(TOOLBAR_MAX_HEIGHT))
                        .overflow_y_scroll()
                        .children(controls),
                )
            })
            .child(page)
            .when_some(sections, |body, sections| {
                body.child(
                    div()
                        .id(("browser-plugin-inspector", id))
                        .max_h(px(INSPECTOR_MAX_HEIGHT))
                        .overflow_y_scroll()
                        .border_t_1()
                        .border_color(self.palette.line)
                        .child(sections),
                )
            })
            .into_any_element()
    }
}

#[cfg(all(test, feature = "ui-tests"))]
mod tests {
    use super::*;
    use crate::shell::{desktop_plugins::Store, project_files::Tab};
    use serde_json::json;

    fn browser_store() -> Store {
        let mut contributions = vec![json!({
            "type":"ui", "id":"panel", "scope":"device", "title":"Browser panel",
            "slot":"inspector.tabs", "text":"Test panel"
        })];
        for (index, slot) in UiSlot::ALL
            .iter()
            .filter(|slot| {
                slot.wire_name().starts_with("browser.")
                    && !matches!(slot, UiSlot::BrowserMenu | UiSlot::BrowserToolbar)
            })
            .enumerate()
        {
            contributions.push(json!({
                "type":"ui", "id":format!("control-{index}"), "slot":slot,
                "title":format!("B{index}"), "scope":"device",
                "action":{"type":"openPanel", "target":"panel"}
            }));
        }
        let record = json!({
            "manifest":{
                "schemaVersion":2, "id":"browser-test", "name":"Browser test", "version":"1.0.0",
                "engines":{"work":"^0.1.39"}, "contributions":contributions
            },
            "enabled":true, "sha256":"a".repeat(64)
        });
        Store(serde_json::from_value(json!({"records":[record]})).unwrap())
    }

    #[gpui::test]
    fn browser_outlets_follow_the_selected_tab_and_open_only_on_click(
        cx: &mut gpui::TestAppContext,
    ) {
        let (shell, cx) = super::super::browser_test_window(cx);
        cx.update(|_, cx| {
            shell.update(cx, |shell, cx| {
                // No native web view or origin. Opening a panel must not grant page access.
                shell.show_project_tab(Tab::Browser(7), cx);
                assert!(shell.browser_plugin_tab_menu(7, cx).is_none());
                shell.desktop_plugins.set_archives(browser_store());
                assert!(shell.browser_plugin_tab_menu(8, cx).is_none());
                assert!(
                    shell
                        .browser_plugin_outlet(UiSlot::BrowserTabDecorations, 8, cx)
                        .is_none()
                );
                assert!(
                    shell
                        .browser_plugin_outlet(UiSlot::BrowserTabDecorations, 7, cx)
                        .is_some()
                );
                cx.notify();
            });
        });
        cx.run_until_parked();
        for slot in PAGE_CONTROLS.iter().copied().chain([
            UiSlot::BrowserInspectorSections,
            UiSlot::BrowserProfileActions,
        ]) {
            assert!(cx.debug_bounds(slot.wire_name()).is_some(), "{slot:?}");
        }
        for slot in [
            UiSlot::BrowserSelectionActions,
            UiSlot::BrowserScreenshotActions,
            UiSlot::BrowserTabMenu,
        ] {
            cx.update(|window, cx| {
                shell.update(cx, |shell, cx| {
                    shell.show_project_tab(Tab::Browser(7), cx);
                    if slot == UiSlot::BrowserTabMenu {
                        shell.open_browser_tab_context_menu(
                            7,
                            gpui::point(px(1050.), px(120.)),
                            window,
                            cx,
                        );
                    }
                    assert!(shell.plugin_ui.inspector.is_none());
                })
            });
            cx.run_until_parked();
            let bounds = cx
                .debug_bounds(slot.wire_name())
                .unwrap_or_else(|| panic!("missing {slot:?}"));
            cx.simulate_click(bounds.center(), Default::default());
            cx.run_until_parked();
            cx.update(|_, cx| {
                let shell = shell.read(cx);
                assert_eq!(
                    shell.desktop_plugin_panels()["panels"][0]["selected"],
                    true,
                    "{slot:?}"
                );
                assert!(!shell.plugin_browser_bound(7));
            });
        }
    }
}
