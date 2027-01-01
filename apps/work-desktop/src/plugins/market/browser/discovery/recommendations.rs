//! A single read authorized for the displayed local project. No project-provided paths.
use super::*;
use semver::{Version, VersionReq};
use serde::Deserialize;
use std::{
    collections::HashSet,
    fs::File,
    io::{self, Read as _},
    path::{Component, Path},
};

const FILE: &str = ".workrpi-plugins.json";
// Bound untrusted input, row count and semver parsing independently.
const MAX_BYTES: u64 = 16 * 1024;
const MAX_ROWS: usize = 32;
const MAX_REQUIREMENT: usize = 96;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Document {
    schema_version: u8,
    plugins: Vec<Entry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    id: String,
    version: String,
}

struct Recommendation {
    id: String,
    version: VersionReq,
}

fn parse(bytes: &[u8]) -> Option<Vec<Recommendation>> {
    let doc: Document = serde_json::from_slice(bytes).ok()?;
    if doc.schema_version != 1 || doc.plugins.len() > MAX_ROWS {
        return None;
    }
    let mut ids = HashSet::new();
    doc.plugins
        .iter()
        .map(|entry| {
            if !work_plugin_api::is_plugin_id(&entry.id)
                || !ids.insert(canonical_plugin_id(&entry.id))
                || entry.version.is_empty()
                || entry.version.len() > MAX_REQUIREMENT
                || !entry
                    .version
                    .bytes()
                    .all(|b| b.is_ascii_graphic() || b == b' ')
            {
                return None;
            }
            Some(Recommendation {
                id: entry.id.clone(),
                version: VersionReq::parse(&entry.version).ok()?,
            })
        })
        .collect()
}

fn valid_root(path: &Path) -> bool {
    path.is_absolute()
        && path.file_name().is_some()
        && !path.components().any(|c| c == Component::ParentDir)
        && path.to_str().is_some_and(|s| {
            !s.chars().any(|c| {
                c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
            })
        })
}

#[cfg(unix)]
fn open(root: &Path) -> io::Result<File> {
    use std::{
        ffi::CString,
        os::{
            fd::{AsRawFd, FromRawFd},
            unix::{ffi::OsStrExt, fs::MetadataExt},
        },
    };
    let mut dir = File::open("/")?;
    // Open each component relative to the previous descriptor. O_NOFOLLOW applies
    // even if a parent is swapped during traversal. Never block on a named pipe.
    let flags =
        libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NOCTTY | libc::O_NONBLOCK;
    let mut components = root
        .components()
        .chain([Component::Normal(FILE.as_ref())])
        .peekable();
    while let Some(part) = components.next() {
        let Component::Normal(name) = part else {
            continue;
        };
        let name = CString::new(name.as_bytes())?;
        let child_flags = if components.peek().is_none() {
            flags
        } else {
            flags | libc::O_DIRECTORY
        };
        // SAFETY: both arguments live through openat, no O_CREAT, ownership of
        // each successful descriptor is transferred exactly once.
        dir = unsafe {
            let fd = libc::openat(dir.as_raw_fd(), name.as_ptr(), child_flags);
            if fd < 0 {
                return Err(io::Error::last_os_error());
            }
            File::from_raw_fd(fd)
        };
    }
    if dir.metadata()?.nlink() != 1 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(dir)
}

#[cfg(windows)]
fn open(root: &Path) -> io::Result<File> {
    use std::{
        os::windows::fs::{MetadataExt, OpenOptionsExt},
        path::Prefix,
    };
    use windows::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
        FILE_SHARE_READ, FILE_SHARE_WRITE,
    };
    if !matches!(root.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    // Refuse reparse points. Without FILE_SHARE_DELETE each ancestor remains
    // pinned until the file handle has been acquired.
    let child = |path: &Path, directory| -> io::Result<File> {
        let file = File::options()
            .read(true)
            .share_mode((FILE_SHARE_READ | FILE_SHARE_WRITE).0)
            .custom_flags((FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS).0)
            .open(path)?;
        let meta = file.metadata()?;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0
            || meta.is_dir() != directory
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(file)
    };
    let mut parents = Vec::new();
    for parent in root.ancestors().collect::<Vec<_>>().into_iter().rev() {
        parents.push(child(parent, true)?);
    }
    child(&root.join(FILE), false)
}

#[cfg(not(any(unix, windows)))]
fn open(_: &Path) -> io::Result<File> {
    Err(io::ErrorKind::Unsupported.into())
}

