//! Stable-only CLI selection for directories and v2 HTTPS markets. Keep the
//! configured official/CDN and legacy URLs on their established client path.
use super::{HOST_VERSION, Installer, NetworkSettings, Record, Store, Version, catalog, lookup};
use catalog::market::{Channel, Listing, Release, Source};
use std::{cmp::Ordering, collections::HashMap, path::Path};
use work_host::plugins::{MarketSource, Preferences};
use work_plugin_api::canonical_plugin_id;

const INVALID_SOURCE: &str =
    "Plugin source unavailable. Select its directory or public HTTPS index with --source.";

pub(super) fn selected(value: Option<&str>) -> Result<Option<Source>, String> {
    let Some(value) = value else { return Ok(None) };
    if Path::new(value).is_absolute() {
        return Source::local(Path::new(value))
            .map(Some)
            .map_err(|_| INVALID_SOURCE.into());
    }
    if value.starts_with("local:") {
        let prefs = Preferences::load()?;
        let source = prefs.market_source();
        if matches!(source, MarketSource::Local(_)) {
            let resolved = source.resolve().map_err(|_| INVALID_SOURCE)?;
            if resolved.identity() == value {
                return Ok(Some(resolved));
            }
        }
        return Err(INVALID_SOURCE.into());
    }
    if value.starts_with("https://")
        && (value.ends_with("/plugin-index.json") || value.ends_with('/'))
        && !catalog::is_official_source(value)
    {
        return Source::https(value)
            .map(Some)
            .map_err(|_| INVALID_SOURCE.into());
    }
    Ok(None)
}

pub(super) async fn fetch(source: &Source, network: &NetworkSettings) -> Result<Listing, String> {
    source
        .discover(Channel::Stable, network)
        .await
        .map_err(|_| INVALID_SOURCE.into())
}

pub(super) fn latest(listing: &Listing) -> impl Iterator<Item = &Release> {
    let mut last = None;
    listing.releases.iter().filter(move |release| {
        let id = canonical_plugin_id(&release.metadata().id);
        last.replace(id) != Some(id)
    })
}

pub(super) async fn install(
    installer: &mut Installer,
    listing: &Listing,
    id: &str,
    prior: Option<&Record>,
    network: &NetworkSettings,
) -> Result<(), String> {
    let releases = latest(listing).collect::<Vec<_>>();
    let release = *lookup(&releases, id, |r| &r.metadata().id)?;
    let meta = release.metadata();
    let source = release.source().identity();
    if let Some(record) = prior {
        let before = Version::parse(&record.manifest.version).map_err(|e| e.to_string())?;
        match meta.version.cmp_precedence(&before) {
            Ordering::Less => {
                return Err("Source version is older than the installed plugin".into());
            }
            Ordering::Equal if meta.sha256.as_deref() != Some(&record.sha256) => {
                return Err(
                    "The source published a different archive SHA-256 for the installed version"
                        .into(),
                );
            }
            Ordering::Equal
                if installer.grants.is_empty() && record.source.as_deref() == Some(source) =>
            {
                println!("{} {} is up to date", meta.id, meta.version);
                return Ok(());
            }
            _ => {}
        }
    }
    let (archive, bytes) = release
        .archive_with_progress(network, HOST_VERSION, &|_| {})
        .await
        .map_err(|_| "Could not verify plugin archive or host compatibility")?;
    release
        .recheck_install(network, HOST_VERSION, &archive)
        .await
        .map_err(|_| INVALID_SOURCE)?;
    if let Some(record) = prior
        && record.sha256 == archive.sha256()
        && installer.grants.is_empty()
    {
        Store::set_source(record, source.to_owned())?;
        println!("{} {} is up to date", meta.id, meta.version);
        return Ok(());
    }
    installer
        .install(archive, bytes, Some(source.into()), prior)
        .await
}

#[derive(Default)]
pub(super) struct Snapshots(HashMap<String, Result<Listing, String>>);
impl Snapshots {
    pub(super) async fn update(
        &mut self,
        source: &Source,
        installer: &mut Installer,
        record: &Record,
        network: &NetworkSettings,
    ) -> Result<(), String> {
        let snapshot = match self.0.entry(source.identity().into()) {
            std::collections::hash_map::Entry::Vacant(slot) => {
                slot.insert(fetch(source, network).await)
            }
            std::collections::hash_map::Entry::Occupied(slot) => slot.into_mut(),
        }
        .as_ref()
        .map_err(Clone::clone)?;
        install(
            installer,
            snapshot,
            &record.manifest.id,
            Some(record),
            network,
        )
        .await
    }
}
