//! Native rpi understands `!command` in both key fields. Only a fixed reader
//! and a random account go into the reference. None of the form values are
//! part of a command. The node itself never evaluates config as shell code.
use super::{Digest, LocalError, Path, Sha256, Snapshot, Store, WorkspaceError, storage};
use keyring::Entry;
use std::io::{IsTerminal, Write};

const SERVICE: &str = "workrpi.provider.v1";
// A 128-bit random account plus a 128-bit scope tag, both encoded as hex.
const NONCE_LEN: usize = 16;
const NONCE_HEX: usize = NONCE_LEN * 2;
const ACCOUNT_HEX: usize = NONCE_HEX * 2;
const READER: &str = "--work-provider-credential";

fn prefix() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    let path = exe.to_str()?;
    if !exe.is_absolute() || path.chars().any(char::is_control) {
        return None;
    }
    #[cfg(unix)]
    let quoted = format!("'{}'", path.replace('\'', "'\\''"));
    #[cfg(windows)]
    let quoted = {
        // cmd /C expands percent and delayed variables even inside quotes.
        if path.contains(['%', '!', '"', '&', '|', '^', '<', '>']) {
            return None;
        }
        format!("\"{path}\"")
    };
    Some(format!("!{quoted} {READER} "))
}

fn account(raw: &str) -> Option<&str> {
    let value = raw.strip_prefix(&prefix()?)?;
    (value.len() == ACCOUNT_HEX && value.bytes().all(|c| c.is_ascii_hexdigit())).then_some(value)
}

fn entry(raw: &str) -> Option<Entry> {
    Entry::new(SERVICE, account(raw)?).ok()
}

pub(super) fn resolve(raw: &str) -> Option<String> {
    String::from_utf8(entry(raw)?.get_secret().ok()?)
        .ok()
        .filter(|v| !v.is_empty())
}

fn scoped(root: &Path, id: &str, slot: &str, nonce: &str) -> String {
    let mut digest = Sha256::new();
    digest.update(root.as_os_str().as_encoded_bytes());
    digest.update([0]);
    digest.update(id);
    digest.update([0]);
    digest.update(slot);
    digest.update(nonce);
    format!("{nonce}{:x}", digest.finalize())[..ACCOUNT_HEX].to_owned()
}

pub(super) fn belongs(root: &Path, id: &str, slot: &str, raw: &str) -> bool {
    account(raw).is_some_and(|name| scoped(root, id, slot, &name[..NONCE_HEX]) == name)
}

/// Dispatch the private native credential reader before starting a UI or a
/// node. The account must still be selected by this agent home's configuration.
/// A terminal, stale reference or missing key produces no credential output.
#[must_use]
pub fn native_credential_reader() -> Option<bool> {
    let mut args = std::env::args_os().skip(1);
    if args.next()?.to_str()? != READER {
        return None;
    }
    Some(
        (|| {
            let name = args.next()?.into_string().ok()?;
            if args.next().is_some() || std::io::stdout().is_terminal() {
                return None;
            }
            let raw = format!("{}{name}", prefix()?);
            account(&raw)?;
            let store = Store::new().ok()?;
            let root = store.root().ok()?;
            let snapshot = super::snapshot(&store).ok()?;
            if !active(root, &snapshot, &raw) {
                return None;
            }
            let value = resolve(&raw)?;
            std::io::stdout().lock().write_all(value.as_bytes()).ok()
        })()
        .is_some(),
    )
}

pub(super) fn active(root: &Path, snapshot: &Snapshot, raw: &str) -> bool {
    if account(raw).is_none() {
        return false;
    }
    [
        (&snapshot.models["providers"], "apiKey"),
        (&snapshot.auth, "key"),
    ]
    .into_iter()
    .any(|(items, slot)| {
        items.as_object().is_some_and(|items| {
            items
                .iter()
                .any(|(id, item)| item[slot] == raw && belongs(root, id, slot, raw))
        })
    })
}

pub(super) fn prepare(
    root: &Path,
    id: &str,
    slot: &str,
    key: &str,
) -> Result<String, WorkspaceError> {
    let reader = prefix().ok_or(LocalError::Unsupported(
        "native credential reader unavailable".into(),
    ))?;
    let mut bytes = [0; NONCE_LEN];
    getrandom::fill(&mut bytes).map_err(|_| storage())?;
    let nonce = format!("{:032x}", u128::from_le_bytes(bytes));
    let raw = format!("{reader}{}", scoped(root, id, slot, &nonce));
    let record = entry(&raw).ok_or_else(storage)?;
    record.set_secret(key.as_bytes()).map_err(|_| storage())?;
    if resolve(&raw).as_deref() != Some(key) {
        let _ = record.delete_credential();
        return Err(storage());
    }
    Ok(raw)
}

pub(super) fn remove(root: &Path, id: &str, slot: &str, raw: &str) -> Result<(), WorkspaceError> {
    if belongs(root, id, slot, raw) {
        match entry(raw).ok_or_else(storage)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => (),
            Err(_) => return Err(storage()),
        }
    }
    Ok(())
}
