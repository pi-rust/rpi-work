//! One-shot requests between a supervised rpi session and its owning workbench.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};
use tempfile::TempDir;

pub const DIRECTORY: &str = "desktop-tools";
pub const ENV: &str = "RPI_WORK_DESKTOP_TOOLS_DIR";
pub const TIMEOUT: Duration = Duration::from_secs(20);
const MAX_BYTES: u64 = 256 * 1024;

#[derive(Serialize, Deserialize)]
pub struct Request {
    pub session: String,
    pub action: String,
    pub arguments: Value,
    expires: SystemTime,
}

impl Request {
    pub fn new(session: &str, action: &str, arguments: Value) -> Self {
        Self {
            session: session.into(),
            action: action.into(),
            arguments,
            expires: SystemTime::now() + TIMEOUT,
        }
    }
    pub fn expired(&self) -> bool {
        SystemTime::now() >= self.expires
    }
}
pub type Reply = Result<Value, String>;

pub fn prepare(root: &Path) -> io::Result<()> {
    let builder = fs::DirBuilder::new();
    #[cfg(unix)]
    let builder = {
        use std::os::unix::fs::DirBuilderExt;
        let mut builder = builder;
        builder.mode(0o700);
        builder
    };
    for dir in [root.to_owned(), root.join("inbox")] {
        match builder.create(dir) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
            result => result?,
        }
    }
    Ok(())
}

fn read<T: serde::de::DeserializeOwned>(path: &Path) -> io::Result<T> {
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(serde_json::from_slice(&bytes)?)
}
fn staged<T: Serialize>(dir: &Path, name: &str, target: &Path, value: &T) -> io::Result<()> {
    let bytes = serde_json::to_vec(value)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let tmp = dir.join(name);
    fs::write(&tmp, bytes)?;
    fs::rename(tmp, target)
}
pub struct Call {
    dir: TempDir,
    ticket: PathBuf,
}
impl Call {
    pub fn submit(root: &Path, request: &Request) -> io::Result<Self> {
        let dir = tempfile::Builder::new()
            .prefix("call-")
            .rand_bytes(20)
            .tempdir_in(root)?;
        let ticket = root.join("inbox").join(dir.path().file_name().unwrap());
        staged(dir.path(), "pending", &ticket, request)?;
        Ok(Self { dir, ticket })
    }
    pub fn reply(&self) -> io::Result<Option<Reply>> {
        match read(&self.dir.path().join("reply")) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            result => result.map(Some),
        }
    }
}
impl Drop for Call {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.ticket);
    }
}
/// Claim each published ticket once. Closing or cancelling a call removes its ticket.
pub fn serve(root: &Path, mut dispatch: impl FnMut(Request) -> Reply) -> io::Result<()> {
    for entry in fs::read_dir(root.join("inbox"))? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(id) = name.to_str().and_then(|s| s.strip_prefix("call-")) else {
            continue;
        };
        if id.len() != 20 || !id.bytes().all(|b| b.is_ascii_alphanumeric()) {
            continue;
        }
        let dir = root.join(&name);
        let claimed = dir.join("claimed");
        if fs::rename(entry.path(), &claimed).is_err() {
            continue;
        }
        let reply = match read::<Request>(&claimed) {
            Ok(request) if !request.expired() => dispatch(request),
            Ok(_) => Err("Desktop request expired".into()),
            Err(_) => Err("Invalid desktop request".into()),
        };
        if staged(&dir, "answer", &dir.join("reply"), &reply).is_err() && dir.exists() {
            let fallback: Reply = Err("Desktop result exceeded the response limit".into());
            let _ = staged(&dir, "answer", &dir.join("reply"), &fallback);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn requests_are_at_most_once_and_cancelled_or_expired_calls_do_not_run() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join(DIRECTORY);
        prepare(&root).unwrap();
        let req = Request::new("session", "state", Value::Null);
        let call = Call::submit(&root, &req).unwrap();
        drop(Call::submit(&root, &req).unwrap());
        let expired = Call::submit(
            &root,
            &Request {
                expires: SystemTime::UNIX_EPOCH,
                ..req
            },
        )
        .unwrap();
        assert!(call.reply().unwrap().is_none());
        let mut count = 0;
        serve(&root, |r| {
            count += 1;
            assert_eq!(r.session, "session");
            Ok(Value::Bool(true))
        })
        .unwrap();
        serve(&root, |_| panic!("replayed request")).unwrap();
        assert_eq!(count, 1);
        assert_eq!(call.reply().unwrap(), Some(Ok(Value::Bool(true))));
        assert!(expired.reply().unwrap().unwrap().is_err());
    }
}
