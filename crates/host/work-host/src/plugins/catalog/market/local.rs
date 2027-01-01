//! Read only a generated file name relative to a user-selected directory.
use std::{
    fs::File,
    io::{self, Read},
    path::{Component, Path},
    sync::Arc,
};

use super::{Archive, Error, INDEX_FILE};

pub(super) struct Directory {
    pub(super) identity: String,
    root: platform::Root,
}

impl Directory {
    pub(super) fn select(path: &Path) -> Result<Self, Error> {
        if !path.is_absolute() || path.components().any(|c| c == Component::ParentDir) {
            return Err(Error::InvalidSource);
        }
        let directory = if path.file_name().is_some_and(|name| name == INDEX_FILE) {
            path.parent().ok_or(Error::InvalidSource)?
        } else {
            path
        };
        // A trailing separator must not turn a final symlink into a parent.
        let normalized = directory.components().collect::<std::path::PathBuf>();
        let directory = normalized.as_path();
        let root = platform::Root::open(directory).map_err(|_| Error::InvalidSource)?;
        let identity = format!(
            "local:{}",
            Archive::digest(directory.as_os_str().as_encoded_bytes())
        );
        Ok(Self { identity, root })
    }

    pub(super) async fn read(
        self: &Arc<Self>,
        name: String,
        limit: usize,
    ) -> Result<Vec<u8>, Error> {
        let directory = self.clone();
        tokio::task::spawn_blocking(move || directory.read_file(&name, limit))
            .await
            .map_err(|_| Error::Unavailable)?
            .map_err(|_| Error::Unavailable)
    }

    pub(super) fn open(&self, name: &str, limit: usize) -> io::Result<File> {
        // Architecture names such as x86_64 occur in verified workspace assets.
        if name.is_empty()
            || name.starts_with('.')
            || !name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-' | b'_'))
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let file = self.root.child(name)?;
        let metadata = file.metadata()?;
        if !metadata.is_file() || metadata.len() > limit as u64 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(file)
    }

    fn read_file(&self, name: &str, limit: usize) -> io::Result<Vec<u8>> {
        let file = self.open(name, limit)?;
        let metadata = file.metadata()?;
        let mut bytes = Vec::new();
        file.take(limit as u64 + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 != metadata.len() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(bytes)
    }
}

#[cfg(unix)]
mod platform {
    use super::{File, Path, io};
    use std::{
        ffi::CString,
        os::{
            fd::{AsRawFd, FromRawFd},
            unix::fs::{MetadataExt, OpenOptionsExt},
        },
    };

    pub(super) struct Root(File);

    impl Root {
        pub(super) fn open(path: &Path) -> io::Result<Self> {
            // Retain the directory descriptor across selection, index and TAR reads.
            File::options()
                .read(true)
                .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
                .open(path)
                .map(Self)
        }

        #[allow(unsafe_code)]
        pub(super) fn child(&self, name: &str) -> io::Result<File> {
            let name = CString::new(name)?;
            // No final symlink traversal, terminal acquisition or blocking on a FIFO.
            let flags = libc::O_RDONLY
                | libc::O_CLOEXEC
                | libc::O_NOFOLLOW
                | libc::O_NONBLOCK
                | libc::O_NOCTTY;
            // SAFETY: both borrows outlive openat. We never set O_CREAT and only
            // transfer ownership of a successfully opened descriptor once.
            let file = unsafe {
                let fd = libc::openat(self.0.as_raw_fd(), name.as_ptr(), flags);
                if fd < 0 {
                    return Err(io::Error::last_os_error());
                }
                File::from_raw_fd(fd)
            };
            if file.metadata()?.nlink() != 1 {
                return Err(io::ErrorKind::InvalidData.into());
            }
            Ok(file)
        }
    }
}

#[cfg(windows)]
mod platform {
    use super::{File, Path, io};
    use std::{
        os::windows::fs::{MetadataExt, OpenOptionsExt},
        path::{Component, PathBuf, Prefix},
    };

    pub(super) struct Root {
        path: PathBuf,
        // No FILE_SHARE_DELETE on any parent, preventing directory replacement.
        _parents: Vec<File>,
    }

    fn open(path: &Path, directory: bool) -> io::Result<File> {
        // Win32 CreateFileW flags for directory handles and reparse points.
        const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        const BACKUP_SEMANTICS: u32 = 0x0200_0000;
        const REPARSE_POINT: u32 = 0x400;
        const SHARE_READ_WRITE: u32 = 3;
        let file = File::options()
            .read(true)
            .share_mode(SHARE_READ_WRITE)
            .custom_flags(OPEN_REPARSE_POINT | BACKUP_SEMANTICS)
            .open(path)?;
        let metadata = file.metadata()?;
        if metadata.file_attributes() & REPARSE_POINT != 0 || metadata.is_dir() != directory {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        Ok(file)
    }

    impl Root {
        pub(super) fn open(path: &Path) -> io::Result<Self> {
            // Refuse UNC and device namespace paths from the local picker.
            if !matches!(path.components().next(), Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
            {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            let mut parents = Vec::new();
            for parent in path.ancestors().collect::<Vec<_>>().into_iter().rev() {
                parents.push(open(parent, true)?);
            }
            Ok(Self {
                path: path.to_owned(),
                _parents: parents,
            })
        }

        pub(super) fn child(&self, name: &str) -> io::Result<File> {
            open(&self.path.join(name), false)
        }
    }
}

#[cfg(not(any(unix, windows)))]
mod platform {
    use super::{File, Path, io};
    pub(super) struct Root;
    impl Root {
        pub(super) fn open(_: &Path) -> io::Result<Self> {
            Err(io::ErrorKind::Unsupported.into())
        }
        pub(super) fn child(&self, _: &str) -> io::Result<File> {
            Err(io::ErrorKind::Unsupported.into())
        }
    }
}

#[cfg(all(test, any(unix, windows)))]
#[test]
fn local_workspace_accepts_intel_asset_names_but_rejects_paths() {
    let root = tempfile::tempdir().unwrap();
    let dir = Directory::select(root.path()).unwrap();
    let name = "sample-editor-1.0.0-workspace-macos-x86_64.zip";
    std::fs::write(root.path().join(name), b"fixture").unwrap();
    assert_eq!(dir.read_file(name, 7).unwrap(), b"fixture");
    assert!(dir.open(name, 6).is_err());
    for invalid in [
        "../x86_64.zip",
        "sub/x86_64.zip",
        r"sub\x86_64.zip",
        ".hidden_zip",
        "a:b",
    ] {
        assert_eq!(
            dir.open(invalid, 7).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
    }
}
