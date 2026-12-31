use super::*;
use crate::plugins::{MarketChange, store::InstallMode};
use serde_json::json;

const HOST: &str = "0.2.0";
const ID: &str = "example.history";

fn tar(id: &str, version: &str) -> Vec<u8> {
    let manifest = serde_json::to_vec(&json!({
        "schemaVersion": 2, "id":id, "name":"History example", "version":version,
        "engines":{"work":">=0.2.0"},
        "contributions":[{"type":"ui", "id":"card", "slot":"home.cards", "title":"Demo"}]
    }))
    .unwrap();
    let mut archive = tar::Builder::new(Vec::new());
    let mut header = tar::Header::new_ustar();
    header.set_mode(0o644);
    header.set_size(manifest.len() as u64);
    archive
        .append_data(&mut header, "plugin.json", manifest.as_slice())
        .unwrap();
    archive.into_inner().unwrap()
}

fn install(dir: &Path, id: &str, version: &str, source: Option<&str>) -> Store {
    let bytes = tar(id, version);
    let archive = Archive::parse(&bytes, HOST).unwrap();
    Store::install_archive_at(
        dir,
        &archive,
        source.map(str::to_owned),
        None,
        BTreeSet::new(),
    )
    .unwrap()
    .commit_with_archive(&bytes)
    .unwrap()
}

fn change(dir: &Path, value: MarketChange) -> u64 {
    let revision = Preferences::load_at(dir).unwrap().revision();
    Preferences::set_market_at(dir, revision, value)
        .unwrap()
        .unwrap()
        .revision()
}

fn cached(dir: &Path, store: &Store) -> BTreeSet<String> {
    Store::cached_archive_digests_at(dir, store.revision).unwrap()
}

#[test]
fn legacy_opt_in_only_retains_future_verified_upgrades_and_requires_a_new_decision() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::write(
        dir.join("gpui-plugin-preferences.json"),
        br#"{"revision":4,"market":{"preview":true}}"#,
    )
    .unwrap();
    assert!(!Preferences::load_at(dir).unwrap().archive_history());
    install(dir, ID, "1.0.0", Some("repo"));
    let second = install(dir, ID, "2.0.0", Some("repo"));
    assert!(!dir.join(HISTORY).exists());
    let prefs = change(dir, MarketChange::ArchiveHistory(true));
    assert!(Preferences::load_at(dir).unwrap().preview());
    assert!(
        Preferences::set_market_at(dir, prefs - 1, MarketChange::ArchiveHistory(false))
            .unwrap()
            .is_none()
    );
    let store = install(dir, ID, "3.0.0", Some("repo"));
    let previous = &store.records()[0];
    let digest = &second.records()[0].sha256;
    assert_eq!(cached(dir, &store), BTreeSet::from([digest.clone()]));
    let read = |record, revision, pref, hash: &str, host: &str| {
        Store::read_cached_archive_at(dir, record, revision, pref, hash, host)
    };
    for hash in ["../bad", &previous.sha256, &"a".repeat(64)] {
        assert!(read(previous, store.revision, prefs, hash, HOST).is_err());
        assert!(Store::forget_cached_archive_at(dir, previous, store.revision, hash).is_err());
    }
    assert!(read(previous, store.revision, prefs, digest, "0.1.0").is_err());
    assert!(read(previous, store.revision, prefs - 1, digest, HOST).is_err());
    let mut fake = previous.clone();
    fake.source = Some("other".into());
    assert!(read(&fake, store.revision, prefs, digest, HOST).is_err());
    let (archive, bytes) = read(previous, store.revision, prefs, digest, HOST).unwrap();
    assert_eq!(archive.manifest().version, "2.0.0");
    assert_eq!(bytes, tar(ID, "2.0.0"));
    assert_eq!(Store::load_at(dir).unwrap().revision, store.revision);
    assert!(
        Store::install_archive_at(
            dir,
            &archive,
            previous.source.clone(),
            Some(previous),
            BTreeSet::new()
        )
        .is_err()
    );
    let mode = InstallMode::Rollback(store.revision);
    let rollback = || {
        Store::install_archive_with_mode(
            dir,
            &archive,
            previous.source.clone(),
            Some(previous),
            BTreeSet::new(),
            mode,
        )
    };
    let pinned = change(dir, MarketChange::Policy(ID.into(), UpdatePolicy::Pinned));
    assert!(read(previous, store.revision, pinned, digest, HOST).is_err());
    assert!(rollback().is_err());
    change(dir, MarketChange::Policy(ID.into(), UpdatePolicy::Manual));
    let safe = change(dir, MarketChange::SafeMode(true));
    assert!(read(previous, store.revision, safe, digest, HOST).is_err());
    change(dir, MarketChange::SafeMode(false));
    let restored = rollback().unwrap().commit_with_archive(&bytes).unwrap();
    assert_eq!(restored.records()[0].sha256, *digest);
    assert!(cached(dir, &restored).is_empty());
    assert_eq!(fs::read(archive_path(dir, digest).unwrap()).unwrap(), bytes);
}

