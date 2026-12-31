//! Process-local vault for offline tests. Entries survive a fresh lookup by name.
use keyring::credential::{CredentialApi, CredentialBuilderApi};
use std::{
    any::Any,
    collections::HashMap,
    sync::{LazyLock, Mutex},
};
thread_local! {
    pub static READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub static FAIL_DELETE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    pub static IGNORE_DELETE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    pub static FAIL_AFTER_SET: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    pub static LOCKED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
struct Builder;
struct Record(String);
static RECORDS: LazyLock<Mutex<HashMap<String, Vec<u8>>>> = LazyLock::new(Mutex::default);
impl CredentialBuilderApi for Builder {
    fn build(
        &self,
        _: Option<&str>,
        service: &str,
        user: &str,
    ) -> keyring::Result<Box<keyring::Credential>> {
        if LOCKED.get() {
            return Err(keyring::Error::NoEntry);
        }
        Ok(Box::new(Record(format!("{service}/{user}"))))
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}
impl CredentialApi for Record {
    fn set_secret(&self, value: &[u8]) -> keyring::Result<()> {
        RECORDS
            .lock()
            .unwrap()
            .insert(self.0.clone(), value.to_vec());
        if FAIL_AFTER_SET.get() {
            return Err(keyring::Error::Invalid("fixture".into(), "write".into()));
        }
        Ok(())
    }
    fn get_secret(&self) -> keyring::Result<Vec<u8>> {
        READS.set(READS.get() + 1);
        RECORDS
            .lock()
            .unwrap()
            .get(&self.0)
            .cloned()
            .ok_or(keyring::Error::NoEntry)
    }
    fn delete_credential(&self) -> keyring::Result<()> {
        if FAIL_DELETE.get() {
            return Err(keyring::Error::Invalid("fixture".into(), "delete".into()));
        }
        if IGNORE_DELETE.get() {
            return Ok(());
        }
        RECORDS
            .lock()
            .unwrap()
            .remove(&self.0)
            .map(|_| ())
            .ok_or(keyring::Error::NoEntry)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}
pub fn install() {
    keyring::set_default_credential_builder(Box::new(Builder));
}
