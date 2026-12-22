//! Release an advisory lock even if a concurrent child launch briefly duplicates
//! the descriptor. Waiting for the final descriptor to close can keep it locked.
use std::fs::File;

pub(crate) struct FileLock(File);
impl FileLock {
    #[cfg(unix)]
    pub(crate) fn blocking(file: File) -> std::io::Result<Self> {
        file.lock()?;
        Ok(Self(file))
    }
    pub(crate) fn shared(file: File) -> Result<Self, std::fs::TryLockError> {
        file.try_lock_shared()?;
        Ok(Self(file))
    }
    pub(crate) fn acquire(file: File) -> Result<Self, std::fs::TryLockError> {
        file.try_lock()?;
        Ok(Self(file))
    }
}
impl Drop for FileLock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    #[test]
    fn shared_locks_release_individually_even_with_inherited_descriptors() {
        let tmp = tempfile::NamedTempFile::new().unwrap();
        let file = tmp.reopen().unwrap();
        let _duplicate = file.try_clone().unwrap();
        let first = FileLock::shared(file).unwrap();
        let second = FileLock::shared(tmp.reopen().unwrap()).unwrap();
        drop(first);
        assert!(FileLock::acquire(tmp.reopen().unwrap()).is_err());
        drop(second);
        assert!(FileLock::acquire(tmp.reopen().unwrap()).is_ok());
    }
    #[test]
    fn duplicate_descriptor_does_not_extend_the_lease() {
        let tmp = tempfile::NamedTempFile::new().unwrap();
        let first = tmp.reopen().unwrap();
        let _duplicate = first.try_clone().unwrap();
        let owner = FileLock::blocking(first).unwrap();
        assert!(FileLock::acquire(tmp.reopen().unwrap()).is_err());
        drop(owner);
        assert!(FileLock::acquire(tmp.reopen().unwrap()).is_ok());
    }
}
