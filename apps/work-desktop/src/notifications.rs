//! Delivery of task results through the desktop notification service.

use gpui::BackgroundExecutor;

pub(crate) fn show(message: &'static str, _background: &BackgroundExecutor) {
    #[cfg(target_os = "windows")]
    crate::windows_tray::notify(message);
    #[cfg(target_os = "macos")]
    crate::macos::notify(message);
    #[cfg(target_os = "linux")]
    _background
        .spawn(async move {
            let _ = std::process::Command::new("notify-send")
                .args([
                    "--app-name",
                    crate::PRODUCT_NAME,
                    "--",
                    crate::PRODUCT_NAME,
                    message,
                ])
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
        })
        .detach();
}
