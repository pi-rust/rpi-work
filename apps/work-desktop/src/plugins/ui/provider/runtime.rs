//! Private staging and supervision for a user-approved project workspace.
//! The provider supplies a pinned service and static web root. No shell parsing,
//! inherited login environment, or command arguments from the page are allowed.
mod descendants;
pub(super) use descendants::Totals;
mod distribution;
pub(in crate::shell) use distribution::WorkspaceZip;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, BufRead, BufReader, Read},
    os::unix::{
        fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc,
    time::Duration,
};
use work_host::plugins::InspectorAdmission;

const PROFILE: &str = include_str!("workspace.sb");
const TERMINAL: &str = include_str!("terminal.sb");
fn sandbox(terminal: bool) -> String {
    if terminal {
        format!("{PROFILE}\n{TERMINAL}")
    } else {
        PROFILE.to_owned()
    }
}
const START_TIMEOUT: Duration = Duration::from_secs(20);
const MAX_FILES: usize = 16384;
const MAX_BYTES: u64 = 1024 * 1024 * 1024;
const READY: &str = "http://127.0.0.1:";

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Spec {
    sha256: String,
    platform: String,
    arguments: Vec<String>,
    token_env: Option<String>,
    credential_prefix: Option<String>,
    #[serde(default)]
    pub separate_window: bool,
    #[serde(default)]
    pub idle_suspend: bool,
    pub cookie: String,
    ready_prefix: String,
}

impl Spec {
    pub fn parse(entry: &str) -> Option<Self> {
        let encoded = entry
            .trim()
            .strip_prefix("<script type=\"application/json\">")?
            .strip_suffix("</script>")?;
        let spec: Self = serde_json::from_str(encoded).ok()?;
        let key = |s: &str| {
            !s.is_empty()
                && s.len() <= 64
                && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        };
        (spec.platform == format!("macos-{}", std::env::consts::ARCH)
            && work_plugin_api::is_digest(&spec.sha256)
            && match (&spec.token_env, &spec.credential_prefix) {
                (Some(env), None) => key(env) && env.ends_with("_TOKEN"),
                (None, Some(prefix)) => {
                    !prefix.is_empty() && prefix.len() <= 120 && !prefix.contains(char::is_control)
                }
                _ => false,
            }
            && key(&spec.cookie)
            && !spec.ready_prefix.is_empty()
            && spec.ready_prefix.len() <= 120
            && !spec.ready_prefix.contains(char::is_control)
            && spec.arguments.len() <= 32
            && spec
                .arguments
                .iter()
                .all(|v| v.len() <= 256 && !v.contains(char::is_control)))
        .then_some(spec)
    }
}

fn collect(base: &Path, relative: &Path, paths: &mut Vec<PathBuf>) -> io::Result<()> {
    if relative.components().count() > 32 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    for child in fs::read_dir(base.join(relative))? {
        let child = child?;
        let name = relative.join(child.file_name());
        let kind = child.file_type()?;
        if kind.is_dir() {
            collect(base, &name, paths)?
        } else if kind.is_file() && paths.len() < MAX_FILES {
            paths.push(name)
        } else {
            return Err(io::ErrorKind::InvalidData.into());
        }
    }
    Ok(())
}

// Names are portable relative UTF-8 paths. Never follow links in an imported bundle.
fn checked_files(root: &Path) -> io::Result<Vec<PathBuf>> {
    if !root.symlink_metadata()?.is_dir() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut paths = Vec::new();
    collect(root, Path::new(""), &mut paths)?;
    paths.sort_by(|a, b| a.as_os_str().cmp(b.as_os_str()));
    if !paths.iter().any(|p| p == Path::new("server"))
        || !paths.iter().any(|p| p == Path::new("web/index.html"))
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(paths)
}

fn read_file(root: &Path, path: &Path, left: &mut u64) -> io::Result<(File, u64)> {
    let input = File::options()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(root.join(path))?;
    let meta = input.metadata()?;
    if !meta.is_file() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let size = meta.len();
    *left = left.checked_sub(size).ok_or(io::ErrorKind::InvalidData)?;
    Ok((input, size))
}

