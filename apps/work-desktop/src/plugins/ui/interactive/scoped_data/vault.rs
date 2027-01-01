//! Desktop-only vault adapter. Keys never cross the panel or node transport.
use base64::{Engine as _, engine::general_purpose::STANDARD};
use ring::{
    aead,
    rand::{SecureRandom as _, SystemRandom},
};
use serde_json::Value;
use work_host::plugins::VaultCipher;
use zeroize::Zeroizing;

const SERVICE: &str = "com.pirust.workrpi.plugin-vault.v1";

pub(super) struct NativeVault(keyring::Entry);
impl NativeVault {
    pub(super) fn new(account: &str) -> Option<Self> {
        keyring::Entry::new(SERVICE, account).ok().map(Self)
    }
    fn key(&self, create: bool) -> Option<aead::LessSafeKey> {
        let secret = match self.0.get_secret() {
            Ok(bytes) => Zeroizing::new(bytes),
            Err(keyring::Error::NoEntry) if create => {
                let mut bytes = Zeroizing::new(vec![0; aead::AES_256_GCM.key_len()]);
                SystemRandom::new().fill(&mut bytes).ok()?;
                self.0.set_secret(&bytes).ok()?;
                let check = Zeroizing::new(self.0.get_secret().ok()?);
                if bytes != check {
                    return None;
                }
                bytes
            }
            _ => return None,
        };
        Some(aead::LessSafeKey::new(
            aead::UnboundKey::new(&aead::AES_256_GCM, &secret).ok()?,
        ))
    }
}

pub(in crate::shell::desktop_plugins::ui) struct DesktopCipher;
impl VaultCipher for DesktopCipher {
    fn seal(
        &self,
        account: &str,
        binding: &str,
        version: u64,
        value: &Value,
        create: bool,
    ) -> Option<String> {
        NativeVault::new(account)?.encrypt(binding, version, value, create)
    }
    fn open(&self, account: &str, binding: &str, version: u64, ciphertext: &str) -> Option<Value> {
        NativeVault::new(account)?.decrypt(binding, version, ciphertext)
    }
}

fn aad(binding: &str, version: u64) -> aead::Aad<Vec<u8>> {
    aead::Aad::from(format!("{SERVICE}/{binding}/{version}").into_bytes())
}

impl NativeVault {
    fn encrypt(&self, binding: &str, version: u64, value: &Value, create: bool) -> Option<String> {
        let key = self.key(create)?;
        let mut bytes = Zeroizing::new(serde_json::to_vec(value).ok()?);
        let mut nonce = [0; aead::NONCE_LEN];
        SystemRandom::new().fill(&mut nonce).ok()?;
        key.seal_in_place_append_tag(
            aead::Nonce::assume_unique_for_key(nonce),
            aad(binding, version),
            &mut *bytes,
        )
        .ok()?;
        let mut record = nonce.to_vec();
        record.extend_from_slice(&bytes);
        Some(STANDARD.encode(record))
    }
    fn decrypt(&self, binding: &str, version: u64, text: &str) -> Option<Value> {
        let mut bytes = Zeroizing::new(STANDARD.decode(text).ok()?);
        if bytes.len() <= aead::NONCE_LEN + aead::AES_256_GCM.tag_len() {
            return None;
        }
        let (nonce, ciphertext) = bytes.split_at_mut(aead::NONCE_LEN);
        let plaintext = self
            .key(false)?
            .open_in_place(
                aead::Nonce::try_assume_unique_for_key(nonce).ok()?,
                aad(binding, version),
                ciphertext,
            )
            .ok()?;
        serde_json::from_slice(plaintext).ok()
    }
}

