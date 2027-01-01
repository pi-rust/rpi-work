//! Read-only release discovery for a user-selected source. No installation,
//! permission changes, source persistence or fallback to another catalog.
//!
//! Local and HTTPS directories serve `plugin-index.json` beside
//! `<id>-<version>.tar`. Schema 1 uses the original four entry fields. Schema
//! 2 permits multiple distinct versions and optional `author`, `tags`,
//! `releaseNotes`, `permissions` and `dependencies` (the lists contain strings).
//! An optional v2 `review` contains source-local warnings and compatibility hints.
//! Only [`requirements`] on a checked archive describes actual requests.

use std::{collections::BTreeSet, path::Path, sync::Arc};

use reqwest::{Client, redirect::Policy};
use semver::Version;
use work_downloads::{NetworkSettings, Url, append_path, parse_url};
use work_plugin_api::{Archive, Dependency, canonical_plugin_id};

use super::{
    ArchiveProgress, INDEX_URL, MAX_INDEX_BYTES, download, download_bytes, http_builder,
    verify_archive,
};

mod index;
mod local;
mod official;
mod offline;
pub use offline::OfflinePackage;
mod workspace;
pub use workspace::{WorkspaceDownload, desktop_workspace_download};
mod review;
pub use review::{Compatibility, Risk, archive_risk, manifest_risk};
#[cfg(test)]
mod tests;

const INDEX_FILE: &str = "plugin-index.json";
const MAX_URL_BYTES: usize = 2048;

/// Select `IncludePreview` only after explicit user opt-in. Drafts are never listed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Channel {
    #[default]
    Stable,
    IncludePreview,
}

/// Stable failure categories for localization. No paths or server text escape.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    InvalidSource,
    Unavailable,
    InvalidIndex,
    InvalidArchive,
}

/// A user choice, never constructed from fields in a plugin or an index.
#[derive(Clone)]
pub struct Source(Origin);

#[derive(Clone)]
enum Origin {
    Local(Arc<local::Directory>),
    Https(Url),
    Official(Url),
}

impl Source {
    /// Select the bundled GitHub repository explicitly. No configurable
    /// endpoint, CDN or portal claim is accepted as proof of publication.
    ///
    /// # Errors
    /// Returns `InvalidSource` if the bundled URL is unavailable.
    pub fn official() -> Result<Self, Error> {
        work_downloads::bundled_url(INDEX_URL)
            .map(|url| Self(Origin::Official(url)))
            .map_err(|_| Error::InvalidSource)
    }

    /// Select an absolute local directory or its `plugin-index.json` file.
    /// Call from a background thread in response to a trusted file picker.
    ///
    /// # Errors
    /// Returns `InvalidSource` for an inaccessible or unsupported directory.
    pub fn local(path: &Path) -> Result<Self, Error> {
        local::Directory::select(path).map(|dir| Self(Origin::Local(Arc::new(dir))))
    }

    /// Select an HTTPS directory or its `plugin-index.json` URL. No redirects.
    ///
    /// # Errors
    /// Rejects credentials, non-HTTPS schemes, query, fragment and ambiguous paths.
    pub fn https(value: &str) -> Result<Self, Error> {
        if value.len() > MAX_URL_BYTES
            || value.contains('%')
            || value.split('/').any(|part| matches!(part, "." | ".."))
        {
            return Err(Error::InvalidSource);
        }
        let mut url = parse_url(INDEX_URL, value).map_err(|_| Error::InvalidSource)?;
        if url.scheme() != "https" {
            return Err(Error::InvalidSource);
        }
        if !url.path().ends_with("/plugin-index.json") {
            url = append_path(url, &[INDEX_FILE]);
        }
        if url.as_str().len() > MAX_URL_BYTES {
            return Err(Error::InvalidSource);
        }
        Ok(Self(Origin::Https(url)))
    }

    /// Registration identity to use as `Some(source)` for a reviewed install.
    /// Local directories use an opaque identifier, never an absolute file path.
    #[must_use]
    pub fn identity(&self) -> &str {
        match &self.0 {
            Origin::Official(url) | Origin::Https(url) => url.as_str(),
            Origin::Local(dir) => &dir.identity,
        }
    }