fn verify(root: &Path, expected: &str) -> io::Result<()> {
    let mut digest = Sha256::new();
    let mut left = MAX_BYTES;
    for path in checked_files(root)? {
        let name = path.to_str().ok_or(io::ErrorKind::InvalidData)?;
        let (input, size) = read_file(root, &path, &mut left)?;
        digest.update(name.as_bytes());
        digest.update([0]);
        digest.update(size.to_be_bytes());
        if io::copy(&mut input.take(size + 1), &mut digest)? != size {
            return Err(io::ErrorKind::InvalidData.into());
        }
    }
    if format!("{:x}", digest.finalize()) != expected {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(())
}

fn stage(source: &Path, target: &Path, expected: &str) -> io::Result<u64> {
    let mut left = MAX_BYTES;
    for path in checked_files(source)? {
        // Finder can add metadata while the user selects the extracted folder.
        // Never ignore extra files when checking or removing an installed copy.
        if path.file_name().is_some_and(|name| name == ".DS_Store") {
            continue;
        }
        let dest = target.join(&path);
        fs::create_dir_all(dest.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
        let (input, size) = read_file(source, &path, &mut left)?;
        let mut out = File::create_new(&dest)?;
        if io::copy(&mut input.take(size + 1), &mut out)? != size {
            return Err(io::ErrorKind::InvalidData.into());
        }
    }
    verify(target, expected)?;
    fs::set_permissions(target.join("server"), fs::Permissions::from_mode(0o500))?;
    Ok(MAX_BYTES - left)
}

// Shared by launch, native folder import, and opt-in cleanup in the uninstall transaction.
fn location(config: &Path, id: &str, hash: &str) -> io::Result<PathBuf> {
    if !work_plugin_api::is_plugin_id(id)
        || !work_plugin_api::is_digest(hash)
        || matches!(id, "." | "..")
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut path = config.to_owned();
    for part in ["workspace-runtimes", id, hash] {
        path.push(part);
        match path.symlink_metadata() {
            Ok(m) if m.is_dir() => (),
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            _ => return Err(io::ErrorKind::InvalidInput.into()),
        }
    }
    Ok(path)
}
fn config_dir() -> io::Result<PathBuf> {
    work_client::native_config_directory()
        .ok_or(io::ErrorKind::NotFound)?
        .canonicalize()
}

fn import_at<G>(
    config: &Path,
    id: &str,
    hash: &str,
    source: &Path,
    check: impl Fn() -> Option<G>,
) -> io::Result<()> {
    drop(check().ok_or(io::ErrorKind::PermissionDenied)?);
    let dest = location(config, id, hash)?;
    if dest.try_exists()? {
        return verify(&dest, hash);
    }
    let parent = dest.parent().ok_or(io::ErrorKind::InvalidInput)?;
    if parent.starts_with(source) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    fs::create_dir_all(parent)?;
    let tmp = tempfile::tempdir_in(parent)?;
    let copy = tmp.path().join("bundle");
    stage(source, &copy, hash)?;
    let _grant = check().ok_or(io::ErrorKind::PermissionDenied)?;
    if location(config, id, hash)?.try_exists()? {
        return verify(&dest, hash);
    }
    fs::rename(&copy, &dest)?;
    verify(&dest, hash)
}

impl Spec {
    pub(super) fn import(
        &self,
        id: &str,
        source: &Path,
        check: impl Fn() -> Option<work_host::plugins::InspectorAdmission>,
    ) -> io::Result<()> {
        if !source.symlink_metadata()?.is_dir() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        import_at(
            &config_dir()?,
            id,
            &self.sha256,
            &source.canonicalize()?,
            check,
        )
    }
}

fn remove_at(config: &Path, id: &str, hash: &str) -> io::Result<()> {
    let path = location(config, id, hash)?;
    if !path.try_exists()? {
        return Ok(());
    }
    verify(&path, hash)?;
    fs::remove_dir_all(&path)?;
    if path.try_exists()? {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    Ok(())
}

pub(in crate::shell) fn cleanup_runtime(
    record: &work_host::plugins::Record,
) -> Option<impl FnOnce() -> bool + use<>> {
    if !record
        .inspector_grants
        .contains(work_plugin_api::LAUNCH_WORKSPACE)
    {
        return None;
    }
    let bundle = record.inspector_bundle().ok()??;
    let entry = record.manifest.contributions.iter().find_map(|c| match c {
        work_plugin_api::Contribution::Ui {
            id,
            slot: work_plugin_api::UiSlot::InspectorTabs,
            ..
        } => bundle.html(id),
        _ => None,
    })?;
    let spec = Spec::parse(entry)?;
    let id = record.manifest.id.clone();
    let config = config_dir().ok()?;
    if !location(&config, &id, &spec.sha256).ok()?.is_dir() {
        return None;
    }
    Some(move || remove_at(&config, &id, &spec.sha256).is_ok())
}

// Hold a descriptor across consent and service lifetime. A replacement directory
// at the same path must not inherit the previous checkout's approval.
pub(super) struct ProjectRoot {
    requested: PathBuf,
    canonical: PathBuf,
    directory: File,
}
impl ProjectRoot {
    pub(super) fn capture(requested: &Path) -> Option<Self> {
        if !requested.is_absolute() {
            return None;
        }
        let canonical = requested.canonicalize().ok()?;
        let directory = File::options()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
            .open(&canonical)
            .ok()?;
        let root = Self {
            requested: requested.to_owned(),
            canonical,
            directory,
        };
        root.current().then_some(root)
    }
    pub(super) fn path(&self) -> &Path {
        &self.canonical
    }
    pub(super) fn recovery_identity(&self, identity: &str) -> Option<String> {
        let meta = self.directory.metadata().ok()?;
        Some(work_plugin_api::Archive::digest(
            serde_json::to_vec(&(identity, meta.dev(), meta.ino()))
                .ok()?
                .as_slice(),
        ))
    }
    pub(super) fn current(&self) -> bool {
        let Ok(path) = self.requested.canonicalize() else {
            return false;
        };
        if path != self.canonical {
            return false;
        }
        let (Ok(now), Ok(held)) = (path.symlink_metadata(), self.directory.metadata()) else {
            return false;
        };
        now.is_dir() && now.dev() == held.dev() && now.ino() == held.ino()
    }
}

pub(super) struct Service {
    pub(super) project: std::sync::Arc<ProjectRoot>,
    child: Child,
    pub(super) staged_bytes: u64,
    _temp: tempfile::TempDir,
    pub port: u16,
    pub token: String,
}

impl Service {
    pub fn start(
        spec: &Spec,
        id: &str,
        approved: std::sync::Arc<ProjectRoot>,
        check: impl FnOnce() -> Option<(InspectorAdmission, Option<InspectorAdmission>)>,
    ) -> Option<Self> {
        let config = work_client::native_config_directory()?
            .canonicalize()
            .ok()?;
        if !approved.current() {
            return None;
        }
        let project = approved.canonical.clone();
        let home = PathBuf::from(std::env::var_os("HOME")?)
            .canonicalize()
            .ok()?;
        if !project.is_dir()
            || home.starts_with(&project)
            || config.starts_with(&project)
            || project.starts_with(&config)
        {
            return None;
        }
        let source = location(&config, id, &spec.sha256).ok()?;
        let temp = tempfile::Builder::new()
            .prefix("work-space-")
            .tempdir()
            .ok()?;
        let root = temp.path().canonicalize().ok()?;
        if root.starts_with(&project) {
            return None;
        }
        let runtime = root.join("runtime");
        let profile = root.join("profile");
        fs::create_dir(&profile).ok()?;
        let staged_bytes = stage(&source, &runtime, &spec.sha256).ok()?;
        let token = spec
            .token_env
            .as_ref()
            .map(|_| {
                uuid::Uuid::new_v4().simple().to_string()
                    + &uuid::Uuid::new_v4().simple().to_string()
            })
            .unwrap_or_default();
        let mut cmd = Command::new("/usr/bin/sandbox-exec");
        cmd.process_group(0)
            .env_clear()
            .current_dir(&project)
            .env("HOME", &profile)
            .env("TMPDIR", &profile)
            .env("LANG", "en_US.UTF-8")
            .env("PATH", "/usr/bin:/bin")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        for (key, path) in [
            ("RUNTIME", &runtime),
            ("PROFILE", &profile),
            ("PROJECT", &project),
        ] {
            cmd.arg("-D").arg(format!("{key}={}", path.to_str()?));
        }
        if let Some(env) = &spec.token_env {
            cmd.env(env, &token);
        }
        let grant = check()?;
        let terminal = grant.1.is_some();
        if terminal && spec.credential_prefix.is_none() {
            return None;
        }
        cmd.arg("-p")
            .arg(sandbox(terminal))
            .arg(runtime.join("server"));
        for arg in &spec.arguments {
            match arg.as_str() {
                "{project}" => cmd.arg(&project),
                "{profile}" => cmd.arg(&profile),
                "{web}" => cmd.arg(runtime.join("web")),
                _ => cmd.arg(arg),
            };
        }
        if !approved.current() {
            return None;
        }
        let child = cmd.spawn().ok()?;
        drop(grant);
        let mut service = Self {
            project: approved,
            child,
            staged_bytes,
            _temp: temp,
            port: 0,
            token,
        };
        // A service can print credentials. Drain its private pipe without logging it.
        let stderr = service.child.stderr.take()?;
        let (send, recv) = mpsc::sync_channel(1);
        let prefix = spec.ready_prefix.clone();
        let credentials = spec.credential_prefix.clone();
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stderr);
            let mut port = None;
            let mut line = String::new();
            for _ in 0..256 {
                line.clear();
                if !matches!(reader.by_ref().take(4096).read_line(&mut line), Ok(1..))
                    || !line.ends_with('\n')
                {
                    break;
                }
                if let Some(value) = ready_port(&line, &prefix) {
                    port = Some(value);
                    if credentials.is_none() {
                        let _ = send.send((value, None));
                        break;
                    }
                } else if let (Some(value), Some(marker)) = (port, &credentials)
                    && let Some(secret) = credential(&line, marker, value)
                {
                    let _ = send.send((value, Some(secret)));
                    break;
                }
            }
            drop(send);
            let _ = io::copy(&mut reader, &mut io::sink());
        });
        let (port, secret) = recv.recv_timeout(START_TIMEOUT).ok()?;
        service.port = port;
        if let Some(secret) = secret {
            service.token = secret;
        }
        (service.alive() && service.project.current()).then_some(service)
    }
    pub(super) fn usage(&mut self) -> Option<work_host::plugins::background::ChildUsage> {
        work_host::plugins::background::child_usage(&mut self.child)
    }
    pub(super) fn tree_usage(&mut self) -> Option<Totals> {
        descendants::sample(&mut self.child)
    }
    pub fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }
}