#[cfg(all(test, any(feature = "ui-tests", target_os = "macos")))]
pub(in crate::shell::desktop_plugins::ui) fn mock_cipher() -> impl VaultCipher {
    struct Local(NativeVault);
    impl VaultCipher for Local {
        fn seal(
            &self,
            _: &str,
            binding: &str,
            version: u64,
            value: &Value,
            create: bool,
        ) -> Option<String> {
            self.0.encrypt(binding, version, value, create)
        }
        fn open(&self, _: &str, binding: &str, version: u64, encrypted: &str) -> Option<Value> {
            self.0.decrypt(binding, version, encrypted)
        }
    }
    Local(NativeVault(keyring::Entry::new_with_credential(Box::<
        keyring::mock::MockCredential,
    >::default(
    ))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn mock() -> NativeVault {
        NativeVault(keyring::Entry::new_with_credential(Box::<
            keyring::mock::MockCredential,
        >::default()))
    }
    #[test]
    fn sealed_records_require_the_key_binding_version_and_intact_bytes() {
        let vault = mock();
        let data = json!({"fixture":"local memo"});
        assert!(vault.encrypt("scope", 1, &data, false).is_none());
        let text = vault.encrypt("scope", 1, &data, true).unwrap();
        assert_ne!(vault.encrypt("scope", 1, &data, false).unwrap(), text);
        assert_eq!(vault.decrypt("scope", 1, &text), Some(data.clone()));
        assert!(vault.decrypt("another", 1, &text).is_none());
        assert!(vault.decrypt("scope", 2, &text).is_none());
        let mut raw = STANDARD.decode(&text).unwrap();
        assert!(!String::from_utf8_lossy(&raw).contains("local memo"));
        *raw.last_mut().unwrap() ^= 1;
        assert!(vault.decrypt("scope", 1, &STANDARD.encode(&raw)).is_none());
        assert!(vault.decrypt("scope", 1, "bad").is_none());
        vault.0.delete_credential().unwrap();
        assert!(vault.decrypt("scope", 1, &text).is_none());
        assert!(vault.encrypt("scope", 2, &data, false).is_none());
        assert!(matches!(vault.0.get_secret(), Err(keyring::Error::NoEntry)));
    }
}

#[cfg(all(test, feature = "ui-tests"))]
#[test]
#[ignore = "run via tests/e2e/vault-notes.py in an isolated registry with mock keyring"]
fn live_vault_registration() {
    use serde_json::json;
    use std::{fs, path::PathBuf};
    use work_host::plugins::{DataScope, Store};
    let root = PathBuf::from(std::env::var_os("WORK_VAULT_FIXTURE").unwrap());
    let config = root.join("config");
    assert_eq!(std::env::current_dir().unwrap(), root);
    assert_eq!(std::env::var_os("RPI_WORK_CONFIG_DIR").unwrap(), config);
    let registry = Store::load().unwrap();
    assert_eq!(registry.records().len(), 1);
    let record = &registry.records()[0];
    assert_eq!(record.manifest.id, "example.vault-notes");
    let limited = Store::limit_panel_grants(record, registry.revision).unwrap();
    assert!(
        Store::load().unwrap().records()[0]
            .inspector_grants
            .is_empty()
    );
    assert!(
        Store::admit_inspector_call(
            registry.revision,
            &record.manifest.id,
            &record.sha256,
            "desktop.vault.get"
        )
        .is_err()
    );
    let registry = limited.desktop_snapshot();
    let record = &registry.records()[0];
    assert!(registry.has_temporary_grants(record));
    assert_eq!(record.inspector_grants.len(), 3);
    let vault = mock_cipher();
    let call = |action, body| {
        Store::admit_inspector_call(
            registry.revision,
            &record.manifest.id,
            &record.sha256,
            action,
        )
        .and_then(|lease| lease.vault_data(DataScope::Project("project".into()), body, &vault))
    };
    let save = "desktop.vault.set";
    let read = "desktop.vault.get";
    let clear = "desktop.vault.clear";
    let note = "offline example text";
    let input = json!({"expectedVersion":0,"value":{"note":note}});
    assert_eq!(call(save, input.clone()).unwrap()["version"], 1);
    let db = config.join("plugin-data-v1").join(format!(
        "{}.sqlite",
        work_plugin_api::Archive::digest(record.manifest.id.as_bytes())
    ));
    assert!(!String::from_utf8_lossy(&fs::read(db).unwrap()).contains(note));
    assert_eq!(call(read, json!({})).unwrap()["value"]["note"], note);
    assert!(call(save, input).is_err());
    assert!(call(clear, json!({"expectedVersion":0})).is_err());
    assert_eq!(
        call(clear, json!({"expectedVersion":1})).unwrap()["version"],
        2
    );
    assert_eq!(
        call(read, json!({})).unwrap(),
        json!({"version":2,"found":false,"value":null})
    );
    Store::revoke_inspector_grants(record).unwrap();
    assert!(call(read, json!({})).is_err());
    assert!(call(save, json!({"expectedVersion":2,"value":{}})).is_err());
}
