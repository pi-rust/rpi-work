//! Configuration is separate from arbitrary plugin state. Secret fields only describe endpoints.
use super::{Op, Store};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use work_plugin_api::Setting;

type Schema = BTreeMap<String, Setting>;

pub(super) fn run(store: &Store, schema: &Schema, op: Op) -> Result<Value, String> {
    if matches!(op, Op::Schema {}) {
        return Ok(json!({"fields":schema}));
    }
    let write = !matches!(op, Op::ReadConfig {});
    store.transact(write, |state| {
        match op {
            Op::ReadConfig {} => {
                let mut values = BTreeMap::new();
                for (name, field) in schema {
                    let value = state
                        .config
                        .get(name)
                        .filter(|v| field.accepts(v))
                        .cloned()
                        .unwrap_or_else(|| field.initial());
                    values.insert(name, value);
                }
                return Ok(json!({"values":values,"revision":state.config_revision}));
            }
            Op::ChangeConfig { revision, values } => {
                if state.config_revision != revision {
                    return Err("设置已变化，请重新读取。".into());
                }
                if values.is_empty()
                    || values.iter().any(|(name, value)| {
                        schema.get(name).is_none_or(|field| !field.accepts(value))
                    })
                {
                    return Err("包含未声明、敏感或无效的设置。".into());
                }
                state.config.extend(values);
            }
            Op::ResetConfig { revision } => {
                if state.config_revision != revision {
                    return Err("设置已变化，请重新读取。".into());
                }
                state.config.clear();
            }
            _ => return Err("无效配置操作。".into()),
        }
        state.config_revision = state
            .config_revision
            .checked_add(1)
            .ok_or("配置版本已耗尽。")?;
        Ok(json!({"revision":state.config_revision}))
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn configuration_is_validated_before_commit_and_secrets_never_enter_state() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store::open(temp.path(), "a", "project", "root").unwrap();
        let schema=serde_json::from_value(json!({"count":{"type":"integer","label":"Count","min":1,"max":8,"default":3},"token":{"type":"secret","label":"Token","url":"https://example.org/ping","alias":"key"}})).unwrap();
        let call = |name: &str, args| {
            run(
                &store,
                &schema,
                Op::parse(&format!("desktop.config.{name}"), args).unwrap(),
            )
        };
        assert_eq!(call("get", json!({})).unwrap()["values"]["count"], 3);
        assert!(
            call(
                "set",
                json!({"revision":0,"values":{"count":1,"token":"raw"}})
            )
            .is_err()
        );
        assert!(call("set", json!({"revision":0,"values":{"count":9}})).is_err());
        assert_eq!(
            call("set", json!({"revision":0,"values":{"count":2}})).unwrap()["revision"],
            1
        );
        assert!(call("reset", json!({"revision":0})).is_err());
        assert_eq!(call("get", json!({})).unwrap()["values"]["count"], 2);
        call("reset", json!({"revision":1})).unwrap();
        assert_eq!(call("get", json!({})).unwrap()["values"]["count"], 3);
    }
}