#[test]
fn bounded_retention_and_explicit_cleanup_leave_active_tar_and_other_plugins_alone() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    change(dir, MarketChange::ArchiveHistory(true));
    for index in 0..=MAX_FILES {
        let id = format!("history{index}");
        install(dir, &id, "1.0.0", None);
        install(dir, &id, "1.1.0", None);
    }
    for version in 0..=MAX_PER_PLUGIN + 1 {
        install(dir, ID, &format!("1.0.{version}"), None);
    }
    let store = Store::load_at(dir).unwrap();
    let record = store
        .records()
        .iter()
        .find(|r| r.manifest.id == ID)
        .unwrap();
    let mut all = cached(dir, &store);
    assert_eq!(all.len(), MAX_FILES);
    let retained: Vec<_> = record
        .data_predecessors
        .iter()
        .filter(|(_, d)| all.contains(d))
        .collect();
    assert_eq!(retained.len(), MAX_PER_PLUGIN);
    let selected = &retained[0].1;
    let active = archive_path(dir, &record.sha256).unwrap();
    let bytes = fs::read(&active).unwrap();
    let off = change(dir, MarketChange::ArchiveHistory(false));
    assert!(
        Store::read_cached_archive_at(dir, record, store.revision, off, selected, HOST).is_err()
    );
    Store::forget_cached_archive_at(dir, record, store.revision, selected).unwrap();
    assert!(all.remove(selected));
    assert_eq!(cached(dir, &store), all);
    assert_eq!(fs::read(&active).unwrap(), bytes);
    let other = Store::change_at(dir, ID, None, HOST).unwrap();
    assert!(!active.exists());
    assert_eq!(cached(dir, &other).len(), MAX_FILES - MAX_PER_PLUGIN);
    assert_eq!(
        entries(&dir.join(HISTORY)).unwrap().len(),
        MAX_FILES - MAX_PER_PLUGIN
    );
}

#[test]
fn corrupt_bytes_replaced_registrations_revocation_and_changed_source_fail_closed() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let prefs = change(dir, MarketChange::ArchiveHistory(true));
    let first = install(dir, ID, "1.0.0", None);
    fs::write(
        archive_path(dir, &first.records()[0].sha256).unwrap(),
        b"corrupt",
    )
    .unwrap();
    let second = install(dir, ID, "2.0.0", None);
    assert!(cached(dir, &second).is_empty());
    let store = install(dir, ID, "3.0.0", None);
    let record = &store.records()[0];
    let hash = &second.records()[0].sha256;
    let target = store
        .history_target(dir, record, store.revision, hash)
        .unwrap();
    fs::write(&target, tar(ID, "1.0.0")).unwrap();
    let read = || Store::read_cached_archive_at(dir, record, store.revision, prefs, hash, HOST);
    assert!(read().is_err());
    fs::write(&target, tar(ID, "2.0.0")).unwrap();
    assert!(read().is_ok());
    // Even a matching hash in a modified registry cannot stand in for the
    // registered predecessor version or source.
    let mut modified = store.clone();
    modified.records[0].data_predecessors[0].0 = "2.0.1".into();
    modified.save_at(dir).unwrap();
    assert!(
        Store::read_cached_archive_at(
            dir,
            &modified.records()[0],
            modified.revision,
            prefs,
            hash,
            HOST
        )
        .is_err()
    );
    modified.records[0].source = Some("another-repo".into());
    modified.save_at(dir).unwrap();
    assert!(cached(dir, &modified).is_empty());
    store.save_at(dir).unwrap();
    Store::change_at(dir, ID, Some(false), HOST).unwrap();
    Store::change_at(dir, ID, Some(true), HOST).unwrap();
    assert!(read().is_err());
    let new_store = install(dir, ID, "4.0.0", Some("repo"));
    assert!(cached(dir, &new_store).is_empty());
    assert!(!target.exists());
    let latest = install(dir, ID, "5.0.0", Some("repo"));
    let prior = &latest.records()[0];
    Store::edit_record_at(dir, prior, |records, index| {
        records.remove(index);
    })
    .unwrap();
    assert!(entries(&dir.join(HISTORY)).unwrap().is_empty());
    install(dir, ID, "4.0.0", Some("repo"));
    let again = install(dir, ID, "5.0.0", Some("repo"));
    assert_eq!(prior.sha256, again.records()[0].sha256);
    let old = &new_store.records()[0].sha256;
    assert!(Store::read_cached_archive_at(dir, prior, latest.revision, prefs, old, HOST).is_err());
    assert!(Store::forget_cached_archive_at(dir, prior, latest.revision, old).is_err());
    assert!(cached(dir, &again).contains(old));
}

