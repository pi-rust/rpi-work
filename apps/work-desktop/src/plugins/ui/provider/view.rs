use gpui::{Bounds, Pixels, Window};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    ffi::{CString, c_char, c_void},
    ptr::{self, NonNull},
};

unsafe extern "C" {
    fn work_workspace_create(
        parent: *mut c_void,
        port: u16,
        key: *const c_char,
        secret: *const c_char,
    ) -> *mut c_void;
    fn work_workspace_mount(raw: *mut c_void, parent: *mut c_void, x: f64, y: f64, w: f64, h: f64);
    fn work_mac_can_animate(view: *mut c_void) -> bool;
    fn work_workspace_separate_focus(raw: *mut c_void) -> i32;
    fn work_workspace_watch_drop(raw: *mut c_void);
    fn work_workspace_take_drop(raw: *mut c_void, x: f64, y: f64, w: f64, h: f64) -> i32;
    fn work_workspace_detached(raw: *mut c_void) -> i32;
    fn work_workspace_toggle_window(
        raw: *mut c_void,
        host: *mut c_void,
        title: *const c_char,
    ) -> i32;
    fn work_workspace_sleep_supported() -> i32;
    fn work_workspace_sleeping(raw: *mut c_void) -> i32;
    fn work_workspace_check_idle(raw: *mut c_void);
    fn work_workspace_state(raw: *mut c_void) -> i32;
    fn work_workspace_event(raw: *mut c_void, json: *const c_char);
    fn work_workspace_destroy(raw: *mut c_void);
    fn work_workspace_context(raw: *mut c_void, json: *const c_char);
    fn work_workspace_read(
        raw: *mut c_void,
        kind: i32,
        file: *const c_char,
        ctx: *mut c_void,
        cb: unsafe extern "C" fn(*mut c_void, *const u8, usize),
    );
}
fn parent(window: &Window) -> Option<NonNull<c_void>> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::AppKit(host) => Some(host.ns_view),
        _ => None,
    }
}

// All methods execute on the owning GPUI window's main thread. Each native
// call borrows the view; only Drop consumes its +1 retained reference.
pub(super) struct View(NonNull<c_void>);
#[derive(Clone, Copy)]
#[repr(i32)]
pub(super) enum Request {
    Snapshot,
    Selection,
    Diagnostics,
    Review,
    EditorContext,
    Recovery,
    DroppedPaths,
}

