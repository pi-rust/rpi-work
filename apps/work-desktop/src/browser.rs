//! Workbench webpage tabs backed by system web views.

use gpui::{AnyElement, App, Context, Window, prelude::*, px};
use work_viewmodel::conversation::markdown::safe_href;

use super::{Shell, project_files::Tab};
use crate::icons::icon;

#[cfg(target_os = "macos")]
use mac::Surface;
#[cfg(not(target_os = "macos"))]
#[path = "browser_system.rs"]
mod system;
#[cfg(not(target_os = "macos"))]
use system::Surface;
#[cfg(target_os = "linux")]
pub(in crate::shell) use system::build_embedded_child;

#[path = "browser_interaction.rs"]
mod interaction;
pub(super) use interaction::{Interaction, Pending};

#[derive(Default)]
pub(super) struct Tabs {
    next_id: u64,
    items: Vec<(u64, Surface)>,
    #[cfg(target_os = "linux")]
    gtk_events: Option<gpui::Task<()>>,
}

impl Tabs {
    pub(super) fn restore_composer_focus(&self) {
        for (_, surface) in &self.items {
            surface.restore_focus();
        }
    }

    pub(super) fn hide_inactive(
        &self,
        active: Option<u64>,
        window: &Window,
        cx: &mut Context<Shell>,
    ) {
        for (id, surface) in &self.items {
            if Some(*id) != active {
                let surface = surface.clone();
                window.defer(cx, move |_, _| surface.hide());
            }
        }
    }
}

impl Shell {
    pub(super) fn selected_browser_tab(&self) -> Option<u64> {
        self.files
            .tab
            .browser_id()
            .filter(|_| self.plugin_ui.inspector.is_none())
    }

