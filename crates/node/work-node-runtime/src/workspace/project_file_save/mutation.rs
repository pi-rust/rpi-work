use std::{
    fs::{self, File, Metadata},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

use sha2::{Digest, Sha256};
use work_node_api::api::ProjectFileMutation;

use super::{
    FILE_WRITES, LocalError, LocalWorkspace, WorkspaceError, browsable, conflict, invalid,
    missing_file, open_regular_file, parent, plain_directory, project_path, regular_metadata,
    valid_revision,
};

const MAX_FILE_BYTES: u64 = 256 * 1024 * 1024;

impl LocalWorkspace {
    pub async fn mutate_project_file(
        &self,
        project_id: &str,
        request: ProjectFileMutation,
    ) -> Result<(), WorkspaceError> {
        let root = self.project_root(project_id)?;
        tokio::task::spawn_blocking(move || mutate(&root, &request))
            .await
            .map_err(|_| invalid("project file mutation worker failed"))?
    }

    pub async fn project_file_revision(
        &self,
        project_id: &str,
        path: &str,
    ) -> Result<String, WorkspaceError> {
        let root = self.project_root(project_id)?;
        let path = path.to_owned();
        tokio::task::spawn_blocking(move || {
            let _write = FILE_WRITES.lock().map_err(|_| LocalError::Poisoned)?;
            snapshot(&root, &path).map(|(_, _, revision)| revision)
        })
        .await
        .map_err(|_| invalid("project file revision worker failed"))?
    }
}

fn mutate(root: &Path, request: &ProjectFileMutation) -> Result<(), WorkspaceError> {
    let _write = FILE_WRITES.lock().map_err(|_| LocalError::Poisoned)?;
    match request {
        ProjectFileMutation::CreateFile { path } => {
            let path = destination_path(root, path)?;
            fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(path)
                .map_err(destination_error)?;
        }
        ProjectFileMutation::CreateDirectory { path } => {
            let path = destination_path(root, path)?;
            fs::create_dir(path).map_err(destination_error)?;
        }
        ProjectFileMutation::CopyFile {
            source,
            destination,
        } => copy(root, source, destination)?,
        ProjectFileMutation::RenameFile {
            source,
            destination,
            expected_sha256,
        } => {
            let destination = destination_path(root, destination)?;
            let path = verify_revision(root, source, expected_sha256)?;
            checked_parent(root, &destination)?;
            rename_noreplace(&path, &destination).map_err(destination_error)?;
        }
        ProjectFileMutation::DeleteFile {
            path,
            expected_sha256,
        } => {
            let path = verify_revision(root, path, expected_sha256)?;
            fs::remove_file(path).map_err(missing_file)?;
        }
    }
    Ok(())
}

fn checked_parent<'a>(root: &Path, path: &'a Path) -> Result<&'a Path, WorkspaceError> {
    let parent = parent(path)?;
    plain_directory(parent, false)?;
    check_resolved(root, parent)?;
    Ok(parent)
}

fn check_resolved(root: &Path, path: &Path) -> Result<(), WorkspaceError> {
    let canonical_root = fs::canonicalize(root).map_err(LocalError::from)?;
    let canonical_path = fs::canonicalize(path).map_err(missing_file)?;
    if !canonical_path
        .strip_prefix(canonical_root)
        .is_ok_and(browsable)
    {
        return Err(invalid("path is outside the browsable project"));
    }
    Ok(())
}

fn mutation_path(root: &Path, path: &str) -> Result<PathBuf, WorkspaceError> {
    // HFS+ ignores these code points in filename comparisons. Reject aliases
    // for hidden paths before entering the project tree.
    #[cfg(target_os = "macos")]
    {
        let comparable: String = path.chars().filter(|character| !matches!(character,
            '\u{200c}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{206a}'..='\u{206f}' | '\u{feff}'
        )).collect();
        if !browsable(Path::new(&comparable)) {
            return Err(invalid("expected a browsable project-relative path"));
        }
    }
    #[cfg(windows)]
    if path
        .split('/')
        .any(|part| part.eq_ignore_ascii_case("git~1"))
    {
        return Err(invalid("expected a browsable project-relative path"));
    }
    project_path(root, path)
}

fn destination_path(root: &Path, path: &str) -> Result<PathBuf, WorkspaceError> {
    let path = mutation_path(root, path)?;
    checked_parent(root, &path)?;
    match fs::symlink_metadata(&path) {
        Ok(_) => Err(conflict(
            "a project entry already exists at the destination",
        )),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(path),
        Err(error) => Err(LocalError::from(error).into()),
    }
}

