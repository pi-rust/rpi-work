//! Native rpi understands `!command` in both key fields. Only a fixed reader
//! and a random account go into the reference. None of the form values are
//! part of a command. The node itself never evaluates config as shell code.
use super::{
    Digest, LocalError, Path, Sha256, Snapshot, Store, WorkspaceError, id_ok, read,
    snapshot_at_revision, storage, write_document,
};
use keyring::Entry;
use std::io::{IsTerminal, Write};

const SERVICE: &str = "workrpi.provider.v1";
// A 128-bit random account plus a 128-bit scope tag, both encoded as hex.
const NONCE_LEN: usize = 16;
const NONCE_HEX: usize = NONCE_LEN * 2;
const ACCOUNT_HEX: usize = NONCE_HEX * 2;
const READER: &str = "--work-provider-credential";

fn prefix() -> Option<String> {
    reader_prefix(&std::env::current_exe().ok()?)
}

fn reader_prefix(exe: &Path) -> Option<String> {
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

// Cleanup may run from a different installation than the writer. Only parse
// the quoted absolute path and fixed flag. Never run the stored command or use
// this looser match for reads. The caller must still check the account scope.
fn cleanup_account(raw: &str) -> Option<&str> {
    let (command, name) = raw.rsplit_once(' ')?;
    let quoted = command
        .strip_prefix('!')?
        .strip_suffix(READER)?
        .strip_suffix(' ')?;
    #[cfg(unix)]
    let path = quoted
        .strip_prefix('\'')?
        .strip_suffix('\'')?
        .replace("'\\''", "'");
    #[cfg(windows)]
    let path = quoted.strip_prefix('"')?.strip_suffix('"')?;
    let path = Path::new(&path);
    (reader_prefix(path)?.as_str() == raw.strip_suffix(name)?).then_some(name)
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

fn owns_account(root: &Path, id: &str, slot: &str, name: &str) -> bool {
    name.len() == ACCOUNT_HEX
        && name.bytes().all(|c| c.is_ascii_hexdigit())
        && scoped(root, id, slot, &name[..NONCE_HEX]) == name
}

pub(super) fn belongs(root: &Path, id: &str, slot: &str, raw: &str) -> bool {
    account(raw).is_some_and(|name| owns_account(root, id, slot, name))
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
            // Unlocking the vault can outlive the authorization we just checked.
            if !active(root, &super::snapshot(&store).ok()?, &raw) {
                return None;
            }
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

// The provider file lock covers begin, publication (including native login),
// and recovery. A later authorized write to the same slot can resume after a
// crash on either side of rename. No config backup or secret enters the journal.
pub(super) struct Change<'a> {
    id: &'a str,
    slot: &'static str,
}

impl<'a> Change<'a> {
    pub(super) fn stored(id: &'a str) -> Self {
        Self { id, slot: "key" }
    }

    pub(super) fn config(id: &'a str) -> Self {
        Self { id, slot: "apiKey" }
    }

    fn selected<'s>(&self, state: &'s Snapshot) -> Option<&'s str> {
        let item = if self.slot == "key" {
            &state.auth[self.id]
        } else {
            &state.models["providers"][self.id]
        };
        item[self.slot].as_str()
    }

    fn journal(&self) -> String {
        // Hash the case-sensitive identity even on case-insensitive filesystems.
        let digest = Sha256::digest(self.id.as_bytes());
        format!(".rpi-work-provider-{}-{digest:x}.pending", self.slot)
    }

    pub(super) fn begin(&self, store: &Store, before: &Snapshot) -> Result<(), WorkspaceError> {
        self.stage(store, before, None)
    }

    fn stage(
        &self,
        store: &Store,
        before: &Snapshot,
        next: Option<&str>,
    ) -> Result<(), WorkspaceError> {
        self.recover(store, before)?;
        let root = &before.root;
        let prior = self
            .selected(before)
            .and_then(cleanup_account)
            .filter(|name| owns_account(root, self.id, self.slot, name));
        if let Some(name) = prior {
            // Keep the original config when the vault is already inaccessible.
            match record(name)?.get_secret() {
                Ok(_) | Err(keyring::Error::NoEntry) => (),
                Err(_) => return Err(storage()),
            }
        } else if next.is_none() {
            return Ok(());
        }
        let journal = self.journal();
        write_document(root, &journal, &serde_json::json!([prior, next]), || {
            snapshot_at_revision(store, &before.revision)?;
            if read(root, &journal)?.is_some() {
                return Err(storage());
            }
            Ok(())
        })
    }

    pub(super) fn prepare(
        &self,
        store: &Store,
        before: &Snapshot,
        key: &str,
    ) -> Result<String, WorkspaceError> {
        let reader = prefix().ok_or(LocalError::Unsupported(
            "native credential reader unavailable".into(),
        ))?;
        let mut bytes = [0; NONCE_LEN];
        getrandom::fill(&mut bytes).map_err(|_| storage())?;
        let nonce = format!("{:032x}", u128::from_le_bytes(bytes));
        let name = scoped(&before.root, self.id, self.slot, &nonce);
        let raw = format!("{reader}{name}");
        let new = record(&name)?;
        self.stage(store, before, Some(&name))?;
        if new.set_secret(key.as_bytes()).is_err() || resolve(&raw).as_deref() != Some(key) {
            self.recover(store, &super::snapshot(store)?)?;
            return Err(storage());
        }
        Ok(raw)
    }

    pub(super) fn recover(&self, store: &Store, current: &Snapshot) -> Result<(), WorkspaceError> {
        let root = store.root()?;
        if !id_ok(self.id) || root != current.root {
            return Err(storage());
        }
        let journal = self.journal();
        let Some(bytes) = read(root, &journal)? else {
            return Ok(());
        };
        let names: [Option<String>; 2] = serde_json::from_slice(&bytes).map_err(|_| storage())?;
        // Validate the complete, untrusted record before touching either entry.
        if names[0] == names[1]
            || names
                .iter()
                .flatten()
                .any(|name| !owns_account(root, self.id, self.slot, name))
        {
            return Err(storage());
        }
        for name in names.iter().flatten() {
            // Preserve a selected account even if the executable has moved.
            if self
                .selected(current)
                .and_then(|raw| raw.rsplit_once(' '))
                .is_some_and(|(command, selected)| {
                    command.starts_with('!') && command.ends_with(READER) && selected == name
                })
            {
                continue;
            }
            snapshot_at_revision(store, &current.revision)?;
            match record(name)?.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => (),
                Err(_) => return Err(storage()),
            }
            if !matches!(record(name)?.get_secret(), Err(keyring::Error::NoEntry)) {
                return Err(storage());
            }
        }
        snapshot_at_revision(store, &current.revision)?;
        if read(root, &journal)?.as_deref() != Some(&bytes) {
            return Err(storage());
        }
        std::fs::remove_file(root.join(journal)).map_err(|_| storage())
    }
}

fn record(name: &str) -> Result<Entry, WorkspaceError> {
    Entry::new(SERVICE, name).map_err(|_| storage())
}
