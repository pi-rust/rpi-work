//! GPUI 0.2.2 retains debug rectangles across reusable frames. When testing
//! removal, tag only the requested selector for one synchronous paint pass.
#[cfg(all(test, feature = "ui-tests"))]
thread_local! {
    static PROBE:std::cell::Cell<Option<(&'static str,&'static str)>>=const {std::cell::Cell::new(None)};
}

pub(crate) fn selector(name: String) -> String {
    #[cfg(all(test, feature = "ui-tests"))]
    if let Some((target, key)) = PROBE.get()
        && name == target
    {
        return key.into();
    }
    name
}

#[cfg(all(test, feature = "ui-tests"))]
pub(crate) fn painted(cx: &mut gpui::VisualTestContext, name: &'static str) -> bool {
    bounds(cx, name).is_some()
}

#[cfg(all(test, feature = "ui-tests"))]
pub(crate) fn bounds(
    cx: &mut gpui::VisualTestContext,
    name: &'static str,
) -> Option<gpui::Bounds<gpui::Pixels>> {
    // The test context requires a static key. Only allocate one per assertion.
    let key: &'static str = format!("{name}/{}", uuid::Uuid::new_v4()).leak();
    PROBE.set(Some((name, key)));
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear();
    });
    PROBE.set(None);
    cx.debug_bounds(key)
}
