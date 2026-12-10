//! Read only the requested file's history or patch using literal Git paths.

use std::path::Path;
use work_node_api::api::{Diff, GitCommit, GitFileHistory, GitFileRevision};

use super::{
    LocalWorkspace, WorkspaceError,
    command::{DIAGNOSTIC_LIMIT, GIT_TIMEOUT, checked, git, git_command, run, text, text_line},
    git_error,
};
use crate::workspace::directory::browsable;

const LIMIT: usize = 50;
const RECORD: &str = "workrpi-commit";

impl LocalWorkspace {
    pub async fn git_file_history(
        &self,
        project: &str,
        path: &str,
    ) -> Result<GitFileHistory, WorkspaceError> {
        let root = self.project_root(project)?;
        checked_path(path)?;
        history(&root, path).await
    }

    pub async fn git_file_diff(
        &self,
        project: &str,
        path: &str,
        revision: Option<&str>,
    ) -> Result<Diff, WorkspaceError> {
        let root = self.project_root(project)?;
        checked_path(path)?;
        let output = if let Some(revision) = revision {
            let history = history(&root, path).await?;
            let entry = history
                .entries
                .iter()
                .find(|entry| entry.commit.id == revision)
                .ok_or_else(|| git_error("The commit is outside this file's visible history"))?;
            let mut arguments = vec![
                "--literal-pathspecs",
                "show",
                "--format=",
                "--no-show-signature",
                "--patch",
                "--find-renames",
                "--no-ext-diff",
                "--no-textconv",
                "--no-color",
                "--relative",
                revision,
                "--",
                &entry.path,
            ];
            if let Some(previous) = &entry.previous_path {
                arguments.push(previous);
            }
            git(&root, &arguments).await?
        } else if let Some(head) = head(&root).await? {
            git(
                &root,
                &[
                    "--literal-pathspecs",
                    "diff",
                    "--no-ext-diff",
                    "--no-textconv",
                    "--no-color",
                    "--relative",
                    &head,
                    "--",
                    path,
                ],
            )
            .await?
        } else {
            Vec::new()
        };
        Ok(Diff {
            path: path.to_owned(),
            patch: text(&output),
            staged: None,
        })
    }
}

fn checked_path(path: &str) -> Result<(), WorkspaceError> {
    if path.len() > 4096
        || path.contains(['\\', ':'])
        || path.chars().any(char::is_control)
        || path
            .split('/')
            .any(|part| part.is_empty() || matches!(part, "." | ".."))
        || !browsable(Path::new(path))
    {
        return Err(git_error("Expected a browsable project-relative file path"));
    }
    Ok(())
}

async fn head(root: &Path) -> Result<Option<String>, WorkspaceError> {
    let output = run(
        git_command(root).args(["rev-parse", "--verify", "--quiet", "HEAD"]),
        GIT_TIMEOUT,
        DIAGNOSTIC_LIMIT,
    )
    .await?;
    if output.status.code() == Some(1) {
        return Ok(None);
    }
    Ok(Some(text_line(&checked("resolve project HEAD", output)?)))
}

async fn history(root: &Path, path: &str) -> Result<GitFileHistory, WorkspaceError> {
    if root.join(path).is_dir() {
        return Err(git_error("Select one project file"));
    }
    let Some(head) = head(root).await? else {
        return Ok(GitFileHistory {
            entries: Vec::new(),
            truncated: false,
        });
    };
    let output = git(
        root,
        &[
            "--literal-pathspecs",
            "log",
            "--encoding=UTF-8",
            "--no-show-signature",
            "--follow",
            "--find-renames",
            "--relative",
            "--name-status",
            "-z",
            "--max-count=51",
            "--format=%x00workrpi-commit%x00%H%x00%s%x00%an%x00%aI",
            &head,
            "--",
            path,
        ],
    )
    .await?;
    parse(&output)
}