// The child may issue a per-launch credential through its private startup pipe.
// Never send it to a browser URL, shell environment, log or persistence layer.
fn credential(line: &str, prefix: &str, port: u16) -> Option<String> {
    let value = line
        .trim_end()
        .strip_prefix(prefix)?
        .strip_prefix(&format!("{READY}{port}/?token="))?;
    ((32..=128).contains(&value.len())
        && value
            .bytes()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, b'-' | b'_')))
    .then(|| value.to_owned())
}

fn ready_port(line: &str, prefix: &str) -> Option<u16> {
    let port = line
        .trim_end()
        .strip_prefix(prefix)?
        .strip_prefix(READY)?
        .strip_suffix('/')?
        .parse::<u16>()
        .ok()?;
    (port >= 1024).then_some(port)
}

impl Drop for Service {
    fn drop(&mut self) {
        // Sampling and health checks can reap a dead process. Do not target a
        // numeric process group after the child identity has been released.
        if !self.alive() {
            return;
        }
        // SAFETY: process_group(0) gives this child a fresh, private process group.
        unsafe {
            libc::killpg(self.child.id() as i32, libc::SIGKILL);
        }
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_removed_replaced_or_redirected_checkout_is_not_the_approved_directory() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("checkout");
        fs::create_dir(&path).unwrap();
        let held = ProjectRoot::capture(&path).unwrap();
        assert!(held.current());
        let original = dir.path().join("original");
        fs::rename(&path, &original).unwrap();
        assert!(!held.current());
        fs::create_dir(&path).unwrap();
        assert!(!held.current());
        assert!(ProjectRoot::capture(&path).unwrap().current());
        fs::remove_dir(&path).unwrap();
        std::os::unix::fs::symlink(&original, &path).unwrap();
        assert!(!held.current());
        assert!(ProjectRoot::capture(Path::new("relative")).is_none());
    }
    #[test]
    fn import_requires_current_approval_and_preserves_modified_bundles() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let hash = format!(
            "{:x}",
            Sha256::digest(
                b"server\0\0\0\0\0\0\0\0\x0aexecutableweb/index.html\0\0\0\0\0\0\0\0\x03web"
            )
        );
        let src = root.join("src");
        fs::create_dir_all(src.join("web")).unwrap();
        fs::write(src.join("server"), b"executable").unwrap();
        fs::write(src.join("web/index.html"), b"web").unwrap();
        assert_eq!(stage(&src, &root.join("staged"), &hash).unwrap(), 13);
        let dest = location(root, "sample", &hash).unwrap();
        assert!(import_at(root, "sample", &hash, &src, || None::<()>).is_err());
        assert!(!dest.exists());
        let calls = std::cell::Cell::new(0);
        assert!(
            import_at(root, "sample", &hash, &src, || {
                calls.set(calls.get() + 1);
                (calls.get() == 1).then_some(())
            })
            .is_err()
        );
        assert!(!dest.exists());
        fs::write(src.join(".DS_Store"), b"fixture").unwrap();
        import_at(root, "sample", &hash, &src, || Some(())).unwrap();
        verify(&dest, &hash).unwrap();
        fs::write(dest.join("web/index.html"), b"edited").unwrap();
        assert!(import_at(root, "sample", &hash, &src, || Some(())).is_err());
        assert!(remove_at(root, "sample", &hash).is_err());
        assert!(dest.exists());
        fs::write(dest.join("web/index.html"), b"web").unwrap();
        remove_at(root, "sample", &hash).unwrap();
        assert!(!dest.exists());
        assert!(location(root, "../outside", &hash).is_err());
        std::os::unix::fs::symlink(&src, &dest).unwrap();
        assert!(remove_at(root, "sample", &hash).is_err());
        assert!(src.exists());
    }
    #[test]
    fn require_platform_digest_and_restricted_auth_keys() {
        let spec = serde_json::json!({
            "sha256":"a".repeat(64), "platform":format!("macos-{}",std::env::consts::ARCH),
            "arguments":["{project}","{web}","{profile}"],"tokenEnv":"TEST_TOKEN",
            "cookie":"test_session", "readyPrefix":"ready "
        });
        let entry = |value: &serde_json::Value| {
            format!("<script type=\"application/json\">{value}</script>")
        };
        assert!(!Spec::parse(&entry(&spec)).unwrap().separate_window);
        assert!(!Spec::parse(&entry(&spec)).unwrap().idle_suspend);
        let mut separate = spec.clone();
        separate["idleSuspend"] = true.into();
        assert!(Spec::parse(&entry(&separate)).unwrap().idle_suspend);
        separate["separateWindow"] = true.into();
        assert!(Spec::parse(&entry(&separate)).unwrap().separate_window);
        for (field, value) in [
            ("platform", "other"),
            ("separateWindow", "true"),
            ("idleSuspend", "true"),
            ("cookie", "x; Path=/"),
            ("tokenEnv", "PATH"),
            ("sha256", "../"),
            ("extra", "unsupported"),
        ] {
            let mut invalid = spec.clone();
            invalid[field] = value.into();
            assert!(Spec::parse(&entry(&invalid)).is_none());
        }
        assert!(Spec::parse(&(entry(&spec) + "<script>alert(1)</script>")).is_none());
    }
    #[test]
    fn terminal_is_opt_in_and_startup_credential_must_match_endpoint() {
        assert!(!sandbox(false).contains("pseudo-tty"));
        assert!(sandbox(true).contains("com.apple.sandbox.pty"));
        let secret = uuid::Uuid::new_v4().simple().to_string();
        let record = format!("launch http://127.0.0.1:45678/?token={secret}\n");
        assert_eq!(credential(&record, "launch ", 45678), Some(secret));
        assert!(credential(&record, "launch ", 45679).is_none());
        assert!(credential(&record.replace("127.0.0.1", "other"), "launch ", 45678).is_none());
        assert!(credential(&record.replace('?', "?other=1&"), "launch ", 45678).is_none());
    }
    #[test]
    fn only_explicit_loopback_readiness() {
        assert_eq!(
            ready_port("ready http://127.0.0.1:45001/\n", "ready "),
            Some(45001)
        );
        for invalid in [
            "http://127.0.0.1:45001/",
            "ready http://0.0.0.0:45001/",
            "ready http://127.0.0.1:12/",
            "ready http://127.0.0.1:45001/?token=x",
        ] {
            assert_eq!(ready_port(invalid, "ready "), None)
        }
    }
    #[test]
    fn runtime_tampering_and_symlinks_fail() {
        let src = tempfile::tempdir().unwrap();
        let src = src.path();
        fs::create_dir(src.join("web")).unwrap();
        fs::write(src.join("server"), b"executable").unwrap();
        fs::write(src.join("web/index.html"), b"web").unwrap();
        let hash = format!(
            "{:x}",
            Sha256::digest(
                b"server\0\0\0\0\0\0\0\0\x0aexecutableweb/index.html\0\0\0\0\0\0\0\0\x03web"
            )
        );
        let copy = || stage(src, tempfile::tempdir().unwrap().path(), &hash);
        copy().unwrap();
        fs::write(src.join("server"), b"changed").unwrap();
        assert!(copy().is_err());
        std::os::unix::fs::symlink("/", src.join("link")).unwrap();
        assert!(collect(src, Path::new(""), &mut vec![]).is_err());
    }
}