    pub(super) fn toggle_browser_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.exit_immersive(window);
        let drawer = self.inspector_uses_drawer(f32::from(window.viewport_size().width));
        self.sync_inspector_layout(drawer);
        if self.selected_browser_tab().is_some()
            && (self.overlay == Some(super::Overlay::Inspector) || self.desktop_inspector_open())
        {
            self.close_inspector_panel(window);
        } else {
            self.reveal_inspector(window);
            self.open_browser_from_search(window, cx);
        }
        cx.notify();
    }

    pub(super) fn browser_tabs(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = self.palette;
        gpui::div()
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .children(self.browser.items.iter().map(|(id, _)| {
                let id = *id;
                let tab = Tab::Browser(id);
                gpui::div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .rounded(px(7.0))
                    .when(self.selected_browser_tab() == Some(id), |row| {
                        row.bg(palette.subtle)
                    })
                    .child(
                        self.navigation_control(
                            self.button(("browser-tab", id), ""),
                            self.project_keyboard_enabled(),
                        )
                        .gap(px(5.0))
                        .child(icon("globe", 13.0, palette.muted))
                        .child(self.text(
                            format!("{} {id}", self.tr("网页", "Webpage")),
                            12.0,
                            palette.text,
                        ))
                        .on_click(
                            cx.listener(move |shell, _, _, cx| shell.show_project_tab(tab, cx)),
                        ),
                    )
                    .child(
                        self.navigation_tooltip(
                            self.navigation_control(
                                self.button(("close-browser-tab", id), "")
                                    .w(px(24.0))
                                    .px_0()
                                    .child(icon("x", 14.0, palette.muted)),
                                self.project_keyboard_enabled(),
                            ),
                            format!("{} {id}", self.tr("关闭网页", "Close Webpage")),
                        )
                        .on_click(cx.listener(
                            move |shell, _, window, cx| {
                                shell.close_browser_tab(id, window, cx);
                            },
                        )),
                    )
            }))
            .child(
                self.navigation_tooltip(
                    self.navigation_control(
                        self.icon_button("add-browser-tab", "plus", 24.0),
                        self.project_keyboard_enabled(),
                    ),
                    self.tr("打开网页", "Open Webpage"),
                )
                .on_click(cx.listener(|shell, _, window, cx| {
                    shell.add_browser_tab(None, window, cx);
                })),
            )
    }

    pub(super) fn close_browser_tab(
        &mut self,
        id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(index) = self.browser.items.iter().position(|(key, _)| *key == id) else {
            return false;
        };
        let (_, surface) = self.browser.items.remove(index);
        window.defer(cx, move |_, _| drop(surface));
        if self.files.tab == Tab::Browser(id) {
            let next = self
                .browser
                .items
                .get(index)
                .or_else(|| self.browser.items.last());
            self.files.tab = next.map_or(Tab::Files, |(id, _)| Tab::Browser(*id));
            self.reset_project_files(cx);
        }
        self.inspector_focus.focus(window);
        cx.notify();
        true
    }

    pub(super) fn browser_ids(&self) -> Vec<u64> {
        self.browser.items.iter().map(|(id, _)| *id).collect()
    }
    pub(super) fn browser_history(&self, id: u64, forward: bool) -> bool {
        self.browser
            .items
            .iter()
            .find(|(key, _)| *key == id)
            .is_some_and(|(_, s)| s.history(forward))
    }
    pub(super) fn desktop_navigate(
        &self,
        id: u64,
        url: String,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((_, surface)) = self.browser.items.iter().find(|(key, _)| *key == id) else {
            return false;
        };
        #[cfg(target_os = "macos")]
        surface.navigate(&url);
        #[cfg(not(target_os = "macos"))]
        {
            surface
                .address
                .update(cx, |input, cx| input.set_value(url.clone(), _window, cx));
            surface.navigate(url);
        }
        cx.notify();
        true
    }
    fn tool_surface(&self, id: u64) -> Result<&Surface, String> {
        self.browser
            .items
            .iter()
            .find(|(key, _)| *key == id)
            .map(|(_, s)| s)
            .ok_or_else(|| "Unknown browser tab".into())
    }

    pub(super) fn browser_interaction(
        &self,
        id: u64,
        action: Interaction,
        window: &Window,
    ) -> Result<Pending, String> {
        self.check_visible_browser(id, window)?;
        Pending::start(self.tool_surface(id)?, id, action)
    }

    fn check_visible_browser(&self, id: u64, window: &Window) -> Result<(), String> {
        let visible = if self.inspector_uses_drawer(f32::from(window.viewport_size().width)) {
            self.overlay == Some(super::Overlay::Inspector)
        } else {
            self.desktop_inspector_open()
        };
        if self.selected_browser_tab() != Some(id)
            || !visible
            || self.immersive
            || !self.browser_surface_available()
        {
            return Err("Select and reveal this browser tab first".into());
        }
        Ok(())
    }

    pub(super) fn set_browser_viewport(
        &self,
        id: u64,
        mobile: bool,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        self.tool_surface(id)?.set_mobile(mobile)?;
        cx.notify();
        Ok(())
    }

    pub(super) fn browser_external(&self, id: u64, cx: &mut Context<Self>) -> Result<(), String> {
        let surface = self.tool_surface(id)?;
        #[cfg(target_os = "macos")]
        {
            let _ = cx;
            if !surface.open_external() {
                return Err("No HTTP(S) page could be opened externally".into());
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            let url = surface
                .external_url(None)
                .ok_or("No navigated HTTP(S) page")?;
            cx.open_url(&url);
        }
        Ok(())
    }

    #[cfg(target_os = "macos")]
    pub(super) fn set_browser_annotation(
        &self,
        id: u64,
        enabled: bool,
        window: &Window,
    ) -> Result<(), String> {
        if enabled {
            self.check_visible_browser(id, window)?;
        }
        if self
            .tool_surface(id)?
            .set_annotation(enabled, self.navigation_revision)
        {
            Ok(())
        } else {
            Err("Select a loaded webpage in the current session to start annotation".into())
        }
    }

    pub(super) fn reload_browser_tab(&self, id: u64) -> bool {
        self.browser
            .items
            .iter()
            .find(|(key, _)| *key == id)
            .is_some_and(|(_, surface)| surface.reload())
    }

    pub(super) fn open_browser_from_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self
            .files
            .tab
            .browser_id()
            .or_else(|| self.browser.items.last().map(|(id, _)| *id))
        {
            self.show_project_tab(Tab::Browser(id), cx);
        } else {
            self.add_browser_tab(None, window, cx);
        }
    }

    pub(super) fn open_message_link(url: &str, window: &mut Window, cx: &mut App) {
        let Some(url) = safe_href(url) else { return };
        #[cfg(not(target_os = "macos"))]
        if !system::can_embed() {
            cx.open_url(&url);
            return;
        }
        let shell = window
            .root::<gpui_component::Root>()
            .flatten()
            .and_then(|root| crate::workbench(root.read(cx)));
        if let Some(shell) = shell {
            shell.update(cx, |shell, cx| {
                shell.add_browser_tab(Some(url), window, cx);
                cx.notify();
            });
        } else {
            cx.open_url(&url);
        }
    }

    #[cfg(target_os = "macos")]
    pub(super) fn add_browser_tab(
        &mut self,
        url: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (sender, mut selection) = tokio::sync::mpsc::channel(4);
        let Some(surface) = mac::Surface::new(sender) else {
            if let Some(url) = url {
                cx.open_url(&url);
            }
            return;
        };
        if let Some(url) = url {
            self.reveal_inspector(window);
            surface.navigate(&url);
        }
        self.browser.next_id += 1;
        let id = self.browser.next_id;
        self.browser.items.push((id, surface));
        self.show_project_tab(Tab::Browser(id), cx);
        cx.spawn_in(window, async move |this, cx| {
            while let Some(selected) = selection.recv().await {
                let _ = cx.update(|window, cx| {
                    let _ = this.update(cx, |shell, cx| {
                        let visible = if shell
                            .inspector_uses_drawer(f32::from(window.viewport_size().width))
                        {
                            shell.overlay == Some(super::Overlay::Inspector)
                        } else {
                            shell.desktop_inspector_open()
                        };
                        if visible
                            && !shell.immersive
                            && !shell.search_input_open()
                            && !shell.session_context.open
                            && !shell.composer_config.menu_open()
                            && shell.selected_browser_tab() == Some(id)
                            && shell.navigation_revision == selected.scope
                            && shell.frame.is_some()
                            && shell.session.is_some()
                        {
                            shell.open_page_comment(selected.location, window, cx);
                        }
                    });
                });
            }
        })
        .detach();
    }

    #[cfg(not(target_os = "macos"))]
    pub(super) fn add_browser_tab(
        &mut self,
        url: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use gpui_component::input::{InputEvent, InputState};
        let placeholder = self.tr("输入 HTTP(S) 地址", "Enter an HTTP(S) address");
        let address = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        self.browser.next_id += 1;
        let id = self.browser.next_id;
        let address_events = cx.subscribe(&address, move |shell, _, event, cx| {
            if matches!(event, InputEvent::PressEnter { secondary: false }) {
                shell.navigate_browser(id, cx);
            }
        });
        self.browser
            .items
            .push((id, Surface::new(address.clone(), address_events)));
        self.show_project_tab(Tab::Browser(id), cx);
        if let Some(url) = url {
            self.reveal_inspector(window);
            address.update(cx, |input, cx| input.set_value(url, window, cx));
            self.navigate_browser(id, cx);
        } else {
            address.update(cx, |input, cx| input.focus(window, cx));
        }
    }

    #[cfg(not(target_os = "macos"))]
    fn navigate_browser(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some((_, surface)) = self.browser.items.iter().find(|(key, _)| *key == id) else {
            return;
        };
        if let Some(url) = safe_href(surface.address.read(cx).value().trim()) {
            if !system::can_embed() {
                cx.open_url(&url);
                surface.navigate(url);
                cx.notify();
                return;
            }
            surface.navigate(url);
            #[cfg(target_os = "linux")]
            self.ensure_gtk_events(cx);
        } else {
            surface.hide();
            surface.set_notice(Some(
                self.tr(
                    "请输入完整的 HTTP(S) 地址。",
                    "Enter a complete HTTP(S) address.",
                )
                .into(),
            ));
        }
        cx.notify();
    }

    #[cfg(target_os = "linux")]
    pub(in crate::shell) fn ensure_gtk_events(&mut self, cx: &mut Context<Self>) {
        if self.browser.gtk_events.is_some() {
            return;
        }
        let timer = cx.background_executor().clone();
        self.browser.gtk_events = Some(cx.spawn(async move |_, _| {
            loop {
                timer.timer(std::time::Duration::from_millis(16)).await;
                if gtk::is_initialized_main_thread() {
                    for _ in 0..32 {
                        if !gtk::events_pending() {
                            break;
                        }
                        gtk::main_iteration_do(false);
                    }
                }
            }
        }));
    }

    pub(super) fn browser_surface_available(&self) -> bool {
        self.project_keyboard_enabled()
            && !self.composer_config.menu_open()
            && !self.plugin_ui.inspector_menu
            && !self.plugin_ui.view_menu
            && !self.node_share.is_background()
    }

    pub(super) fn browser_contents(&self, id: u64, cx: &Context<Self>) -> AnyElement {
        #[cfg(target_os = "macos")]
        let _ = cx;
        if !self.browser_surface_available() {
            return gpui::div().flex_1().into_any_element();
        }
        let Some((_, surface)) = self.browser.items.iter().find(|(key, _)| *key == id) else {
            return gpui::div().into_any_element();
        };
        #[cfg(not(target_os = "macos"))]
        {
            self.system_browser_contents(id, surface, cx)
        }
        #[cfg(target_os = "macos")]
        {
            let dark = self.dark;
            let scope = self.navigation_revision;
            let annotatable = self.frame.is_some() && self.session.is_some();
            let surface = surface.clone();
            gpui::canvas(
                |_, _, _| (),
                move |bounds, (), window, cx| {
                    // AppKit responder changes run after the GPUI element tree has been drawn.
                    window.defer(cx, move |window, _| {
                        surface.mount(window, bounds, dark, scope, annotatable)
                    });
                },
            )
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .into_any_element()
        }
    }

    #[cfg(not(target_os = "macos"))]
    fn system_browser_contents(
        &self,
        id: u64,
        surface: &Surface,
        cx: &Context<Self>,
    ) -> AnyElement {
        use gpui_component::input::Input;
        let address = surface.address.clone();
        let external = surface.clone();
        let mobile = surface.mobile();
        let preview = surface.clone();
        let notice = surface.notice().or_else(|| {
            (!system::can_embed()).then(|| {
                self.tr(
                    "此会话中的网页在默认浏览器中打开。",
                    "Webpages open in the default browser in this session.",
                )
                .into()
            })
        });
        let failure = self.tr(
            "无法在右栏显示。可以用默认浏览器打开。",
            "Could not show the page here. You can open it in your default browser.",
        );
        let palette = self.palette;
        let keyboard = self.project_keyboard_enabled();
        let control = |key, glyph, label| {
            self.navigation_tooltip(
                self.navigation_control(self.icon_button(key, glyph, 26.0), keyboard),
                label,
            )
        };
        gpui::div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .child(
                gpui::div()
                    .id(("webpage-address", id))
                    .flex()
                    .flex_none()
                    .items_center()
                    .flex_wrap()
                    .gap(px(3.0))
                    .px_2()
                    .py_1()
                    .border_b_1()
                    .border_color(palette.line)
                    .when(system::can_embed(), |bar| {
                        bar.child(
                            control("web-back", "chevron-left", self.tr("后退", "Back")).on_click(
                                cx.listener(move |shell, _, _, _| {
                                    shell.browser_history(id, false);
                                }),
                            ),
                        )
                        .child(
                            control("web-forward", "chevron-right", self.tr("前进", "Forward"))
                                .on_click(cx.listener(move |shell, _, _, _| {
                                    shell.browser_history(id, true);
                                })),
                        )
                        .child(
                            control(
                                "web-reload",
                                "refresh-cw",
                                self.tr("刷新网页", "Reload Page"),
                            )
                            .on_click(cx.listener(
                                move |shell, _, _, _| {
                                    shell.reload_browser_tab(id);
                                },
                            )),
                        )
                    })
                    .child(
                        gpui::div()
                            .flex_1()
                            .min_w(px(92.0))
                            .child(Input::new(&address)),
                    )
                    .when(system::can_embed(), |bar| {
                        let mode = if mobile {
                            self.tr("切换到自适应视口", "Use Full Width")
                        } else {
                            self.tr("切换到移动视口", "Use Mobile Width")
                        };
                        bar.child(
                            control(
                                "preview-webpage",
                                "arrow-right",
                                self.tr("打开地址", "Go to Address"),
                            )
                            .on_click(
                                cx.listener(move |shell, _, _, cx| shell.navigate_browser(id, cx)),
                            ),
                        )
                        .child(
                            control("web-viewport", "smartphone", mode)
                                .when(mobile, |button| button.bg(palette.subtle))
                                .on_click(cx.listener(move |shell, _, _, cx| {
                                    let _ = shell.set_browser_viewport(id, !mobile, cx);
                                })),
                        )
                    })
                    .child(
                        control(
                            "open-webpage-externally",
                            "arrow-up-right",
                            self.tr("在默认浏览器中打开", "Open in Default Browser"),
                        )
                        .on_click(move |_, _, cx| {
                            let entered = external.address.read(cx).value();
                            let url = external.external_url(Some(entered.as_ref()));
                            if let Some(url) = url {
                                cx.open_url(&url);
                            }
                        }),
                    ),
            )
            .child(if let Some(notice) = notice {
                gpui::div()
                    .p_3()
                    .text_size(px(12.))
                    .text_color(palette.muted)
                    .child(notice)
                    .into_any_element()
            } else {
                gpui::canvas(
                    |_, _, _| (),
                    move |bounds, (), window, cx| {
                        window.defer(cx, move |window, _| preview.mount(window, bounds, failure));
                    },
                )
                .flex_1()
                .min_h_0()
                .w_full()
                .into_any_element()
            })
            .into_any_element()
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use std::{
        ffi::{CStr, CString, c_char, c_void},
        ptr::NonNull,
        rc::Rc,
    };
    use tokio::sync::mpsc::Sender;

    use gpui::{Bounds, Pixels, Window};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    type Completion = unsafe extern "C" fn(*mut c_void, bool, *const u8, usize);
    unsafe extern "C" {
        fn work_browser_create(
            context: *const c_void,
            callback: unsafe extern "C" fn(*const c_void, u64, *const c_char),
        ) -> *mut c_void;
        fn work_browser_mount(
            view: *mut c_void,
            parent: *mut c_void,
            x: f64,
            y: f64,
            width: f64,
            height: f64,
            dark: bool,
            scope: u64,
            annotatable: bool,
        );
        fn work_browser_navigate(view: *mut c_void, url: *const c_char);
        fn work_browser_history(view: *mut c_void, forward: bool) -> bool;
        fn work_browser_reload(view: *mut c_void) -> bool;
        fn work_browser_set_mobile(view: *mut c_void, mobile: bool);
        fn work_browser_annotation(view: *mut c_void, enabled: bool, scope: u64) -> bool;
        fn work_browser_open_external(view: *mut c_void) -> bool;
        fn work_browser_page_size(view: *mut c_void, width: *mut u32, height: *mut u32) -> bool;
        fn work_browser_snapshot(view: *mut c_void, context: *mut c_void, done: Completion);
        fn work_browser_gesture(
            view: *mut c_void,
            script: *const c_char,
            context: *mut c_void,
            done: Completion,
        );
        fn work_browser_restore_focus(view: *mut c_void);
        fn work_browser_hide(view: *mut c_void);
        fn work_browser_destroy(view: *mut c_void);
    }

    pub(super) struct Selection {
        pub(super) scope: u64,
        pub(super) location: String,
    }

    unsafe extern "C" fn selected(context: *const c_void, scope: u64, location: *const c_char) {
        // SAFETY: WorkBrowser borrows the boxed sender until destroy, and the string for this call only.
        let sender = unsafe { &*context.cast::<Sender<Selection>>() };
        let location = unsafe { CStr::from_ptr(location) };
        if let Ok(location) = location.to_str() {
            let _ = sender.try_send(Selection {
                scope,
                location: location.to_owned(),
            });
        }
    }

    unsafe extern "C" fn completed(
        context: *mut c_void,
        success: bool,
        bytes: *const u8,
        len: usize,
    ) {
        // Each native operation calls this once. The byte slice is borrowed for the callback only.
        let tx = unsafe { Box::from_raw(context.cast::<super::interaction::Sender>()) };
        let result = if !success {
            Err("The webpage could not complete the operation".to_owned())
        } else if len == 0 {
            Ok(Vec::new())
        } else if bytes.is_null() || len > 40 * 1024 * 1024 {
            Err("Invalid browser snapshot size".to_owned())
        } else {
            Ok(unsafe { std::slice::from_raw_parts(bytes, len) }.to_vec())
        };
        let _ = tx.send(result);
    }

    #[derive(Clone)]
    pub(super) struct Surface(Rc<View>);

    struct View {
        native: NonNull<c_void>,
        _sender: Box<Sender<Selection>>,
    }

    impl Surface {
        pub(super) fn new(sender: Sender<Selection>) -> Option<Self> {
            let sender = Box::new(sender);
            // SAFETY: GPUI invokes the click handler on the AppKit main thread. The allocation
            // stays live until View::drop clears the native callback.
            let native = NonNull::new(unsafe {
                work_browser_create(std::ptr::from_ref(&*sender).cast(), selected)
            })?;
            Some(Self(Rc::new(View {
                native,
                _sender: sender,
            })))
        }

        pub(super) fn mount(
            &self,
            window: &Window,
            bounds: Bounds<Pixels>,
            dark: bool,
            scope: u64,
            annotatable: bool,
        ) {
            let Ok(handle) = HasWindowHandle::window_handle(window) else {
                return;
            };
            let RawWindowHandle::AppKit(host) = handle.as_raw() else {
                return;
            };
            if bounds.size.width <= gpui::px(0.0) || bounds.size.height <= gpui::px(0.0) {
                self.hide();
                return;
            }
            // SAFETY: The handle borrows the NSView from this live GPUI window. The surface
            // is owned by the Rc and all AppKit access is on the main thread.
            unsafe {
                work_browser_mount(
                    self.0.native.as_ptr(),
                    host.ns_view.as_ptr(),
                    bounds.origin.x.into(),
                    bounds.origin.y.into(),
                    bounds.size.width.into(),
                    bounds.size.height.into(),
                    dark,
                    scope,
                    annotatable,
                );
            }
        }

        pub(super) fn set_mobile(&self, mobile: bool) -> Result<(), String> {
            unsafe { work_browser_set_mobile(self.0.native.as_ptr(), mobile) };
            Ok(())
        }
        pub(super) fn set_annotation(&self, enabled: bool, scope: u64) -> bool {
            unsafe { work_browser_annotation(self.0.native.as_ptr(), enabled, scope) }
        }
        pub(super) fn open_external(&self) -> bool {
            unsafe { work_browser_open_external(self.0.native.as_ptr()) }
        }
        pub(super) fn page_size(&self) -> Option<(u32, u32)> {
            let (mut w, mut h) = (0, 0);
            unsafe { work_browser_page_size(self.0.native.as_ptr(), &mut w, &mut h) }
                .then_some((w, h))
        }
        pub(super) fn screenshot(&self, tx: super::interaction::Sender) -> Result<(), String> {
            unsafe {
                work_browser_snapshot(
                    self.0.native.as_ptr(),
                    Box::into_raw(Box::new(tx)).cast(),
                    completed,
                )
            };
            Ok(())
        }
        pub(super) fn gesture(
            &self,
            script: &str,
            tx: super::interaction::Sender,
        ) -> Result<(), String> {
            let script = CString::new(script).map_err(|_| "Invalid browser interaction")?;
            unsafe {
                work_browser_gesture(
                    self.0.native.as_ptr(),
                    script.as_ptr(),
                    Box::into_raw(Box::new(tx)).cast(),
                    completed,
                )
            };
            Ok(())
        }
        pub(super) fn history(&self, forward: bool) -> bool {
            unsafe { work_browser_history(self.0.native.as_ptr(), forward) }
        }
        pub(super) fn reload(&self) -> bool {
            unsafe { work_browser_reload(self.0.native.as_ptr()) }
        }

        pub(super) fn navigate(&self, url: &str) {
            let Ok(url) = CString::new(url) else { return };
            // SAFETY: The surface is retained and AppKit copies the URL on the main thread.
            unsafe { work_browser_navigate(self.0.native.as_ptr(), url.as_ptr()) };
        }

        pub(super) fn restore_focus(&self) {
            // SAFETY: This surface is retained and focus changes run on AppKit's main thread.
            unsafe { work_browser_restore_focus(self.0.native.as_ptr()) };
        }

        pub(super) fn hide(&self) {
            // SAFETY: The Rc retains the AppKit view and its use stays on the main thread.
            unsafe { work_browser_hide(self.0.native.as_ptr()) };
        }
    }

    impl Drop for View {
        fn drop(&mut self) {
            // SAFETY: Only the final Rc drop releases the retained native view.
            unsafe { work_browser_destroy(self.native.as_ptr()) };
        }
    }
}