type Sender = tokio::sync::oneshot::Sender<Option<String>>;
unsafe extern "C" fn reply(ctx: *mut c_void, bytes: *const u8, len: usize) {
    // SAFETY: work_workspace_read invokes this callback exactly once, even on failure.
    let sender = unsafe { Box::from_raw(ctx.cast::<Sender>()) };
    let value = if bytes.is_null() || len == 0 || len > 15 * 1024 {
        None
    } else {
        // SAFETY: NSData owns these bytes until the callback returns.
        std::str::from_utf8(unsafe { std::slice::from_raw_parts(bytes, len) })
            .ok()
            .map(str::to_owned)
    };
    let _ = sender.send(value);
}
impl View {
    pub fn new(window: &Window, port: u16, cookie: &str, secret: &str) -> Option<Self> {
        let key = CString::new(cookie).ok()?;
        let secret = CString::new(secret).ok()?;
        // SAFETY: AppKit copies the strings synchronously.
        NonNull::new(unsafe {
            work_workspace_create(
                parent(window)?.as_ptr(),
                port,
                key.as_ptr(),
                secret.as_ptr(),
            )
        })
        .map(Self)
    }
    pub fn mount(&self, window: &Window, b: Bounds<Pixels>) {
        // SAFETY: the native view verifies its original window before attaching.
        unsafe {
            work_workspace_mount(
                self.0.as_ptr(),
                parent(window).map_or(ptr::null_mut(), NonNull::as_ptr),
                b.origin.x.into(),
                b.origin.y.into(),
                b.size.width.into(),
                b.size.height.into(),
            )
        }
    }
    pub fn hide(&self) {
        // SAFETY: null parent explicitly suspends presentation.
        unsafe { work_workspace_mount(self.0.as_ptr(), ptr::null_mut(), 0., 0., 0., 0.) }
    }
    pub fn separate_focus(&self) -> bool {
        // SAFETY: The workspace is an NSView owned by this UI-thread handle.
        // Reuse the same session lock and occlusion check as GPUI windows.
        unsafe {
            work_workspace_separate_focus(self.0.as_ptr()) != 0
                && work_mac_can_animate(self.0.as_ptr())
        }
    }
    pub fn watch_drop(&self) {
        // SAFETY: AppKit tracks only local gestures and removes its monitor on Drop.
        unsafe { work_workspace_watch_drop(self.0.as_ptr()) }
    }
    pub fn take_drop(&self, bounds: Option<Bounds<Pixels>>) -> bool {
        let b = bounds.unwrap_or_default();
        // SAFETY: the view consumes one release, including on a missing input area.
        unsafe {
            work_workspace_take_drop(
                self.0.as_ptr(),
                b.origin.x.into(),
                b.origin.y.into(),
                b.size.width.into(),
                b.size.height.into(),
            ) != 0
        }
    }
    pub fn detached(&self) -> bool {
        // SAFETY: The window and its view have the same main-thread lifetime.
        unsafe { work_workspace_detached(self.0.as_ptr()) != 0 }
    }
    pub fn toggle_window(&self, window: &Window, title: &str) -> bool {
        let (Some(owner), Ok(label)) = (parent(window), CString::new(title)) else {
            return false;
        };
        // SAFETY: AppKit verifies ownership and copies the title synchronously.
        unsafe {
            work_workspace_toggle_window(self.0.as_ptr(), owner.as_ptr(), label.as_ptr()) != 0
        }
    }
    pub fn sleep_supported() -> bool {
        // SAFETY: a platform availability check with no arguments.
        unsafe { work_workspace_sleep_supported() != 0 }
    }
    pub fn sleeping(&self) -> bool {
        // SAFETY: called on the owning UI thread while the view is retained.
        unsafe { work_workspace_sleeping(self.0.as_ptr()) != 0 }
    }
    pub fn check_idle(&self) {
        // SAFETY: callbacks retain the view and validate its mount generation.
        unsafe { work_workspace_check_idle(self.0.as_ptr()) }
    }
    pub fn state(&self) -> i32 {
        // SAFETY: the owned view is live for this borrow.
        unsafe { work_workspace_state(self.0.as_ptr()) }
    }
    pub fn read(&self, kind: Request) -> tokio::sync::oneshot::Receiver<Option<String>> {
        self.read_path(kind, None)
    }
    pub fn recovery(&self, path: &str) -> tokio::sync::oneshot::Receiver<Option<String>> {
        self.read_path(Request::Recovery, CString::new(path).ok())
    }
    fn read_path(
        &self,
        kind: Request,
        path: Option<CString>,
    ) -> tokio::sync::oneshot::Receiver<Option<String>> {
        let (send, recv) = tokio::sync::oneshot::channel();
        let ctx = Box::into_raw(Box::new(send));
        // SAFETY: the native callback owns the sender, not the Rust view.
        unsafe {
            work_workspace_read(
                self.0.as_ptr(),
                kind as i32,
                path.as_ref().map_or(ptr::null(), |p| p.as_ptr()),
                ctx.cast(),
                reply,
            )
        };
        recv
    }
    pub fn context(&self, data: &serde_json::Value) {
        if let Ok(payload) = CString::new(data.to_string()) {
            // SAFETY: payload is copied synchronously and treated as data.
            unsafe { work_workspace_context(self.0.as_ptr(), payload.as_ptr()) }
        }
    }
    pub fn event(&self, data: serde_json::Value) {
        if let Ok(payload) = CString::new(data.to_string()) {
            // SAFETY: the argument is copied as data, never evaluated as code.
            unsafe { work_workspace_event(self.0.as_ptr(), payload.as_ptr()) }
        }
    }
}
impl Drop for View {
    fn drop(&mut self) {
        // SAFETY: consumed once on the main thread.
        unsafe { work_workspace_destroy(self.0.as_ptr()) }
    }
}