fn read(root: &Path) -> Option<Vec<Recommendation>> {
    if !valid_root(root) {
        return None;
    }
    let file = open(root).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 != meta.len() {
        return None;
    }
    parse(&bytes)
}

#[derive(Clone)]
pub(super) struct Scope {
    node: Node,
    project: String,
    root: PathBuf,
    navigation: u64,
    registration: u64,
}

impl Scope {
    pub(super) fn capture(shell: &Shell) -> Option<Self> {
        let node = shell.node.as_ref().filter(|node| node.is_local())?;
        let project = shell.snapshot.projects.get(shell.project?)?;
        if project.removed || project.id.is_empty() || !valid_root(Path::new(&project.path)) {
            return None;
        }
        Some(Self {
            node: node.clone(),
            project: project.id.clone(),
            root: PathBuf::from(&project.path),
            navigation: shell.navigation_revision,
            registration: shell.desktop_plugins.archives.revision,
        })
    }

    pub(super) fn current(&self, shell: &Shell) -> bool {
        shell.discovery_visible()
            && Self::capture(shell).is_some_and(|new| {
                self.node.same_connection(&new.node)
                    && self.navigation == new.navigation
                    && self.registration == new.registration
                    && self.project == new.project
                    && self.root == new.root
            })
    }
}

pub(super) struct Read {
    pub(super) scope: Scope,
    request: Uuid,
    rows: Option<Result<Vec<Recommendation>, ()>>,
    _task: Task<()>,
}

impl Shell {
    pub(super) fn read_recommendations(
        &mut self,
        panel: Uuid,
        scope: &Scope,
        cx: &mut Context<Self>,
    ) {
        if self.discovery().panel != Some(panel)
            || self.discovery().project.is_some()
            || !scope.current(self)
        {
            return;
        }
        let request = Uuid::new_v4();
        let root = scope.root.clone();
        let worker = cx
            .background_executor()
            .spawn(async move { read(&root).ok_or(()) });
        let task = cx.spawn(async move |this, cx| {
            let rows = worker.await;
            let _ = this.update(cx, |shell, cx| {
                if shell
                    .discovery()
                    .project
                    .as_ref()
                    .is_some_and(|p| p.request == request && p.scope.current(shell))
                    && let Some(project) =
                        &mut shell.resource_settings.plugins.market.discovery.project
                {
                    project.rows = Some(rows);
                    cx.notify();
                }
            });
        });
        self.resource_settings.plugins.market.discovery.project = Some(Read {
            scope: scope.clone(),
            request,
            rows: None,
            _task: task,
        });
        cx.notify();
    }