fn destination_error(error: io::Error) -> WorkspaceError {
    match error.kind() {
        io::ErrorKind::AlreadyExists => {
            conflict("a project entry already exists at the destination")
        }
        io::ErrorKind::CrossesDevices | io::ErrorKind::Unsupported => {
            LocalError::Unsupported("filesystem does not support this file mutation".into()).into()
        }
        _ => missing_file(error).into(),
    }
}

fn source_file(root: &Path, path: &str) -> Result<(PathBuf, File, Metadata), WorkspaceError> {
    let path = mutation_path(root, path)?;
    let file = open_regular_file(&path, false)?;
    check_resolved(root, &path)?;
    let metadata = file.metadata().map_err(LocalError::from)?;
    if metadata.len() > MAX_FILE_BYTES {
        return Err(invalid("project file exceeds the 256 MiB mutation limit"));
    }
    Ok((path, file, metadata))
}

fn transfer(source: &File, output: &mut impl Write) -> Result<(), WorkspaceError> {
    let count = io::copy(&mut source.take(MAX_FILE_BYTES + 1), output).map_err(LocalError::from)?;
    if count > MAX_FILE_BYTES {
        return Err(invalid("project file exceeds the 256 MiB mutation limit"));
    }
    Ok(())
}

fn unchanged(root: &Path, path: &Path, before: &Metadata) -> Result<(), WorkspaceError> {
    checked_parent(root, path)?;
    let after = regular_metadata(path)?;
    if !same_snapshot(before, &after) {
        return Err(conflict("project file changed on disk"));
    }
    Ok(())
}

#[cfg(unix)]
fn same_snapshot(before: &Metadata, after: &Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    before.dev() == after.dev()
        && before.ino() == after.ino()
        && before.len() == after.len()
        && before.mtime() == after.mtime()
        && before.mtime_nsec() == after.mtime_nsec()
        && before.ctime() == after.ctime()
        && before.ctime_nsec() == after.ctime_nsec()
}

#[cfg(windows)]
fn same_snapshot(before: &Metadata, after: &Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    before.creation_time() == after.creation_time()
        && before.last_write_time() == after.last_write_time()
        && before.file_size() == after.file_size()
        && before.file_attributes() == after.file_attributes()
}

fn snapshot(root: &Path, path: &str) -> Result<(PathBuf, Metadata, String), WorkspaceError> {
    let (path, file, before) = source_file(root, path)?;
    let mut digest = Sha256::new();
    transfer(&file, &mut digest)?;
    unchanged(root, &path, &before)?;
    Ok((path, before, format!("{:x}", digest.finalize())))
}

fn verify_revision(root: &Path, path: &str, expected: &str) -> Result<PathBuf, WorkspaceError> {
    if !valid_revision(expected) {
        return Err(invalid("invalid project file revision"));
    }
    let (path, _, observed) = snapshot(root, path)?;
    if observed != expected {
        return Err(conflict("project file changed on disk"));
    }
    Ok(path)
}

