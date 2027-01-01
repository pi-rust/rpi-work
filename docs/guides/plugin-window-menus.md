# Plugin windows and system menus

[简体中文](plugin-window-menus.zh-CN.md)

The workbench lists only visible plugin panels. The Window menu and plugin entries in the Dock disappear when there are no matching contributions. Existing header buttons and the tray’s **Plugin actions and status…** entry remain available for their respective contributions.

- On macOS, open **Window** in the menu bar or right-click WorkrPi in the Dock and choose **Window**. When background mode hides the Dock icon, restore the workbench from the status bar.
- On Windows, right-click the notification area icon and choose **Window**.
- On Linux, choose **Window** in a tray that supports StatusNotifierItem submenus. Use the workbench header on desktops without a tray.

| Group | Entries and slots |
| --- | --- |
| Plugin views | **Plugin window** uses `workspace.window`, **Plugin dialog** uses `workspace.modal`, and **Plugin drawer** uses `workspace.drawer`. |
| Workspace activity | **Notifications** combines `workspace.notification.items` and `notification.actions`. **Recent items and recovery** combines `workspace.recent.items` and `workspace.recovery.actions`. **Review before quitting** uses `workspace.shutdown.review`. |
| Tray actions | `tray.menu` and `tray.status.items` share the existing tray entry. macOS also lists that panel under **Workspace activity**. |

Selecting a menu item opens a host panel. Choose a specific action inside that panel. Opening **Review before quitting** leaves the app running.

## Separate window

Choose **Plugin window** again to bring the existing window forward. Its toolbar shows clickable actions already declared for `workspace.window`. Scroll horizontally to reach additional actions. Static content stays in the body. Choose **Workbench** to return to the owning window. Use the close button or Esc to close the separate window. Tab and Shift+Tab move focus.

The owning workbench executes toolbar actions with the original slot, grant, connection and scope. Finish any dialog or input method composition first. Reopen the window after changing the binding or updating plugin registrations. The separate window hosts no panel WebView and does not accept form submissions.

## Implementation and verification

GPUI 0.2.2 exposes `App::set_menus` and `App::set_dock_menu` for the same host actions. Its `platform/mac/platform.rs` registers `applicationDockMenu:` and returns the menu through `handle_dock_menu`. WorkrPi keeps the existing delegate and termination guard. System menus use only localized host labels. The protocol, permissions and context fields stay unchanged. See the [outlet guide](work-plugin-outlets.md).

`workspace_native_tests` covers GPUI menu dispatch, locale changes, retired targets and toolbar clicks. The GPUI test platform does not draw OS menus. On each target system, check the menu bar, Dock or tray as applicable, remove the plugin and verify that its entries disappear. Check blocked interactions, switching windows and restoring the workbench as well.
