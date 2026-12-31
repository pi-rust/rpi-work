//! Source-local, immutable release hints. They can restrict the selected TAR,
//! never authenticate a publisher, grant permissions or change registries.
use super::{
    Channel, Error, NetworkSettings, Origin, Release, Version, index, official, requirements,
};
use semver::VersionReq;
use serde::{Deserialize, Serialize};
use work_plugin_api::{Archive, Manifest, NativeKind};

// Limit extra labels per card and bound the matrix and warning text in a v2 row.
const MAX_COLLECTIONS: usize = 8;
const MAX_COLLECTION_BYTES: usize = 48;
const MAX_ADVISORY_BYTES: usize = 1024;
const MAX_PLATFORMS: usize = 16;
const MAX_PLATFORM_BYTES: usize = 48;
// Same upper bound as Manifest::validate for engines.work.
const MAX_REQUIREMENT_BYTES: usize = 128;

#[derive(Clone, Debug, Default, Deserialize, Serialize, Eq, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Review {
    pub(super) withdrawn: bool,
    pub(super) advisory: Option<String>,
    pub(super) collections: Vec<String>,
    pub(super) work: Option<String>,
    pub(super) platforms: Vec<String>,
}

impl Review {
    pub(super) fn validate(&self) -> Result<(), Error> {
        if self
            .advisory
            .as_ref()
            .is_some_and(|s| !index::valid_text(s, MAX_ADVISORY_BYTES, false))
            || self.work.as_ref().is_some_and(|s| {
                !index::valid_text(s, MAX_REQUIREMENT_BYTES, false) || VersionReq::parse(s).is_err()
            })
            || !index::valid_list(&self.collections, MAX_COLLECTIONS, MAX_COLLECTION_BYTES)
            || !index::valid_list(&self.platforms, MAX_PLATFORMS, MAX_PLATFORM_BYTES)
            || self.platforms.iter().any(|p| {
                !p.split_once('-').is_some_and(|(os, arch)| {
                    [os, arch].iter().all(|part| {
                        !part.is_empty()
                            && part
                                .bytes()
                                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
                    })
                })
            })
            || [&self.collections, &self.platforms].iter().any(|items| {
                items
                    .iter()
                    .enumerate()
                    .any(|(i, s)| s.trim() != s || items[..i].contains(s))
            })
        {
            return Err(Error::InvalidIndex);
        }
        Ok(())
    }
}

/// Match against constraints published by this source only. The archive still
/// has to pass all ordinary manifest and component checks.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Compatibility {
    Unknown,
    Matches,
    Incompatible,
}

/// Review priority, never an authorization decision or a safety guarantee.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Risk {
    Unknown,
    Standard,
    Elevated,
    High,
}

/// Review priority for actual manifest resources and background execution.
/// Callers supply whether checked component actions require a grant.
#[must_use]
pub fn manifest_risk(manifest: &Manifest, has_actions: bool) -> Risk {
    if manifest.background.is_some()
        || manifest
            .resources
            .iter()
            .any(|r| r.kind == NativeKind::Extension)
        || manifest
            .dependencies
            .iter()
            .any(|r| r.kind == NativeKind::Extension)
    {
        Risk::High
    } else if manifest.needs_local_resources() || has_actions {
        Risk::Elevated
    } else {
        Risk::Standard
    }
}

/// Use checked TAR contents instead of source-provided permission hints.
#[must_use]
pub fn archive_risk(archive: &Archive) -> Risk {
    manifest_risk(
        archive.manifest(),
        !requirements(archive).permissions.is_empty(),
    )
}

impl Release {
    /// Fixed project issues page for a verified repository release only. No
    /// publisher-supplied URL, identifiers or report text are sent to GitHub.
    #[must_use]
    pub fn issue_page(&self) -> Option<String> {
        let Origin::Official(index) = &self.source.0 else {
            return None;
        };
        if self.metadata.publisher != super::Publisher::OfficialRepository {
            return None;
        }
        let root = index
            .as_str()
            .strip_suffix("/releases/latest/download/plugin-index.json")?;
        Some(format!("{root}/issues/new"))
    }