fn copy(root: &Path, source: &str, destination: &str) -> Result<(), WorkspaceError> {
    let destination = destination_path(root, destination)?;
    let (source, file, before) = source_file(root, source)?;
    let mut stage = tempfile::Builder::new()
        .prefix(".rpi-work-copy-")
        .tempfile_in(parent(&destination)?)
        .map_err(LocalError::from)?;
    transfer(&file, stage.as_file_mut())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        stage
            .as_file()
            .set_permissions(fs::Permissions::from_mode(
                before.permissions().mode() & 0o777,
            ))
            .map_err(LocalError::from)?;
    }
    stage.as_file().sync_all().map_err(LocalError::from)?;
    unchanged(root, &source, &before)?;
    checked_parent(root, &destination)?;
    stage
        .persist_noclobber(destination)
        .map_err(|error| destination_error(error.error))?;
    Ok(())
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[allow(unsafe_code)]
fn rename_noreplace(source: &Path, destination: &Path) -> io::Result<()> {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    let source = CString::new(source.as_os_str().as_bytes())?;
    let destination = CString::new(destination.as_os_str().as_bytes())?;
    // SAFETY: Both paths are live, NUL-terminated strings. The kernel handles
    // the rename without replacing a destination or unlinking the source first.
    #[cfg(target_os = "macos")]
    let result =
        unsafe { libc::renamex_np(source.as_ptr(), destination.as_ptr(), libc::RENAME_EXCL) };
    #[cfg(target_os = "linux")]
    let result = unsafe {
        libc::renameat2(
            libc::AT_FDCWD,
            source.as_ptr(),
            libc::AT_FDCWD,
            destination.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn rename_noreplace(source: &Path, destination: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn MoveFileExW(source: *const u16, destination: *const u16, flags: u32) -> i32;
    }
    let source = fs::canonicalize(source)?;
    let destination = fs::canonicalize(destination.parent().ok_or(io::ErrorKind::InvalidInput)?)?
        .join(destination.file_name().ok_or(io::ErrorKind::InvalidInput)?);
    let wide = |path: &Path| {
        path.as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>()
    };
    let source = wide(&source);
    let destination = wide(&destination);
    // SAFETY: Both buffers are live, NUL-terminated paths. Zero flags prohibit
    // destination replacement and cross-volume copy/delete fallback.
    let result = unsafe { MoveFileExW(source.as_ptr(), destination.as_ptr(), 0) };
    if result == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
fn rename_noreplace(_source: &Path, _destination: &Path) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_mutations_preserve_existing_content_on_conflict() {
        let directory = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(directory.path()).unwrap();
        let apply = |request| mutate(&root, &request);
        apply(ProjectFileMutation::CreateDirectory { path: "src".into() }).unwrap();
        apply(ProjectFileMutation::CreateFile {
            path: "src/a.bin".into(),
        })
        .unwrap();
        let file = root.join("src/a.bin");
        fs::write(&file, [0, 255, 8]).unwrap();
        let copy = ProjectFileMutation::CopyFile {
            source: "src/a.bin".into(),
            destination: "copy.bin".into(),
        };
        apply(copy.clone()).unwrap();
        assert_eq!(fs::read(root.join("copy.bin")).unwrap(), [0, 255, 8]);
        assert!(apply(copy).is_err());
        let (_, _, revision) = snapshot(&root, "src/a.bin").unwrap();
        let rename = |destination: &str| ProjectFileMutation::RenameFile {
            source: "src/a.bin".into(),
            destination: destination.into(),
            expected_sha256: revision.clone(),
        };
        assert!(apply(rename("copy.bin")).is_err());
        assert_eq!(fs::read(&file).unwrap(), [0, 255, 8]);
        fs::write(&file, [0, 255, 9]).unwrap();
        assert!(apply(rename("renamed.bin")).is_err());
        assert!(!root.join("renamed.bin").exists());
        assert_eq!(fs::read(&file).unwrap(), [0, 255, 9]);
        fs::write(&file, [0, 255, 8]).unwrap();
        apply(rename("renamed.bin")).unwrap();
        assert!(!file.exists());
        fs::write(root.join("renamed.bin"), [0, 255, 9]).unwrap();
        let delete = |expected_sha256| ProjectFileMutation::DeleteFile {
            path: "renamed.bin".into(),
            expected_sha256,
        };
        assert!(apply(delete(revision)).is_err());
        assert_eq!(fs::read(root.join("renamed.bin")).unwrap(), [0, 255, 9]);
        apply(delete(snapshot(&root, "renamed.bin").unwrap().2)).unwrap();
        assert!(!root.join("renamed.bin").exists());
        assert_eq!(fs::read(root.join("copy.bin")).unwrap(), [0, 255, 8]);
    }

    #[test]
    fn traversal_and_hidden_repository_paths_are_refused() {
        let directory = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(directory.path()).unwrap();
        fs::create_dir(root.join(".git")).unwrap();
        for path in [
            "../escaped",
            "sub/../escaped",
            ".git/new",
            ".GIT/new",
            "/absolute",
            "alias:stream",
        ] {
            assert!(
                mutate(
                    &root,
                    &ProjectFileMutation::CreateFile { path: path.into() }
                )
                .is_err(),
                "{path}"
            );
        }
        assert_eq!(fs::read_dir(root.join(".git")).unwrap().count(), 0);
    }

    #[cfg(unix)]
    #[test]
    fn source_symlinks_and_destination_symlink_ancestors_are_refused() {
        let directory = tempfile::tempdir().unwrap();
        let base = fs::canonicalize(directory.path()).unwrap();
        let root = base.join("project");
        fs::create_dir(&root).unwrap();
        fs::write(base.join("outside"), b"outside").unwrap();
        std::os::unix::fs::symlink(base.join("outside"), root.join("link")).unwrap();
        std::os::unix::fs::symlink(&base, root.join("parent-link")).unwrap();
        assert!(snapshot(&root, "link").is_err());
        assert!(
            mutate(
                &root,
                &ProjectFileMutation::CopyFile {
                    source: "link".into(),
                    destination: "copy".into()
                }
            )
            .is_err()
        );
        assert!(
            mutate(
                &root,
                &ProjectFileMutation::CreateFile {
                    path: "parent-link/new".into()
                }
            )
            .is_err()
        );
        assert!(!base.join("new").exists());
        assert_eq!(fs::read(base.join("outside")).unwrap(), b"outside");
    }
}
