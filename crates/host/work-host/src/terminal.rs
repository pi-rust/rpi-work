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