#[test]
fn development_reloads_never_populate_archive_history() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    change(dir, MarketChange::ArchiveHistory(true));
    let path = dir.join("dev.tar");
    for version in ["1.0.0", "2.0.0"] {
        fs::write(&path, tar(ID, version)).unwrap();
        let store = Store::reload_development_archive_at(dir, &path, HOST).unwrap();
        assert!(cached(dir, &store).is_empty());
    }
    assert!(!dir.join(HISTORY).exists());
}

#[cfg(unix)]
#[test]
fn never_follow_symlinks_even_when_the_external_tar_matches() {
    use std::os::unix::fs::symlink;
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let outside = tempfile::tempdir().unwrap();
    let prefs = change(dir, MarketChange::ArchiveHistory(true));
    let first = install(dir, ID, "1.0.0", None);
    let store = install(dir, ID, "2.0.0", None);
    let record = &store.records()[0];
    let hash = &first.records()[0].sha256;
    let target = store
        .history_target(dir, record, store.revision, hash)
        .unwrap();
    let other = outside.path().join(target.file_name().unwrap());
    fs::rename(&target, &other).unwrap();
    symlink(&other, &target).unwrap();
    let denied = || {
        assert!(
            Store::read_cached_archive_at(dir, record, store.revision, prefs, hash, HOST).is_err()
        );
        assert!(Store::forget_cached_archive_at(dir, record, store.revision, hash).is_err());
        assert_eq!(fs::read(&other).unwrap(), tar(ID, "1.0.0"));
    };
    denied();
    fs::remove_file(target).unwrap();
    fs::remove_dir(dir.join(HISTORY)).unwrap();
    symlink(outside.path(), dir.join(HISTORY)).unwrap();
    denied();
    install(dir, ID, "3.0.0", None);
    Store::change_at(dir, ID, None, HOST).unwrap();
    assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 1);
    assert_eq!(fs::read(&other).unwrap(), tar(ID, "1.0.0"));
}

#[test]
fn byte_budget_evicts_oldest_even_below_count_limit_and_rejects_oversize_reads() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let prefs = change(dir, MarketChange::ArchiveHistory(true));
    let root = dir.join(HISTORY);
    fs::create_dir(&root).unwrap();
    // Sparse placeholders exercise the byte budget without allocating 128 MiB.
    let count = MAX_TOTAL / MAX_ARCHIVE_BYTES as u64;
    for index in 0..count {
        let digest = Archive::digest(&index.to_be_bytes());
        let file = File::create(root.join(format!("{digest}-{digest}-{digest}.tar"))).unwrap();
        file.set_len(MAX_ARCHIVE_BYTES as u64).unwrap();
    }
    let first = install(dir, ID, "1.0.0", None);
    let store = install(dir, ID, "2.0.0", None);
    let files = entries(&root).unwrap();
    assert_eq!(files.len() as u64, count);
    assert!(files.iter().map(|f| f.size).sum::<u64>() <= MAX_TOTAL);
    let record = &store.records()[0];
    let digest = &first.records()[0].sha256;
    let path = store
        .history_target(dir, record, store.revision, digest)
        .unwrap();
    File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_len(MAX_ARCHIVE_BYTES as u64 + 1)
        .unwrap();
    assert!(cached(dir, &store).is_empty());
    assert!(
        Store::read_cached_archive_at(dir, record, store.revision, prefs, digest, HOST).is_err()
    );
    Store::forget_cached_archive_at(dir, record, store.revision, digest).unwrap();
}