    /// Fetch a fresh, bounded snapshot without running any plugin code.
    ///
    /// # Errors
    /// Fails closed for unreadable sources or malformed indexes.
    pub async fn discover(
        &self,
        channel: Channel,
        network: &NetworkSettings,
    ) -> Result<Listing, Error> {
        let bytes = match &self.0 {
            Origin::Official(_) => return official::discover(self, channel, network).await,
            Origin::Https(index) => download(
                &directory_client(network)?,
                index.clone(),
                MAX_INDEX_BYTES,
                INDEX_FILE,
            )
            .await
            .map_err(|_| Error::Unavailable)?,
            Origin::Local(dir) => dir.read(INDEX_FILE.to_owned(), MAX_INDEX_BYTES).await?,
        };
        index::parse(self, channel, &bytes)
    }
}

fn directory_client(network: &NetworkSettings) -> Result<Client, Error> {
    without_redirects(
        http_builder(network)
            .map_err(|_| Error::Unavailable)?
            .https_only(true),
    )
}

fn without_redirects(builder: reqwest::ClientBuilder) -> Result<Client, Error> {
    builder
        .redirect(Policy::none())
        .build()
        .map_err(|_| Error::Unavailable)
}

/// Verification refers only to publication in the pinned repository, never
/// to the legal identity of an author or the safety of their plugin.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Publisher {
    Unverified,
    /// GitHub supplied the releasing account and the expected TAR digest.
    OfficialRepository,
}

/// Read-only display metadata. Render source-provided strings as plain text.
#[derive(Clone, Debug)]
pub struct Metadata {
    pub id: String,
    pub version: Version,
    pub preview: bool,
    pub author: Option<String>,
    pub publisher: Publisher,
    pub tags: Vec<String>,
    pub release_notes: Option<String>,
    /// Source claims only. Never use these fields for granting access.
    pub permissions: Vec<String>,
    /// Source claims only. Never install dependencies from this field.
    pub dependencies: Vec<String>,
    pub size: usize,
    /// May be absent until the corresponding GitHub release index is fetched.
    pub sha256: Option<String>,
}

// The release workflow appends this channel marker to the Git tag only.
// The manifest, index row and TAR filename keep the original package version.
const PREVIEW_SUFFIX: &str = "-preview";

/// Snapshot sorted by canonical plugin ID and descending semantic version.
#[derive(Clone)]
pub struct Listing {
    pub releases: Vec<Release>,
    /// Additional GitHub pages may exist beyond the discovery limit.
    pub partial: bool,
}

/// Evidence for a one-way channel transition at a single package version.
/// Constructed only by matching two immutable records from the bundled repository.
#[derive(Clone, PartialEq, Eq)]
pub struct Promotion {
    id: String,
    version: String,
    source: String,
    preview: String,
    stable: String,
}

impl Promotion {
    pub(in crate::plugins) fn matches(
        &self,
        record: &crate::plugins::Record,
        archive: &Archive,
    ) -> bool {
        let manifest = archive.manifest();
        !record.development
            && record.manifest.id == self.id
            && manifest.id == self.id
            && record.manifest.version == self.version
            && manifest.version == self.version
            && record.source.as_deref() == Some(self.source.as_str())
            && record.sha256 == self.preview
            && archive.sha256() == self.stable
    }
}

impl Listing {
    /// Verify both channel tags, publication metadata and the exact installed and
    /// downloaded digests. The caller must separately obtain user confirmation.
    #[must_use]
    pub fn promotion(
        &self,
        position: usize,
        record: &crate::plugins::Record,
        archive: &Archive,
    ) -> Option<Promotion> {
        let target = self.releases.get(position)?;
        let m = &target.metadata;
        let tag = format!("{}-v{}", m.id, m.version);
        if !matches!(target.source.0, Origin::Official(_))
            || target.withdrawn()
            || m.preview
            || m.publisher != Publisher::OfficialRepository
            || target.tag.as_deref() != Some(&tag)
            || m.sha256.as_deref() != Some(archive.sha256())
            || record.sha256 == archive.sha256()
        {
            return None;
        }
        let previous_tag = format!("{tag}{PREVIEW_SUFFIX}");
        let proof = Promotion {
            id: m.id.clone(),
            version: m.version.to_string(),
            source: target.source.identity().into(),
            preview: record.sha256.clone(),
            stable: archive.sha256().into(),
        };
        if !proof.matches(record, archive) {
            return None;
        }
        self.releases
            .iter()
            .any(|old| {
                matches!(old.source.0, Origin::Official(_))
                    && old.source.identity() == proof.source
                    && old.tag.as_deref() == Some(&previous_tag)
                    && old.metadata.preview
                    && old.metadata.publisher == Publisher::OfficialRepository
                    && old.metadata.id == m.id
                    && old.metadata.version == m.version
                    && old.metadata.sha256.as_deref() == Some(&proof.preview)
            })
            .then_some(proof)
    }

