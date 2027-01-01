//! The bundled releases API is the only authority for the repository badge.
//! Never use API-supplied download URLs, mirror responses or TAR declarations.

use reqwest::{Client, redirect::Policy};
use serde::Deserialize;
use work_downloads::{NetworkSettings, Url};
use work_plugin_api::{is_digest, is_plugin_id};

use super::super::{
    archive_url,
    desktop::{MAX_RELEASE_PAGE_BYTES, RELEASE_DISCOVERY_TIMEOUT, RELEASE_PAGE_SIZE, RELEASES},
};
use super::{
    Channel, Error, INDEX_FILE, Listing, MAX_INDEX_BYTES, Metadata, Publisher, Release, Source,
    directory_client, download, download_bytes, index,
};

const MAX_PAGES: usize = 5;
const MAX_LOGIN_BYTES: usize = 64;
// Reserved GitHub release asset names. Their bodies are never downloaded.
const WITHDRAWN: &str = "workrpi-withdrawn";
const ADVISORY: &str = "workrpi-advisory";

#[derive(Deserialize)]
struct Record {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    author: Option<Account>,
    body: Option<String>,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Account {
    login: String,
}

#[derive(Deserialize)]
struct Asset {
    label: Option<String>,
    name: String,
    size: usize,
    digest: Option<String>,
}

impl Record {
    fn release(self, source: &Source, channel: Channel) -> Result<Option<Release>, Error> {
        let Some((id, raw)) = self.tag_name.rsplit_once("-v") else {
            return Ok(None);
        };
        let suffix = raw.strip_suffix(super::PREVIEW_SUFFIX);
        let raw = suffix.unwrap_or(raw);
        let Ok(version) = index::version(raw) else {
            return Ok(None);
        };
        let preview = self.prerelease || suffix.is_some() || !version.pre.is_empty();
        if self.draft || (preview && channel == Channel::Stable) || !is_plugin_id(id) {
            return Ok(None);
        }
        let file = format!("{id}-{raw}.tar");
        let mut indexes = self.assets.iter().filter(|a| a.name == INDEX_FILE);
        let mut files = self.assets.iter().filter(|a| a.name == file);
        let (Some(index), Some(asset)) = (indexes.next(), files.next()) else {
            return Ok(None);
        };
        if indexes.next().is_some()
            || files.next().is_some()
            || !(1..=MAX_INDEX_BYTES).contains(&index.size)
            || !index::valid_size(asset.size)
        {
            return Err(Error::InvalidIndex);
        }
        let sha256 = asset
            .digest
            .as_deref()
            .map(|s| {
                s.strip_prefix("sha256:")
                    .filter(|d| is_digest(d))
                    .map(str::to_owned)
                    .ok_or(Error::InvalidIndex)
            })
            .transpose()?;
        let author = self.author.map(|a| a.login).filter(|name| {
            (1..=MAX_LOGIN_BYTES).contains(&name.len())
                && name
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'[' | b']'))
        });
        let publisher = if matches!(source.0, super::Origin::Official(_))
            && author.is_some()
            && sha256.is_some()
        {
            Publisher::OfficialRepository
        } else {
            Publisher::Unverified
        };
        let mut notices = self.assets.iter().filter(|asset| asset.name == ADVISORY);
        let advisory = notices
            .next()
            .map(|a| a.label.clone().ok_or(Error::InvalidIndex))
            .transpose()?;
        if notices.next().is_some() {
            return Err(Error::InvalidIndex);
        }
        let review = super::review::Review {
            withdrawn: self.assets.iter().any(|asset| asset.name == WITHDRAWN),
            advisory,
            ..Default::default()
        };
        review.validate()?;
        Ok(Some(Release {
            review,
            source: source.clone(),
            tag: Some(self.tag_name.clone()),
            metadata: Metadata {
                id: id.to_owned(),
                version,
                preview,
                author,
                publisher,
                tags: vec![self.tag_name],
                release_notes: self.body.filter(|s| index::valid_notes(s)),
                permissions: vec![],
                dependencies: vec![],
                size: asset.size,
                sha256,
            },
        }))
    }
}

pub(super) async fn discover(
    source: &Source,
    channel: Channel,
    network: &NetworkSettings,
) -> Result<Listing, Error> {
    let api = work_downloads::bundled_url(RELEASES).map_err(|_| Error::InvalidSource)?;
    let client = directory_client(network)?;
    tokio::time::timeout(
        RELEASE_DISCOVERY_TIMEOUT,
        pages(source, channel, &api, &client),
    )
    .await
    .map_err(|_| Error::Unavailable)?
}

