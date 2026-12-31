use semver::Version;
use serde::Deserialize;
use work_plugin_api::{MAX_ARCHIVE_BYTES, is_digest, is_plugin_id};

use super::super::{
    Catalog, Entry, MAX_ENTRIES, MAX_INDEX_BYTES, MAX_VERSION_BYTES, MIN_ARCHIVE_BYTES,
    archive_url, stable_version,
};
use super::{Channel, Error, Listing, Metadata, Origin, Publisher, Release, Source};

const MAX_AUTHOR: usize = 128;
const MAX_TAGS: usize = 16;
const MAX_TAG: usize = 48;
const MAX_NOTES: usize = 8192;
const MAX_HINTS: usize = 64;
const MAX_HINT: usize = 192;

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct ExtendedIndex {
    #[serde(rename = "schemaVersion")]
    _schema_version: u32,
    plugins: Vec<Row>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Row {
    id: String,
    version: String,
    sha256: String,
    size: usize,
    author: Option<String>,
    #[serde(default)]
    tags: Vec<String>,
    release_notes: Option<String>,
    #[serde(default)]
    permissions: Vec<String>,
    #[serde(default)]
    dependencies: Vec<String>,
    #[serde(default)]
    review: super::review::Review,
}

impl From<Entry> for Row {
    fn from(entry: Entry) -> Self {
        Self {
            id: entry.id,
            version: entry.version,
            sha256: entry.sha256,
            size: entry.size,
            author: None,
            tags: vec![],
            release_notes: None,
            permissions: vec![],
            dependencies: vec![],
            review: super::review::Review::default(),
        }
    }
}

pub(super) fn valid_text(value: &str, limit: usize, multiline: bool) -> bool {
    !value.trim().is_empty() && value.len() <= limit && value.chars().all(|c| {
        // Reject bidi overrides and isolates that can visually reorder ID or permission text.
        (!c.is_control() || (multiline && matches!(c, '\n'|'\t'|'\r'))) && !matches!(c, '\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{2028}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
    })
}

pub(super) fn valid_notes(value: &str) -> bool {
    valid_text(value, MAX_NOTES, true)
}

pub(super) fn valid_list(values: &[String], count: usize, length: usize) -> bool {
    values.len() <= count && values.iter().all(|s| valid_text(s, length, false))
}

pub(super) fn version(value: &str) -> Result<Version, Error> {
    if value.len() > MAX_VERSION_BYTES {
        return Err(Error::InvalidIndex);
    }
    Version::parse(value)
        .ok()
        .filter(|v| v.build.is_empty())
        .ok_or(Error::InvalidIndex)
}

pub(super) fn valid_size(size: usize) -> bool {
    (MIN_ARCHIVE_BYTES..=MAX_ARCHIVE_BYTES).contains(&size)
}

impl Row {
    fn checked(self) -> Result<Metadata, Error> {
        let version = version(&self.version)?;
        if !is_plugin_id(&self.id)
            || !is_digest(&self.sha256)
            || !valid_size(self.size)
            || self
                .author
                .as_ref()
                .is_some_and(|s| !valid_text(s, MAX_AUTHOR, false))
            || self.release_notes.as_ref().is_some_and(|s| !valid_notes(s))
            || !valid_list(&self.tags, MAX_TAGS, MAX_TAG)
            || !valid_list(&self.permissions, MAX_HINTS, MAX_HINT)
            || !valid_list(&self.dependencies, MAX_HINTS, MAX_HINT)
        {
            return Err(Error::InvalidIndex);
        }
        Ok(Metadata {
            id: self.id,
            preview: !version.pre.is_empty(),
            version,
            author: self.author,
            publisher: Publisher::Unverified,
            tags: self.tags,
            release_notes: self.release_notes,
            permissions: self.permissions,
            dependencies: self.dependencies,
            size: self.size,
            sha256: Some(self.sha256),
        })
    }
}

fn matches_tag(tag: &str, id: &str, version: &str) -> bool {
    let base = format!("{id}-v{version}");
    tag == base || tag.strip_suffix(super::PREVIEW_SUFFIX) == Some(base.as_str())
}

/// Parse a strict single-release index without trusting metadata from the TAR.
pub(super) fn tagged(bytes: &[u8], tag: &str) -> Result<Metadata, Error> {
    let mut index: Catalog = serde_json::from_slice(bytes).map_err(|_| Error::InvalidIndex)?;
    if index.schema_version != 1
        || index.release_tag.as_deref() != Some(tag)
        || index.plugins.len() != 1
    {
        return Err(Error::InvalidIndex);
    }
    let mut checked = Row::from(index.plugins.pop().ok_or(Error::InvalidIndex)?).checked()?;
    if !matches_tag(tag, &checked.id, &checked.version.to_string()) {
        return Err(Error::InvalidIndex);
    }
    checked.preview |= tag.ends_with(super::PREVIEW_SUFFIX);
    Ok(checked)
}

#[derive(Deserialize)]
struct Schema {
    #[serde(rename = "schemaVersion")]
    version: u32,
}

pub(super) fn parse(source: &Source, channel: Channel, bytes: &[u8]) -> Result<Listing, Error> {
    if bytes.len() > MAX_INDEX_BYTES {
        return Err(Error::InvalidIndex);
    }
    let schema: Schema = serde_json::from_slice(bytes).map_err(|_| Error::InvalidIndex)?;
    let (rows, tag) = match schema.version {
        1 => {
            let catalog: Catalog =
                serde_json::from_slice(bytes).map_err(|_| Error::InvalidIndex)?;
            if let Some(tag) = &catalog.release_tag {
                let global = tag
                    .strip_prefix('v')
                    .is_some_and(|v| v.len() <= MAX_VERSION_BYTES && stable_version(v));
                let single = catalog.plugins.len() == 1
                    && catalog
                        .plugins
                        .first()
                        .is_some_and(|entry| matches_tag(tag, &entry.id, &entry.version));
                if !(global || single) {
                    return Err(Error::InvalidIndex);
                }
                if let Origin::Https(url) = &source.0 {
                    archive_url(url, Some(tag), super::INDEX_FILE)
                        .map_err(|_| Error::InvalidIndex)?;
                }
            }
            let mut ids = std::collections::HashSet::new();
            if catalog.plugins.iter().any(|entry| !ids.insert(&entry.id)) {
                return Err(Error::InvalidIndex);
            }
            (
                catalog.plugins.into_iter().map(Row::from).collect(),
                catalog.release_tag,
            )
        }
        2 => {
            let extended: ExtendedIndex =
                serde_json::from_slice(bytes).map_err(|_| Error::InvalidIndex)?;
            (extended.plugins, None)
        }
        _ => return Err(Error::InvalidIndex),
    };
    if rows.len() > MAX_ENTRIES {
        return Err(Error::InvalidIndex);
    }
    let releases = rows
        .into_iter()
        .map(|mut row| {
            let review = std::mem::take(&mut row.review);
            review.validate()?;
            let mut metadata = row.checked()?;
            metadata.preview |= tag
                .as_ref()
                .is_some_and(|t| t.ends_with(super::PREVIEW_SUFFIX));
            Ok(Release {
                source: source.clone(),
                review,
                metadata,
                tag: tag.clone(),
            })
        })
        .collect::<Result<Vec<_>, Error>>()?;
    let mut listing = Listing::sorted(releases, false)?;
    listing
        .releases
        .retain(|r| !r.metadata.preview || channel == Channel::IncludePreview);
    Ok(listing)
}
