//! Session-scoped copies used by the desktop text-only steer queue.
use super::{
    LocalError, LocalWorkspace, WorkspaceError,
    project_file_save::open_regular_file,
    resources::{digest, invalid},
};
use std::{
    io::Read,
    path::{Path, PathBuf},
};
use work_downloads::storage::{Directory, directory};
use work_node_api::api::ProjectImage;

/// Directory below the current staging root or a legacy configuration root.
pub const ATTACHMENTS: &str = "attachments";
/// Existing desktop per-file staging limit, also enforced on preview reads.
pub const MAX_PROJECT_FILE: usize = 24 * 1024 * 1024;

/// New copies always use the user’s `WorkrPi` temporary directory.
#[must_use]
pub fn staging_root() -> Option<PathBuf> {
    directory(Directory::Temporary)
}

/// Opaque IDs can contain separators, so only their digests become components.
#[must_use]
pub fn scope(project: &str, session: &str) -> PathBuf {
    Path::new(ATTACHMENTS)
        .join(digest(project.as_bytes()))
        .join(digest(session.as_bytes()))
}

impl LocalWorkspace {
    /// Read a staged screenshot by content ID within an existing session. The
    /// caller cannot supply a directory or select a different project's root.
    pub async fn session_attachment_image(
        &self,
        project: &str,
        session: &str,
        sha: &str,
        name: &str,
    ) -> Result<ProjectImage, WorkspaceError> {
        if session.trim().is_empty()
            || session.len() > 512
            || session.chars().any(char::is_control)
            || sha.len() != 64
            || !sha.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
            || name.is_empty()
            || name.len() > 240
            || name.trim_matches([' ', '.']) != name
            || name.contains(['/', '\\', ':', '<', '>', '"', '|', '?', '*'])
            || name.chars().any(char::is_control)
        {
            return Err(invalid("invalid attachment reference"));
        }
        let _guard = self.native_read(session).await?;
        let summary = self.get_session(session).await?;
        if summary.session_id != session || summary.project_id.as_deref() != Some(project) {
            return Err(missing());
        }
        self.project_root(project)?;
        let relative = scope(project, session).join(sha).join(name);
        let sha = sha.to_owned();
        tokio::task::spawn_blocking(move || {
            for root in [staging_root(), directory(Directory::Config)]
                .into_iter()
                .flatten()
            {
                let path = root.join(&relative);
                if !path.try_exists().map_err(|_| missing())? {
                    continue;
                }
                return read_image(&path, &sha);
            }
            Err(missing())
        })
        .await
        .map_err(|_| missing())?
    }
}

fn missing() -> WorkspaceError {
    LocalError::NotFound("session attachment".into()).into()
}

fn read_image(path: &Path, sha: &str) -> Result<ProjectImage, WorkspaceError> {
    let file = open_regular_file(path, false).map_err(|_| missing())?;
    let mut bytes = Vec::new();
    file.take((MAX_PROJECT_FILE + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| missing())?;
    if bytes.len() > MAX_PROJECT_FILE || digest(&bytes) != sha {
        return Err(missing());
    }
    let media_type = match bytes.as_slice() {
        [137, 80, 78, 71, 13, 10, 26, 10, ..] => "image/png",
        [255, 216, 255, ..] => "image/jpeg",
        _ => return Err(missing()),
    };
    Ok(ProjectImage {
        media_type: media_type.into(),
        bytes,
    })
}