    /// Whether this source has withdrawn this specific release.
    #[must_use]
    pub fn withdrawn(&self) -> bool {
        self.review.withdrawn
    }

    /// Plain text advisory from the selected source. Never follow embedded links.
    #[must_use]
    pub fn advisory(&self) -> Option<&str> {
        self.review.advisory.as_deref()
    }

    /// Exact collection names within this index. No implicit installation.
    #[must_use]
    pub fn collections(&self) -> &[String] {
        &self.review.collections
    }

    /// Optional source declaration using the manifest's `SemVer` syntax.
    #[must_use]
    pub fn work_requirement(&self) -> Option<&str> {
        self.review.work.as_deref()
    }

    /// Optional OS-architecture pairs using Rust target names.
    #[must_use]
    pub fn platforms(&self) -> &[String] {
        &self.review.platforms
    }

    /// Match the current OS and CPU against any declared constraints.
    #[must_use]
    pub fn compatibility(&self, host: &str) -> Compatibility {
        let platform = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
        if self.work_requirement().is_some_and(|raw| {
            !VersionReq::parse(raw)
                .is_ok_and(|req| Version::parse(host).is_ok_and(|v| req.matches(&v)))
        }) || (!self.platforms().is_empty() && !self.platforms().contains(&platform))
        {
            Compatibility::Incompatible
        } else if self.work_requirement().is_none() && self.platforms().is_empty() {
            Compatibility::Unknown
        } else {
            Compatibility::Matches
        }
    }

    /// No source declaration can establish low risk, even for an official release.
    #[must_use]
    pub fn declared_risk(&self) -> Risk {
        let m = self.metadata();
        if self.withdrawn()
            || self.advisory().is_some()
            || m.permissions.iter().any(|p| p == "background.run")
        {
            Risk::High
        } else if !m.permissions.is_empty() || !m.dependencies.is_empty() {
            Risk::Elevated
        } else {
            Risk::Unknown
        }
    }

    /// Host-side preflight. Unknown constraints defer to the checked archive.
    #[must_use]
    pub fn can_review(&self, host: &str) -> bool {
        !self.withdrawn() && self.compatibility(host) != Compatibility::Incompatible
    }

    /// Recheck a market selection after a user review, before beginning installation.
    ///
    /// # Errors
    /// Rejects changes to the selected release or an unavailable authority.
    pub async fn recheck_install(
        &self,
        network: &NetworkSettings,
        host: &str,
        archive: &Archive,
    ) -> Result<(), Error> {
        let m = &self.metadata;
        if !self.can_review(host)
            || archive.manifest().id != m.id
            || archive.manifest().version != m.version.to_string()
            || m.sha256.as_deref().is_some_and(|d| d != archive.sha256())
        {
            return Err(Error::InvalidIndex);
        }
        self.check_source(network, true).await
    }

    // Check the same source before fetching and before releasing bytes. Keep the
    // original digest pinned even when legacy catalogs republish a different one.
    pub(super) async fn recheck(&self, network: &NetworkSettings) -> Result<(), Error> {
        self.check_source(network, false).await
    }

    async fn check_source(&self, network: &NetworkSettings, install: bool) -> Result<(), Error> {
        if matches!(self.source.0, Origin::Official(_)) {
            return official::recheck(self, network).await;
        }
        let current = self
            .source
            .discover(Channel::IncludePreview, network)
            .await?;
        if current.releases.iter().any(|r| {
            r.metadata.id == self.metadata.id
                && r.metadata.version == self.metadata.version
                && r.metadata.preview == self.metadata.preview
                && (!install
                    || (r.metadata.sha256 == self.metadata.sha256
                        && r.metadata.size == self.metadata.size))
                && r.tag == self.tag
                && r.review == self.review
                && !r.withdrawn()
        }) {
            Ok(())
        } else {
            Err(Error::InvalidIndex)
        }
    }
}
