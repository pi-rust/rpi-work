//! Process-local vault for offline tests. Entries survive a fresh lookup by name.
use keyring::credential::{CredentialApi, CredentialBuilderApi};
use std::{
    any::Any,
    collections::HashMap,
    sync::{LazyLock, Mutex},
};
thread_local! {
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
        Ok(())
    }
    fn get_secret(&self) -> keyring::Result<Vec<u8>> {
        RECORDS
            .lock()
            .unwrap()
            .get(&self.0)
            .cloned()
            .ok_or(keyring::Error::NoEntry)
    }
    fn delete_credential(&self) -> keyring::Result<()> {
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
