//! Embed a local Quick Look document in the bounds of the GPUI inspector.
use gpui::{AnyElement, Bounds, Pixels, Window, canvas, prelude::*};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    ffi::{CString, c_char, c_void},
    path::Path,
    ptr::NonNull,
    rc::Rc,
};

unsafe extern "C" {
    fn work_file_preview_create(path: *const c_char) -> *mut c_void;
    fn work_file_preview_mount(
        view: *mut c_void,
        parent: *mut c_void,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        dark: bool,
    );
    fn work_file_preview_hide(view: *mut c_void);
    fn work_file_preview_destroy(view: *mut c_void);
}

pub(super) struct Surface(Rc<View>);
struct View(NonNull<c_void>);

impl Surface {
    pub(super) fn new(path: &Path) -> Option<Self> {
        use std::os::unix::ffi::OsStrExt;
        let path = CString::new(path.as_os_str().as_bytes()).ok()?;
        // AppKit returns a retained preview view on the UI thread.
        Some(Self(Rc::new(View(NonNull::new(unsafe {
            work_file_preview_create(path.as_ptr())
        })?))))
    }

    pub(super) fn hide(&self) {
        unsafe { work_file_preview_hide(self.0.0.as_ptr()) }
    }

    pub(super) fn element(&self, dark: bool) -> AnyElement {
        let view = self.0.clone();
        canvas(
            |_, _, _| (),
            move |bounds, (), window, cx| {
                window.defer(cx, move |window, _| view.mount(window, bounds, dark));
            },
        )
        .flex_1()
        .w_full()
        .min_h_0()
        .into_any_element()
    }
}

impl View {
    fn mount(&self, window: &Window, bounds: Bounds<Pixels>, dark: bool) {
        let Ok(handle) = HasWindowHandle::window_handle(window) else {
            return;
        };
        let RawWindowHandle::AppKit(host) = handle.as_raw() else {
            return;
        };
        // The view and its GPUI host are both live on the main thread.
        unsafe {
            work_file_preview_mount(
                self.0.as_ptr(),
                host.ns_view.as_ptr(),
                bounds.origin.x.into(),
                bounds.origin.y.into(),
                bounds.size.width.into(),
                bounds.size.height.into(),
                dark,
            );
        }
    }
}

impl Drop for View {
    fn drop(&mut self) {
        unsafe {
            work_file_preview_destroy(self.0.as_ptr());
        }
    }
}
