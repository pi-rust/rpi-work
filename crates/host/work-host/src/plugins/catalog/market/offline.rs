//! A portable directory contains only a checked stable TAR and a minimal v2
//! index. It carries neither an installation nor an official repository badge.
use super::{ArchiveProgress, Error, INDEX_FILE, NetworkSettings, Release, Source};
use std::{
    fs::File,
    io::Write,
    path::{Path, PathBuf},
};

/// Checked, immutable bytes awaiting the user's chosen destination.
pub struct OfflinePackage {
    name: String,
    bytes: Vec<u8>,
    index: Vec<u8>,
}

impl Release {
    /// Prepare a stable version for a separate offline market. Preview tags
    /// cannot be represented safely in an untagged v2 directory.
    ///
    /// # Errors
    /// Fails for previews, withdrawals, changed policies or invalid archives.
    pub async fn offline_package(
        &self,
        network: &NetworkSettings,
        host: &str,
    ) -> Result<OfflinePackage, Error> {
        if self.metadata.preview {
            return Err(Error::InvalidIndex);
        }
        let (archive, bytes) = self
            .archive_with_progress(network, host, &|_: ArchiveProgress| {})
            .await?;
        let manifest = archive.manifest();
        let mut review = self.review.clone();
        if review.work.is_none() {
            review.work = Some(manifest.engines.work.clone());
        }
        let index = serde_json::to_vec(&serde_json::json!({"schemaVersion":2,"plugins":[{
            "id":manifest.id,"version":manifest.version,"size":bytes.len(),"sha256":archive.sha256(),
            "review":review
        }]})).map_err(|_| Error::InvalidIndex)?;
        super::index::parse(self.source(), super::Channel::Stable, &index)?;
        Ok(OfflinePackage {
            name: format!("{}-{}.tar", manifest.id, manifest.version),
            bytes,
            index,
        })
    }
}

impl OfflinePackage {
    /// Write a new private subdirectory of an explicitly selected local directory.
    /// Never replace existing files. Keep the directory only after both writes.
    ///
    /// # Errors
    /// Fails on a rejected directory or unsuccessful write.
    pub fn save(self, parent: &Path) -> Result<PathBuf, Error> {
        if parent.file_name().is_some_and(|s| s == INDEX_FILE) {
            return Err(Error::InvalidSource);
        }
        let _selected = Source::local(parent)?;
        let mut builder = tempfile::Builder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            // Only the exporting account may traverse the package on Unix.
            builder.permissions(std::fs::Permissions::from_mode(0o700));
        }
        let folder = builder
            .prefix("workrpi-offline-")
            .tempdir_in(parent)
            .map_err(|_| Error::Unavailable)?;
        for (name, data) in [(self.name.as_str(), self.bytes), (INDEX_FILE, self.index)] {
            File::create_new(folder.path().join(name))
                .and_then(|mut f| f.write_all(&data))
                .map_err(|_| Error::Unavailable)?;
        }
        Ok(folder.keep())
    }
}
