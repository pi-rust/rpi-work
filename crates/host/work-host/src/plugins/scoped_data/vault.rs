//! One versioned encrypted document per local plugin, archive and panel scope.
use super::{
    DataScope, INVALID, InspectorAdmission, MAX_ARGS, MAX_DEPTH, MAX_VERSION, Result, UNAVAILABLE,
    bounded, database, public_json,
};
use serde_json::Value;

/// Trusted native adapter. Never supply key material to a plugin or use a
/// plaintext fallback. Authenticate both the database binding and version.
pub trait VaultCipher {
    /// Encrypt a JSON document. A new system key may be created only on first use.
    fn seal(
        &self,
        account: &str,
        binding: &str,
        version: u64,
        value: &Value,
        create: bool,
    ) -> Option<String>;
    /// Verify and decrypt a previously stored document without creating a key.
    fn open(&self, account: &str, binding: &str, version: u64, ciphertext: &str) -> Option<Value>;
}

pub(super) const CATEGORY: &str = "vault-v1";

pub(super) enum Request {
    Read,
    Write(u64, Value),
    Clear(u64),
}

impl Request {
    pub(super) fn parse(action: &str, mut args: Value) -> Result<Self> {
        let obj = args.as_object_mut().ok_or(INVALID)?;
        if action == "desktop.vault.get" && obj.is_empty() {
            return Ok(Self::Read);
        }
        let version = obj
            .remove("expectedVersion")
            .and_then(|v| v.as_u64())
            .filter(|v| *v < MAX_VERSION)
            .ok_or(INVALID)?;
        match action {
            "desktop.vault.set" if obj.len() == 1 => {
                let value = obj.remove("value").filter(valid).ok_or(INVALID)?;
                Ok(Self::Write(version, value))
            }
            "desktop.vault.clear" if obj.is_empty() => Ok(Self::Clear(version)),
            _ => Err(INVALID),
        }
    }
}

pub(super) fn valid(value: &Value) -> bool {
    value.is_object()
        && bounded(value, MAX_DEPTH)
        && value.to_string().len() <= MAX_ARGS
        && public_json(value)
}

impl InspectorAdmission {
    /// Execute a confirmed local vault operation under the current registration
    /// lease. The native caller must verify panel scope again after confirmation.
    pub fn vault_data(
        self,
        scope: DataScope,
        args: Value,
        cipher: &dyn VaultCipher,
    ) -> std::result::Result<Value, String> {
        if !args.is_object() || !bounded(&args, MAX_DEPTH) || args.to_string().len() > MAX_ARGS {
            return Err(INVALID.into());
        }
        let request = Request::parse(&self.capability, args)?;
        self.encrypted_record(scope, CATEGORY, request, cipher)
    }

    /// Read, replace or discard a user-approved workspace recovery record. The
    /// host supplies the project identity and expected version, never the page.
    /// A missing expected version denotes a read. A version with no value clears.
    pub fn workspace_recovery(
        &self,
        identity: &str,
        expected: Option<u64>,
        value: Option<Value>,
        cipher: &dyn VaultCipher,
    ) -> std::result::Result<Value, String> {
        if self.capability != work_plugin_api::WORKSPACE_RECOVERY
            || !work_plugin_api::is_digest(identity)
        {
            return Err(INVALID.into());
        }
        let request = match (expected, value) {
            (None, None) => Request::Read,
            (Some(version), Some(value)) if version < MAX_VERSION && valid(&value) => {
                Request::Write(version, value)
            }
            (Some(version), None) if version < MAX_VERSION => Request::Clear(version),
            _ => return Err(INVALID.into()),
        };
        self.encrypted_record(
            DataScope::Project(identity.to_owned()),
            "workspace-recovery-v1",
            request,
            cipher,
        )
    }
    fn encrypted_record(
        &self,
        scope: DataScope,
        category: &str,
        request: Request,
        cipher: &dyn VaultCipher,
    ) -> std::result::Result<Value, String> {
        let store = super::Store::admitted_snapshot(&self.directory).map_err(|_| UNAVAILABLE)?;
        let record = store
            .records()
            .iter()
            .find(|r| {
                r.enabled
                    && r.manifest.id == self.plugin
                    && r.inspector_grants.contains(&self.capability)
            })
            .ok_or(UNAVAILABLE)?;
        let root = database::root(&self.directory)?;
        let partition = super::partition(&root, record, scope, &Value::from(category))?;
        database::vault(&root, &partition, request, cipher).map_err(str::to_owned)
    }
}
