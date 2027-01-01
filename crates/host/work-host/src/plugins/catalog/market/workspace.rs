//! A companion ZIP is only a transport for the runtime pinned by the reviewed TAR.
//! No URL from the companion index is ever followed. The desktop verifies ZIP bytes
//! and parses the embedded TAR before showing a preview.
use super::{
    Archive, ArchiveProgress, Error, NetworkSettings, Origin, Release, Url, directory_client,
    official,
};
use crate::plugins::catalog::{archive_url, download, http_builder};
use serde::Deserialize;
use std::{
    io::{Read, Seek, SeekFrom, Write},
    path::Path,
};
use tempfile::NamedTempFile;
use work_plugin_api::is_digest;

const INDEX: &str = "plugin-workspaces.json";
const INDEX_LIMIT: usize = 16384;
const ZIP_LIMIT: usize = 512 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Index {
    schema_version: u32,
    release_tag: String,
    workspaces: [Asset; 1],
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Asset {
    platform: String,
    file: String,
    size: usize,
    sha256: String,
    tar_sha256: String,
    runtime_sha256: String,
    runtime_files: usize,
    runtime_bytes: u64,
    #[serde(default)]
    blocks: Vec<(usize, usize, String)>,
}

/// A private, temporary file. This type does not imply approval or ZIP verification.
pub struct WorkspaceDownload {
    file: NamedTempFile,
    asset: Asset,
    index: Option<Url>,
    id: String,
    reused: usize,
}

impl WorkspaceDownload {
    #[must_use]
    pub fn path(&self) -> &Path {
        self.file.path()
    }

    /// Compressed bytes verified and copied from an earlier approved download.
    #[must_use]
    pub fn reused(&self) -> usize {
        self.reused
    }

    /// Compare the independently checked ZIP and its runtime with the index.
    #[must_use]
    pub fn matches(&self, sha256: &str, files: usize, bytes: u64) -> bool {
        self.asset.sha256 == sha256
            && self.asset.runtime_files == files
            && self.asset.runtime_bytes == bytes
    }
}

fn parse(bytes: &[u8], tag: &str, archive: &Archive, runtime: &str) -> Result<Asset, Error> {
    let index: Index = serde_json::from_slice(bytes).map_err(|_| Error::InvalidIndex)?;
    let [asset] = index.workspaces;
    let m = archive.manifest();
    let platform = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
    if index.schema_version != 1
        || index.release_tag != tag
        || asset.platform != platform
        || asset.file != format!("{}-{}-workspace-{platform}.zip", m.id, m.version)
        || asset.tar_sha256 != archive.sha256()
        || asset.runtime_sha256 != runtime
        || !is_digest(&asset.sha256)
        || !is_digest(runtime)
        || !(22..=ZIP_LIMIT).contains(&asset.size)
        || !(1..=16384).contains(&asset.runtime_files)
        || !(1..=1024 * 1024 * 1024).contains(&asset.runtime_bytes)
    {
        return Err(Error::InvalidIndex);
    }
    let mut end = 0;
    if asset.blocks.len() > 96 {
        return Err(Error::InvalidIndex);
    }
    for (offset, len, hash) in &asset.blocks {
        if *offset < end || !(1..=4 * 1024 * 1024).contains(len) || !is_digest(hash) {
            return Err(Error::InvalidIndex);
        }
        end = offset
            .checked_add(*len)
            .filter(|&n| n <= asset.size)
            .ok_or(Error::InvalidIndex)?;
    }
    Ok(asset)
}

impl Release {
    /// Download a matching companion after verification of the selected TAR.
    ///
    /// # Errors
    /// Rejects a different source snapshot, release, platform, size or runtime binding.
    pub async fn workspace_download(
        &self,
        network: &NetworkSettings,
        archive: &Archive,
        runtime: &str,
        previous: Option<&WorkspaceDownload>,
        progress: &(dyn Fn(ArchiveProgress) + Sync),
    ) -> Result<WorkspaceDownload, Error> {
        let m = &self.metadata;
        if m.id != archive.manifest().id
            || m.version.to_string() != archive.manifest().version
            || m.sha256
                .as_deref()
                .is_some_and(|hash| hash != archive.sha256())
        {
            return Err(Error::InvalidIndex);
        }
        let tag = self.tag.as_deref().ok_or(Error::InvalidIndex)?;
        let result = fetch(
            &self.source.0,
            tag,
            network,
            archive,
            runtime,
            previous,
            progress,
        )
        .await?;
        self.recheck(network).await?;
        Ok(result)
    }
}

/// Download the stable version selected from the desktop catalog or official portal.
///
/// # Errors
/// Rejects insecure sources and companions not bound to the checked TAR.
pub async fn desktop_workspace_download(
    index: &Url,
    network: &NetworkSettings,
    archive: &Archive,
    runtime: &str,
    previous: Option<&WorkspaceDownload>,
    progress: &(dyn Fn(ArchiveProgress) + Sync),
) -> Result<WorkspaceDownload, Error> {
    let source = if work_downloads::bundled_url(super::INDEX_URL).is_ok_and(|url| url == *index) {
        Origin::Official(index.clone())
    } else {
        super::Source::https(index.as_str())?.0
    };
    let m = archive.manifest();
    fetch(
        &source,
        &format!("{}-v{}", m.id, m.version),
        network,
        archive,
        runtime,
        previous,
        progress,
    )
    .await
}

async fn fetch(
    source: &Origin,
    tag: &str,
    network: &NetworkSettings,
    archive: &Archive,
    runtime: &str,
    previous: Option<&WorkspaceDownload>,
    progress: &(dyn Fn(ArchiveProgress) + Sync),
) -> Result<WorkspaceDownload, Error> {
    let m = archive.manifest();
    let expected = format!("{}-v{}", m.id, m.version);
    if (tag != expected && tag != format!("{expected}-preview"))
        || !super::requirements(archive)
            .permissions
            .contains(work_plugin_api::LAUNCH_WORKSPACE)
    {
        return Err(Error::InvalidIndex);
    }
    progress(ArchiveProgress::Resolving);
    let mut file = NamedTempFile::new().map_err(|_| Error::Unavailable)?;
    let mut reused = 0;
    let mut received = 0usize;
    let mut append = |chunk: &[u8], total| {
        received = received
            .checked_add(chunk.len())
            .filter(|&n| n <= total)
            .ok_or(Error::InvalidArchive)?;
        file.write_all(chunk).map_err(|_| Error::Unavailable)?;
        progress(ArchiveProgress::Transferring { received, total });
        Ok::<_, Error>(())
    };
    let asset = match source {
        Origin::Local(dir) => {
            let bytes = dir.read(INDEX.to_owned(), INDEX_LIMIT).await?;
            let asset = parse(&bytes, tag, archive, runtime)?;
            let mut input = dir
                .open(&asset.file, asset.size)
                .map_err(|_| Error::Unavailable)?;
            let mut buf = vec![0; 64 * 1024];
            loop {
                tokio::task::yield_now().await;
                let count = input.read(&mut buf).map_err(|_| Error::Unavailable)?;
                if count == 0 {
                    break;
                }
                append(&buf[..count], asset.size)?;
            }
            asset
        }
        Origin::Official(index) | Origin::Https(index) => {
            let client = if matches!(source, Origin::Official(_)) {
                http_builder(network)
                    .map_err(|_| Error::Unavailable)?
                    .https_only(true)
                    .redirect(official::asset_redirects())
                    .build()
                    .map_err(|_| Error::Unavailable)?
            } else {
                directory_client(network)?
            };
            let url = |name| archive_url(index, Some(tag), name).map_err(|_| Error::InvalidIndex);
            let bytes = download(&client, url(INDEX)?, INDEX_LIMIT, INDEX)
                .await
                .map_err(|_| Error::Unavailable)?;
            let asset = parse(&bytes, tag, archive, runtime)?;
            let previous =
                previous.filter(|old| old.id == m.id && old.index.as_ref() == Some(index));
            reused = transfer(&client, url(&asset.file)?, &asset, previous, &mut append).await?;
            asset
        }
    };
    if received != asset.size {
        return Err(Error::InvalidArchive);
    }
    file.flush().map_err(|_| Error::Unavailable)?;
    progress(ArchiveProgress::Verifying);
    let index = match source {
        Origin::Local(_) => None,
        Origin::Official(url) | Origin::Https(url) => Some(url.clone()),
    };
    Ok(WorkspaceDownload {
        file,
        asset,
        index,
        id: m.id.clone(),
        reused,
    })
}

type Append<'a> = dyn FnMut(&[u8], usize) -> Result<(), Error> + Send + 'a;

// A server may ignore the first Range and send a normal complete response.
// Never splice a partial response without matching both endpoints and the total.
async fn read_range(
    client: &reqwest::Client,
    url: &Url,
    range: std::ops::Range<usize>,
    size: usize,
    append: &mut Append<'_>,
) -> Result<bool, Error> {
    use reqwest::{StatusCode, header};
    let mut request = client
        .get(url.clone())
        .timeout(std::time::Duration::from_secs(900));
    let limits = format!("{}-{}", range.start, range.end - 1);
    if range.len() != size {
        request = request.header(header::RANGE, format!("bytes={limits}"));
    }
    let mut response = request.send().await.map_err(|_| Error::Unavailable)?;
    let full = response.status() == StatusCode::OK && range.start == 0;
    if !full
        && (response.status() != StatusCode::PARTIAL_CONTENT
            || range.len() == size
            || response
                .headers()
                .get(header::CONTENT_RANGE)
                .and_then(|h| h.to_str().ok())
                != Some(format!("bytes {limits}/{size}").as_str()))
    {
        return Err(Error::InvalidArchive);
    }
    let mut remaining = if full { size } else { range.len() };
    if response
        .content_length()
        .is_some_and(|n| n != remaining as u64)
    {
        return Err(Error::InvalidArchive);
    }
    while let Some(chunk) = response.chunk().await.map_err(|_| Error::Unavailable)? {
        remaining = remaining
            .checked_sub(chunk.len())
            .ok_or(Error::InvalidArchive)?;
        append(&chunk, size)?;
    }
    if remaining != 0 {
        return Err(Error::InvalidArchive);
    }
    Ok(full)
}

async fn transfer(
    client: &reqwest::Client,
    url: Url,
    asset: &Asset,
    previous: Option<&WorkspaceDownload>,
    append: &mut Append<'_>,
) -> Result<usize, Error> {
    let mut cursor = 0;
    let mut reused = 0;
    if let Some(old) = previous
        && let Ok(mut input) = old.file.reopen()
    {
        for (start, len, hash) in &asset.blocks {
            let Some((offset, _, _)) = old
                .asset
                .blocks
                .iter()
                .find(|(_, size, h)| size == len && h == hash)
            else {
                continue;
            };
            let mut data = vec![0; *len];
            if input.seek(SeekFrom::Start(*offset as u64)).is_err()
                || input.read_exact(&mut data).is_err()
                || Archive::digest(&data) != *hash
            {
                continue;
            }
            if cursor < *start
                && read_range(client, &url, cursor..*start, asset.size, append).await?
            {
                return Ok(0);
            }
            append(&data, asset.size)?;
            reused += len;
            cursor = start + len;
            tokio::task::yield_now().await;
        }
    }
    if cursor < asset.size {
        read_range(client, &url, cursor..asset.size, asset.size, append).await?;
    }
    Ok(reused)
}