    /// Iterate all listed versions, accounting for published ID migrations.
    pub fn versions<'a>(&'a self, id: &'a str) -> impl Iterator<Item = &'a Release> {
        self.releases.iter().filter(move |release| {
            canonical_plugin_id(&release.metadata.id) == canonical_plugin_id(id)
        })
    }

    fn sorted(mut releases: Vec<Release>, partial: bool) -> Result<Self, Error> {
        releases.sort_unstable_by(|a, b| {
            let (a, b) = (&a.metadata, &b.metadata);
            canonical_plugin_id(&a.id)
                .cmp(canonical_plugin_id(&b.id))
                .then_with(|| b.version.cmp(&a.version))
                .then_with(|| a.preview.cmp(&b.preview))
        });
        if releases.windows(2).any(|pair| {
            let (a, b) = (&pair[0].metadata, &pair[1].metadata);
            canonical_plugin_id(&a.id) == canonical_plugin_id(&b.id)
                && a.version == b.version
                && a.preview == b.preview
        }) {
            return Err(Error::InvalidIndex);
        }
        Ok(Self { releases, partial })
    }
}

/// Immutable selection. Callers cannot move a digest or badge to another source.
#[derive(Clone)]
pub struct Release {
    source: Source,
    review: review::Review,
    metadata: Metadata,
    tag: Option<String>,
}

impl Release {
    /// Metadata for this exact release and source.
    #[must_use]
    pub fn metadata(&self) -> &Metadata {
        &self.metadata
    }

    /// Source bound to this specific listing, including its registration identity.
    #[must_use]
    pub fn source(&self) -> &Source {
        &self.source
    }

    /// Resolve and verify the selected TAR for the existing installation preview.
    /// Drop obsolete selections when the user changes source or channel.
    ///
    /// # Errors
    /// Fails on network or local access errors, mismatched indexes, invalid
    /// archive identity, hash, size, host requirements or component capabilities.
    pub async fn archive_with_progress(
        &self,
        network: &NetworkSettings,
        host_version: &str,
        progress: &(dyn Fn(ArchiveProgress) + Sync),
    ) -> Result<(Archive, Vec<u8>), Error> {
        if !self.can_review(host_version) {
            return Err(Error::InvalidIndex);
        }
        progress(ArchiveProgress::Resolving);
        self.recheck(network).await?;
        let m = &self.metadata;
        let file = format!("{}-{}.tar", m.id, m.version);
        let report = |received| {
            progress(ArchiveProgress::Transferring {
                received,
                total: m.size,
            });
        };
        let (digest, bytes) = match &self.source.0 {
            Origin::Local(dir) => {
                report(0);
                let bytes = dir.read(file.clone(), m.size).await?;
                report(bytes.len());
                (m.sha256.clone(), bytes)
            }
            Origin::Https(index) => {
                let url = super::archive_url(index, self.tag.as_deref(), &file)
                    .map_err(|_| Error::InvalidIndex)?;
                let bytes =
                    download_bytes(&directory_client(network)?, url, m.size, &file, &report)
                        .await
                        .map_err(|_| Error::Unavailable)?;
                (m.sha256.clone(), bytes)
            }
            Origin::Official(index) => {
                official::archive(self, index, network, &file, &report).await?
            }
        };
        let entry = super::Entry {
            id: m.id.clone(),
            version: m.version.to_string(),
            size: m.size,
            sha256: digest.ok_or(Error::InvalidIndex)?,
            desktop_release_tag: None,
        };
        progress(ArchiveProgress::Verifying);
        let archive = verify_archive(&bytes, &entry, &file, host_version)
            .map_err(|_| Error::InvalidArchive)?;
        self.recheck(network).await?;
        Ok((archive, bytes))
    }
}

/// Actual permission and dependency requests, with no authorization implied.
pub struct Requirements<'a> {
    pub permissions: BTreeSet<&'a str>,
    pub dependencies: &'a [Dependency],
}

/// Extract the same component and worker capabilities used in installation review.
#[must_use]
pub fn requirements(archive: &Archive) -> Requirements<'_> {
    let manifest = archive.manifest();
    Requirements {
        permissions: archive
            .inspector_bundle()
            .into_iter()
            .flat_map(|bundle| bundle.actions().values())
            .map(|action| action.capability.as_str())
            .chain(
                manifest
                    .background
                    .iter()
                    .flat_map(|bg| bg.permissions.iter().map(String::as_str)),
            )
            .collect(),
        dependencies: &manifest.dependencies,
    }
}
