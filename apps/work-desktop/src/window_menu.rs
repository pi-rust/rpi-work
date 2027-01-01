//! OS menus carry only host commands and host labels. Resolve the owner and its
//! current contributions again on the foreground thread before opening a panel.
use gpui::{App, EntityId, WindowId};
use work_plugin_api::UiSlot;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Target {
    pub window: WindowId,
    pub owner: EntityId,
    pub archives: u64,
    pub navigation: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Group {
    pub label: &'static str,
    pub items: Vec<(&'static str, UiSlot)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct WindowMenu {
    pub title: &'static str,
    pub groups: Vec<Group>,
}

#[derive(Default)]
struct Installed {
    menu: Option<WindowMenu>,
    target: Option<Target>,
}
impl gpui::Global for Installed {}

pub(crate) fn owns_menu(window: WindowId, cx: &App) -> bool {
    cx.try_global::<Installed>()
        .and_then(|state| state.target)
        .is_some_and(|target| target.window == window)
}

pub(crate) fn sync(menu: Option<WindowMenu>, target: Option<Target>, cx: &mut App) {
    let previous = cx.try_global::<Installed>();
    let changed = previous.and_then(|old| old.menu.as_ref()) != menu.as_ref();
    if !changed && previous.and_then(|old| old.target) == target {
        return;
    }
    if previous.is_none() {
        cx.on_window_closed(|cx| {
            if let Some(target) = cx.try_global::<Installed>().and_then(|state| state.target)
                && !cx.windows().iter().any(|w| w.window_id() == target.window)
            {
                sync(None, None, cx);
            }
        })
        .detach();
    }
    // GPUI 0.2.2 retains native action tags. Changing conversations only
    // updates the target. Never store a plugin, title or session in a tag.
    #[cfg(target_os = "macos")]
    if changed {
        crate::macos::set_window_menu(menu.as_ref(), cx);
    }
    #[cfg(target_os = "linux")]
    crate::linux_tray::set_window_menu(menu.clone().zip(target));
    #[cfg(target_os = "windows")]
    crate::windows_tray::set_window_menu(menu.clone().zip(target));
    cx.set_global(Installed { menu, target });
}

pub(crate) fn dispatch(target: Target, slot: UiSlot, cx: &mut App) {
    // Global GPUI actions may be bubbling through the very window we need.
    cx.defer(move |cx| {
        let Some(state) = cx.try_global::<Installed>() else {
            return;
        };
        if state.target != Some(target)
            || !state.menu.as_ref().is_some_and(|menu| {
                menu.groups
                    .iter()
                    .any(|g| g.items.iter().any(|(_, s)| *s == slot))
            })
        {
            return;
        }
        crate::Workbench::open_window_menu_panel(target, slot, cx);
    });
}

#[cfg(any(target_os = "macos", all(test, feature = "ui-tests")))]
#[derive(Clone, PartialEq, gpui::Action)]
#[action(no_json, no_register)]
struct OpenSurface(UiSlot);

#[cfg(any(target_os = "macos", all(test, feature = "ui-tests")))]
pub(crate) fn install(cx: &mut App) {
    cx.on_action(|action: &OpenSurface, cx| {
        if let Some(target) = cx.try_global::<Installed>().and_then(|s| s.target) {
            dispatch(target, action.0, cx);
        }
    });
}

#[cfg(any(target_os = "macos", all(test, feature = "ui-tests")))]
impl WindowMenu {
    pub(crate) fn native(&self) -> gpui::Menu {
        gpui::Menu {
            name: self.title.into(),
            items: self
                .groups
                .iter()
                .map(|group| {
                    gpui::MenuItem::submenu(gpui::Menu {
                        name: group.label.into(),
                        items: group
                            .items
                            .iter()
                            .map(|&(label, slot)| gpui::MenuItem::action(label, OpenSurface(slot)))
                            .collect(),
                    })
                })
                .collect(),
        }
    }
}

#[cfg(all(test, feature = "ui-tests"))]
pub(crate) fn snapshot(cx: &App) -> Option<(&WindowMenu, Target)> {
    let state = cx.try_global::<Installed>()?;
    Some((state.menu.as_ref()?, state.target?))
}
