//! Project operations for an already-authorized workspace. Resolve the registered
//! project through the owner; never open a second registry or a native host.
use super::{LocalWorkspace, WorkspaceError, decode, service};
use serde_json::Value;

pub enum ProjectContent {
    Json(Value),
    Binary {
        media_type: &'static str,
        bytes: Vec<u8>,
    },
}

#[derive(Clone, Copy)]
pub enum ProjectRead<'a> {
    Directory,
    Text,
    Image,
    Document,
    Download,
    Related(&'a str),
}

pub use rpi_extcore::workspace::UPLOAD_LIMIT;

impl LocalWorkspace {
    /// # Errors
    /// Returns the owner's project, checkout, type or size error.
    pub async fn read_project_content(
        &self,
        project: &str,
        root: &str,
        path: &str,
        read: ProjectRead<'_>,
    ) -> Result<ProjectContent, WorkspaceError> {
        let owner = self.project_service(project)?;
        let query = service::FileQuery {
            path: path.into(),
            root: root.into(),
            staged: false,
        };
        let id = project.to_owned();
        let json = match read {
            ProjectRead::Directory => decode(service::project_files(&owner, id, query).await)?,
            ProjectRead::Text => decode(service::project_file(&owner, id, query).await)?,
            ProjectRead::Related(session) => decode(
                service::project_related_files(
                    &owner,
                    id,
                    service::RelatedFilesQuery {
                        session_id: session.into(),
                    },
                )
                .await,
            )?,
            ProjectRead::Image => match service::project_image(&owner, id, query).await {
                Ok(image) => {
                    return Ok(ProjectContent::Binary {
                        media_type: image.media_type,
                        bytes: image.bytes,
                    });
                }
                Err(error) => decode(error)?,
            },
            ProjectRead::Document => match service::project_document(&owner, id, query).await {
                Ok(doc) => {
                    return Ok(ProjectContent::Binary {
                        media_type: doc.media_type,
                        bytes: doc.bytes,
                    });
                }
                Err(error) => decode(error)?,
            },
            ProjectRead::Download => match service::project_download(&owner, id, query).await {
                Ok(file) => {
                    return Ok(ProjectContent::Binary {
                        media_type: "application/octet-stream",
                        bytes: file.bytes,
                    });
                }
                Err(error) => decode(error)?,
            },
        };
        Ok(ProjectContent::Json(json))
    }

    /// # Errors
    /// The core validates the name, size and unique upload destination.
    pub async fn stage_project_upload(
        &self,
        project: &str,
        name: &str,
        bytes: Vec<u8>,
    ) -> Result<Value, WorkspaceError> {
        let owner = self.project_service(project)?;
        decode(service::upload_project_file(&owner, project.into(), name.into(), bytes).await)
    }

    /// Query only the host that supplied the snapshot. No implicit re-open.
    /// # Errors
    /// Returns a conflict if the owner has changed since the snapshot.
    pub async fn live_commands(
        &self,
        session: &str,
        epoch: Option<&str>,
    ) -> Result<Vec<String>, WorkspaceError> {
        let (_, host) = self.observer_host(session).await?;
        if epoch.is_some_and(|expected| expected != host.event_epoch().to_string()) {
            return Err(super::LocalError::Service {
                kind: super::ReplyKind::Conflict,
                message: "Session host changed".into(),
            }
            .into());
        }
        Ok(self.native_access(&host).supported_commands)
    }
}