pub(super) async fn pages(
    source: &Source,
    channel: Channel,
    api: &Url,
    client: &Client,
) -> Result<Listing, Error> {
    let mut releases = vec![];
    for page in 1..=MAX_PAGES {
        let mut url = api.clone();
        url.query_pairs_mut()
            .append_pair("per_page", &RELEASE_PAGE_SIZE.to_string())
            .append_pair("page", &page.to_string());
        let bytes = download(client, url, MAX_RELEASE_PAGE_BYTES, "plugin releases")
            .await
            .map_err(|_| Error::Unavailable)?;
        let records: Vec<Record> =
            serde_json::from_slice(&bytes).map_err(|_| Error::InvalidIndex)?;
        if records.len() > RELEASE_PAGE_SIZE {
            return Err(Error::InvalidIndex);
        }
        let last = records.len() < RELEASE_PAGE_SIZE;
        for record in records {
            if let Some(release) = record.release(source, channel)? {
                releases.push(release);
            }
        }
        if last {
            return Listing::sorted(releases, false);
        }
    }
    Listing::sorted(releases, true)
}

pub(super) fn allowed_asset_redirect(url: &Url, hops: usize) -> bool {
    hops == 1
        && url.scheme() == "https"
        && url.host_str() == Some("release-assets.githubusercontent.com")
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none()
}

pub(super) fn asset_redirects() -> Policy {
    Policy::custom(|attempt| {
        let url = attempt.url();
        // GitHub serves these assets via one signed HTTPS redirect. Never
        // follow this policy for the listing, custom sources or a second hop.
        if allowed_asset_redirect(url, attempt.previous().len()) {
            attempt.follow()
        } else {
            attempt.stop()
        }
    })
}

pub(super) async fn recheck(release: &Release, network: &NetworkSettings) -> Result<(), Error> {
    let api = work_downloads::bundled_url(RELEASES).map_err(|_| Error::InvalidSource)?;
    let tag = release.tag.as_deref().ok_or(Error::InvalidIndex)?;
    let url = work_downloads::append_path(api, &["tags", tag]);
    let bytes = download(
        &directory_client(network)?,
        url,
        MAX_RELEASE_PAGE_BYTES,
        "plugin release",
    )
    .await
    .map_err(|_| Error::Unavailable)?;
    check_record(release, &bytes)
}

pub(super) fn check_record(release: &Release, bytes: &[u8]) -> Result<(), Error> {
    let record: Record = serde_json::from_slice(bytes).map_err(|_| Error::InvalidIndex)?;
    let fresh = record
        .release(release.source(), Channel::IncludePreview)?
        .ok_or(Error::InvalidIndex)?;
    let (a, b) = (release.metadata(), fresh.metadata());
    if fresh.withdrawn()
        || fresh.tag != release.tag
        || fresh.review != release.review
        || a.sha256 != b.sha256
        || a.author != b.author
        || a.preview != b.preview
        || a.size != b.size
    {
        return Err(Error::InvalidIndex);
    }
    Ok(())
}

pub(super) async fn archive(
    release: &Release,
    index: &Url,
    network: &NetworkSettings,
    file: &str,
    report: &(dyn Fn(usize) + Sync),
) -> Result<(Option<String>, Vec<u8>), Error> {
    let client = super::http_builder(network)
        .map_err(|_| Error::Unavailable)?
        .https_only(true)
        .redirect(asset_redirects())
        .build()
        .map_err(|_| Error::Unavailable)?;
    fetch(&client, release, index, file, report).await
}

pub(super) async fn fetch(
    client: &Client,
    release: &Release,
    index: &Url,
    file: &str,
    report: &(dyn Fn(usize) + Sync),
) -> Result<(Option<String>, Vec<u8>), Error> {
    let tag = release.tag.as_deref().ok_or(Error::InvalidIndex)?;
    let asset = |name| archive_url(index, Some(tag), name).map_err(|_| Error::InvalidIndex);
    let bytes = download(client, asset(INDEX_FILE)?, MAX_INDEX_BYTES, INDEX_FILE)
        .await
        .map_err(|_| Error::Unavailable)?;
    let checked = index::tagged(&bytes, tag)?;
    let m = &release.metadata;
    if checked.id != m.id
        || checked.version != m.version
        || checked.size != m.size
        || (m.sha256.is_some() && m.sha256 != checked.sha256)
    {
        return Err(Error::InvalidIndex);
    }
    let bytes = download_bytes(client, asset(file)?, m.size, file, report)
        .await
        .map_err(|_| Error::Unavailable)?;
    Ok((checked.sha256, bytes))
}