fn parse(output: &[u8]) -> Result<GitFileHistory, WorkspaceError> {
    let output =
        std::str::from_utf8(output).map_err(|_| git_error("Git file history is not UTF-8"))?;
    let mut parts = output.split('\0').peekable();
    let incomplete = || git_error("Git returned an incomplete file history record");
    let mut entries = Vec::new();
    while let Some(part) = parts.next() {
        if part.is_empty() {
            continue;
        }
        if part != RECORD {
            return Err(incomplete());
        }
        let id = parts.next().ok_or_else(incomplete)?;
        let subject = parts.next().ok_or_else(incomplete)?;
        let author = parts.next().ok_or_else(incomplete)?;
        let date = parts.next().ok_or_else(incomplete)?;
        if !matches!(id.len(), 40 | 64) || !id.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(incomplete());
        }
        let status = parts
            .next()
            .ok_or_else(incomplete)?
            .trim_start_matches('\n');
        let first = parts.next().ok_or_else(incomplete)?;
        let (path, previous_path) = if status.starts_with(['R', 'C']) {
            let current = parts.next().ok_or_else(incomplete)?;
            checked_path(first)?;
            (current, Some(first.to_owned()))
        } else {
            (first, None)
        };
        checked_path(path)?;
        entries.push(GitFileRevision {
            commit: GitCommit {
                id: id.to_owned(),
                subject: subject.to_owned(),
                author: author.to_owned(),
                date: date.to_owned(),
            },
            path: path.to_owned(),
            previous_path,
        });
    }
    let truncated = entries.len() > LIMIT;
    entries.truncate(LIMIT);
    Ok(GitFileHistory { entries, truncated })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn empty_repository_has_no_file_revisions() {
        let directory = tempfile::tempdir().unwrap();
        git(directory.path(), &["init", "--initial-branch=main"])
            .await
            .unwrap();
        assert_eq!(
            history(directory.path(), "file.txt").await.unwrap(),
            GitFileHistory {
                entries: Vec::new(),
                truncated: false
            }
        );
    }

    #[tokio::test]
    async fn history_tracks_file_renames_without_exposing_sibling_patches() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        git(root, &["init", "--initial-branch=main"]).await.unwrap();
        for (name, value) in [
            ("user.name", "Fixture"),
            ("user.email", "fixture@example.invalid"),
            ("commit.gpgSign", "false"),
        ] {
            git(root, &["config", name, value]).await.unwrap();
        }
        std::fs::write(root.join("old.txt"), "first\nsecond\nthird\n").unwrap();
        std::fs::write(root.join("other.txt"), "content outside selected patch").unwrap();
        git(root, &["add", "."]).await.unwrap();
        git(root, &["commit", "-m", "Root"]).await.unwrap();
        git(root, &["mv", "old.txt", "new.txt"]).await.unwrap();
        git(root, &["commit", "-m", "Rename"]).await.unwrap();
        let owner = LocalWorkspace::new("unused".into(), root.join("node-data")).unwrap();
        let project = owner.register_project("History", root).unwrap();
        let result = owner
            .git_file_history(&project.id, "new.txt")
            .await
            .unwrap();
        assert_eq!(result.entries.len(), 2);
        assert_eq!(result.entries[0].previous_path.as_deref(), Some("old.txt"));
        assert_eq!(result.entries[1].path, "old.txt");
        let patch = owner
            .git_file_diff(&project.id, "new.txt", Some(&result.entries[1].commit.id))
            .await
            .unwrap()
            .patch;
        assert!(patch.contains("+first"));
        assert!(!patch.contains("other.txt"));
        std::fs::write(root.join("new.txt"), "updated\n").unwrap();
        let patch = owner
            .git_file_diff(&project.id, "new.txt", None)
            .await
            .unwrap()
            .patch;
        assert!(patch.contains("+updated"));
        assert!(
            owner
                .git_file_history(&project.id, "../escape")
                .await
                .is_err()
        );
    }
}
