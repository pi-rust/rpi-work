//! The working directory and every option are supplied by the desktop.
use std::{
    path::{Path, PathBuf},
    process::Stdio,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    process::Command,
};

const MAX: u64 = 1024 * 1024;

// Git runs in the verified project root. Its worktrees are always siblings.
// Avoid passing Rust's verbatim Windows prefix to Git for Windows.
pub(super) fn sibling(path: &Path) -> Result<String, String> {
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or("工作树路径无法编码。")?;
    Ok(format!("../{name}"))
}

pub(in crate::data::plugin_sessions) async fn run(
    root: &Path,
    args: &[&str],
    input: Option<&[u8]>,
    index: Option<&Path>,
) -> Result<Vec<u8>, String> {
    let mut cmd = Command::new("git");
    for (key, _) in std::env::vars_os() {
        if key
            .to_string_lossy()
            .to_ascii_uppercase()
            .starts_with("GIT_")
        {
            cmd.env_remove(key);
        }
    }
    cmd.current_dir(root)
        .args([
            "-c",
            "core.hooksPath=",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "submodule.recurse=false",
            "-c",
            "protocol.allow=never",
            "-c",
            "commit.gpgSign=false",
            "--no-pager",
        ])
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .env("GIT_NO_LAZY_FETCH", "1")
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    #[cfg(test)]
    cmd.stderr(Stdio::inherit());
    if let Some(path) = index {
        cmd.env("GIT_INDEX_FILE", path);
    }
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    let mut child = cmd.spawn().map_err(|_| "无法启动 Git。")?;
    let mut reader = child.stdout.take().ok_or("Git 输出不可用。")?.take(MAX + 1);
    let mut output = Vec::new();
    let writer = child.stdin.take();
    let write = async move {
        if let (Some(mut writer), Some(data)) = (writer, input) {
            writer.write_all(data).await?;
            writer.shutdown().await?;
        }
        Ok::<_, std::io::Error>(())
    };
    tokio::try_join!(write, reader.read_to_end(&mut output)).map_err(|_| "Git 数据传输中断。")?;
    if output.len() as u64 > MAX {
        return Err("Git 输出超过 1 MiB。".into());
    }
    if !child.wait().await.is_ok_and(|s| s.success()) {
        return Err(format!("Git {} 未完成，请检查仓库状态。", args[0]));
    }
    Ok(output)
}

pub(in crate::data::plugin_sessions) async fn text(
    root: &Path,
    args: &[&str],
) -> Result<String, String> {
    String::from_utf8(run(root, args, None, None).await?)
        .map(|value| value.trim_end_matches(['\r', '\n']).into())
        .map_err(|_| "Git 输出不是 UTF-8。".into())
}
pub(in crate::data::plugin_sessions) async fn head(path: &Path) -> Result<String, String> {
    text(path, &["rev-parse", "--verify", "HEAD^{commit}"]).await
}
pub(in crate::data::plugin_sessions) async fn top(path: &Path) -> Result<PathBuf, String> {
    let root = text(path, &["rev-parse", "--show-toplevel"]).await?;
    Path::new(&root)
        .canonicalize()
        .map_err(|_| "Git 根目录不可用。".into())
}
pub(super) async fn clean(path: &Path) -> Result<bool, String> {
    Ok(run(
        path,
        &[
            "status",
            "--porcelain=v1",
            "--untracked-files=all",
            "--ignore-submodules=none",
        ],
        None,
        None,
    )
    .await?
    .is_empty())
}

pub(super) async fn patch(path: &Path, base: &str) -> Result<(String, String), String> {
    let tmp = tempfile::tempdir().map_err(|_| "无法准备临时索引。")?;
    let index = tmp.path().join("index");
    run(path, &["read-tree", "HEAD"], None, Some(&index)).await?;
    // Check visible path policy before staging any untracked content in the temporary index.
    let changed = run(
        path,
        &["ls-files", "-z", "--others", "--exclude-standard"],
        None,
        None,
    )
    .await?;
    allowed(&changed)?;
    run(path, &["add", "-A", "--", "."], None, Some(&index)).await?;
    let names = run(
        path,
        &[
            "diff",
            "--cached",
            "--name-only",
            "--no-renames",
            "-z",
            base,
            "--",
        ],
        None,
        Some(&index),
    )
    .await?;
    allowed(&names)?;
    let data = run(
        path,
        &[
            "diff",
            "--cached",
            "--no-renames",
            "--no-ext-diff",
            "--no-textconv",
            "--binary",
            base,
            "--",
        ],
        None,
        Some(&index),
    )
    .await?;
    let hash = work_plugin_api::Archive::digest(&data);
    let text = String::from_utf8(data).map_err(|_| "工作树差异无法编码。")?;
    Ok((hash, text))
}
fn allowed(names: &[u8]) -> Result<(), String> {
    if std::str::from_utf8(names)
        .map_err(|_| "路径编码无效。")?
        .split_terminator('\0')
        .any(|name| !crate::data::plugin_project::visible(name))
    {
        return Err("差异涉及受限制路径。".into());
    }
    Ok(())
}
