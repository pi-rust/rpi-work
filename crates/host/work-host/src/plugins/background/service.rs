//! Service wire types are small, bounded and checked before dispatch and delivery.
use serde::{Deserialize, Serialize, Serializer};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    #[default]
    Json,
    Null,
    Number,
    Boolean,
    String,
    Array,
    Object,
}
impl Kind {
    fn accepts(self, value: &Value) -> bool {
        match self {
            Self::Json => true,
            Self::Null => value.is_null(),
            Self::Number => value.is_number(),
            Self::Boolean => value.is_boolean(),
            Self::String => value.is_string(),
            Self::Array => value.is_array(),
            Self::Object => value.is_object(),
        }
    }
}

#[derive(Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Signature {
    input: Kind,
    fields: Option<BTreeMap<String, Kind>>,
    output: Kind,
}

#[derive(Clone)]
pub(super) struct Service {
    version: String,
    signature: Signature,
}

// Discovery and status expose only service names and versions.
impl Serialize for Service {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.version)
    }
}

impl Service {
    pub fn parse(request: &Value) -> Result<Self, String> {
        let version = request["version"]
            .as_str()
            .filter(|s| s.len() <= 64 && semver::Version::parse(s).is_ok())
            .ok_or("Invalid service version")?;
        let signature: Signature = serde_json::from_value(request["signature"].clone())
            .map_err(|_| "Invalid service signature")?;
        if let Some(fields) = &signature.fields
            && (!matches!(signature.input, Kind::Object)
                || fields.len() > 32
                || fields.keys().any(|key| key.is_empty() || key.len() > 64))
        {
            return Err("Expected up to 32 object fields".into());
        }
        Ok(Self {
            version: version.into(),
            signature,
        })
    }
    pub fn check(&self, version: &str, input: &Value) -> Result<(), String> {
        if self.version != version {
            return Err("Service or version unavailable".into());
        }
        if !self.signature.input.accepts(input)
            || self.signature.fields.as_ref().is_some_and(|fields| {
                input.as_object().is_none_or(|args| {
                    args.len() != fields.len()
                        || fields
                            .iter()
                            .any(|(name, kind)| args.get(name).is_none_or(|v| !kind.accepts(v)))
                })
            })
        {
            return Err("Service input rejected".into());
        }
        Ok(())
    }
    pub fn deliver(&self, value: Value) -> Result<Value, String> {
        if !self.signature.output.accepts(&value) {
            return Err("Service output rejected".into());
        }
        Ok(value)
    }
}