    pub(super) fn recommendation_controls(
        &self,
        panel: Uuid,
        query: &str,
        cx: &Context<Self>,
    ) -> Div {
        let Some(scope) = Scope::capture(self) else {
            return column().child(self.text(
                self.tr(
                    "项目推荐仅适用于当前本机项目。",
                    "Project recommendations require a current local project.",
                ),
                12.,
                self.palette.muted,
            ));
        };
        let mut body = column().child(self.text(
            scope.root.join(FILE).display().to_string(),
            12.,
            self.palette.text,
        ));
        let Some(project) = self
            .discovery()
            .project
            .as_ref()
            .filter(|p| p.scope.current(self))
        else {
            return body.child(
                row()
                    .child(self.market_action(
                        "market-project-read",
                        self.tr(
                            "信任此项目并读取一次推荐",
                            "Trust this project and read recommendations once",
                        ),
                        true,
                        cx,
                        move |shell, cx| shell.read_recommendations(panel, &scope, cx),
                    ))
                    .child(self.text(
                        self.tr(
                            "仅在本机比较，不联网、不安装。",
                            "Local comparison only. No network or installation.",
                        ),
                        12.,
                        self.palette.muted,
                    )),
            );
        };
        let request = project.request;
        body = body.child(row().child(self.market_action(
            "market-project-clear",
            self.tr("取消并清除推荐", "Cancel and clear recommendations"),
            true,
            cx,
            move |shell, cx| {
                let project = &mut shell.resource_settings.plugins.market.discovery.project;
                if project.as_ref().is_some_and(|p| p.request == request) {
                    *project = None;
                    cx.notify();
                }
            },
        )));
        let rows = match &project.rows {
            None => {
                return body.child(self.text(
                    self.tr("正在读取推荐…", "Reading recommendations…"),
                    12.,
                    self.palette.muted,
                ));
            }
            Some(Err(())) => {
                return body.child(self.text(
                    self.tr(
                        "推荐清单缺失、不可安全读取或格式无效。",
                        "Recommendations missing, unsafe to read or invalid.",
                    ),
                    12.,
                    self.palette.danger,
                ));
            }
            Some(Ok(rows)) => rows,
        };
        let mut matched = false;
        for item in rows {
            let installed = self
                .installed_catalog_plugin(&item.id)
                .map(|r| r.manifest.version.as_str());
            let status = match installed {
                None => self.tr("未安装", "Not installed"),
                Some(v) if Version::parse(v).is_ok_and(|v| item.version.matches(&v)) => {
                    self.tr("版本匹配", "Version matches")
                }
                Some(_) => self.tr("版本不匹配", "Version mismatch"),
            };
            let line = format!(
                "{} · {} · {status} {}",
                item.id,
                item.version,
                installed.unwrap_or_default()
            );
            if matches_plugin_query(query, &[&line, canonical_plugin_id(&item.id)]) {
                let selector = format!("market-project-row/{}", item.id);
                body = body.child(
                    self.text(line, 13., self.palette.text)
                        .id(SharedString::from(selector.clone()))
                        .debug_selector(move || selector.clone()),
                );
                matched = true;
            }
        }
        if !matched {
            body = body.child(self.text(
                self.tr("没有匹配的推荐。", "No matching recommendations."),
                12.,
                self.palette.muted,
            ));
        }
        body
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;

    #[test]
    fn strict_document_rejects_paths_sources_and_alias_collisions() {
        let good = json!({"id":"tools.test", "version":"^1.2"});
        let doc = |plugins| json!({"schemaVersion":1,"plugins":plugins}).to_string();
        let rows = parse(doc(json!([good])).as_bytes()).unwrap();
        assert!(rows[0].version.matches(&Version::new(1, 3, 0)));
        assert!(!rows[0].version.matches(&Version::new(2, 0, 0)));
        for invalid in [
            json!([{"id":"../outside","version":"*"}]),
            json!([{"id":"a","version":"bad"}]),
            json!([{"id":"a","version":"*","url":"https://example.invalid"}]),
            json!([{"id":"a","version":"*","path":"../x"}]),
            json!([{"id":"a","version":" ".repeat(MAX_REQUIREMENT+1)}]),
            json!([good, good]),
            json!([{"id":"pi-rust.review-workbench","version":"*"},{"id":"review-workbench","version":"*"}]),
            json!(
                (0..=MAX_ROWS)
                    .map(|i| json!({"id":format!("p{i}"),"version":"*"}))
                    .collect::<Vec<_>>()
            ),
        ] {
            assert!(parse(doc(invalid).as_bytes()).is_none());
        }
        for invalid in [
            r#"{"schemaVersion":2,"plugins":[]}"#,
            r#"{"schemaVersion":1,"plugins":[],"install":true}"#,
            r#"{"schemaVersion":1,"plugins":[],"plugins":[]}"#,
        ] {
            assert!(parse(invalid.as_bytes()).is_none());
        }
    }

    #[test]
    fn only_read_a_bounded_regular_file_in_the_selected_root() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let file = root.join(FILE);
        assert!(read(&root).is_none());
        fs::write(&file, r#"{"schemaVersion":1,"plugins":[]}"#).unwrap();
        assert!(read(&root).unwrap().is_empty());
        assert!(read(Path::new(".")).is_none());
        // Windows canonicalize returns a verbatim path. PathBuf::join on
        // that prefix would resolve the parent before read could validate it.
        let mut traversal = root.as_os_str().to_owned();
        traversal.push(std::path::MAIN_SEPARATOR_STR);
        traversal.push("child");
        traversal.push(std::path::MAIN_SEPARATOR_STR);
        traversal.push("..");
        let traversal = Path::new(&traversal);
        assert!(traversal.components().any(|c| c == Component::ParentDir));
        assert!(!valid_root(traversal));
        assert!(read(traversal).is_none());
        fs::write(&file, vec![b' '; MAX_BYTES as usize + 1]).unwrap();
        assert!(read(&root).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn rejects_links_at_every_level_and_multiple_links_to_the_file() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let project = root.join("real/project");
        fs::create_dir_all(&project).unwrap();
        fs::write(project.join(FILE), r#"{"schemaVersion":1,"plugins":[]}"#).unwrap();
        symlink(root.join("real"), root.join("alias")).unwrap();
        symlink(project.join(FILE), root.join(FILE)).unwrap();
        assert!(read(&root.join("alias/project")).is_none());
        assert!(read(&root).is_none());
        assert!(read(&project).is_some());
        fs::hard_link(project.join(FILE), root.join("copy")).unwrap();
        assert!(read(&project).is_none());
    }
}
