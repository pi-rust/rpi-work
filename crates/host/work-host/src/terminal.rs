//! Open the host's terminal at a directory selected by the desktop.

use std::{
    io,
    path::Path,
    process::{Command, Stdio},
};

/// Start a system terminal in an existing local directory.
///
/// # Errors
/// Returns an error when the directory is unavailable or no launcher can start.
pub fn open_project_terminal(directory: &Path) -> io::Result<()> {
    let directory = directory.canonicalize()?;
    if !directory.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::NotADirectory,
            "project directory required",
        ));
    }
    let mut child = launch(&directory)?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

fn command(executable: &str, directory: &Path) -> Command {
    let mut command = Command::new(executable);
    command
        .current_dir(directory)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
}

#[cfg(target_os = "macos")]
fn launch(directory: &Path) -> io::Result<std::process::Child> {
    command("/usr/bin/open", directory)
        .args(["-a", "Terminal"])
        .arg(directory)
        .spawn()
}

#[cfg(windows)]
fn launch(directory: &Path) -> io::Result<std::process::Child> {
    use std::os::windows::process::CommandExt;
    const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
    // PowerShell cannot reliably resolve relative paths from a verbatim cwd.
    let normal = windows_shell_path(directory).filter(|path| {
        path.canonicalize()
            .is_ok_and(|canonical| canonical == directory)
    });
    let directory = normal.as_deref().unwrap_or(directory);
    command("wt.exe", directory)
        .arg("-d")
        .arg(directory)
        .spawn()
        .or_else(|_| {
            Command::new("cmd.exe")
                .current_dir(directory)
                .creation_flags(CREATE_NEW_CONSOLE)
                .spawn()
        })
}

#[cfg(windows)]
fn windows_shell_path(directory: &Path) -> Option<std::path::PathBuf> {
    let path = directory.to_str()?.strip_prefix(r"\\?\")?;
    if let Some(share) = path.strip_prefix(r"UNC\") {
        return Some(format!(r"\\{share}").into());
    }
    if matches!(path.as_bytes(), [drive, b':', b'\\', ..] if drive.is_ascii_alphabetic()) {
        return Some(path.into());
    }
    None
}

#[cfg(target_os = "linux")]
fn launch(directory: &Path) -> io::Result<std::process::Child> {
    for (program, option) in [
        ("gnome-terminal", "--working-directory"),
        ("konsole", "--workdir"),
    ] {
        if let Ok(child) = command(program, directory)
            .arg(option)
            .arg(directory)
            .spawn()
        {
            return Ok(child);
        }
    }
    command("x-terminal-emulator", directory).spawn()
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
fn launch(_directory: &Path) -> io::Result<std::process::Child> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn shell_paths_use_normal_drive_and_network_share_syntax() {
        for (canonical, expected) in [
            (
                r"\\?\D:\Projects\目录 with spaces",
                r"D:\Projects\目录 with spaces",
            ),
            (r"\\?\UNC\server\share\folder", r"\\server\share\folder"),
            (r"\\?\C:\", r"C:\"),
        ] {
            assert_eq!(
                windows_shell_path(Path::new(canonical)).as_deref(),
                Some(Path::new(expected))
            );
        }
        assert!(windows_shell_path(Path::new(r"\\?\Volume{example}\folder")).is_none());
    }
}
