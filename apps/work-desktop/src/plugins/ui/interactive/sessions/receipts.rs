//! One serialized request loop owns these receipts for one panel navigation.
//! Keyed receipts never roll over into executable requests in that scope.
use crate::data::plugin_sessions::tools::Call;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{cell::OnceCell, collections::VecDeque, rc::Rc};

const KEYED: usize = 128;
const RECENT: usize = 32;

#[derive(Default)]
pub(super) struct Receipts(VecDeque<Receipt>);
struct Receipt {
    handle: String,
    id: String,
    generation: String,
    key: Option<Key>,
    result: Rc<OnceCell<Value>>,
}

pub(super) struct Key {
    request: String,
    digest: [u8; 32],
}
impl Key {
    pub fn for_call(call: &Call) -> Option<Self> {
        let request = call.request_id.clone()?;
        let mut args = json!(call.arguments);
        args.sort_all_objects();
        let payload = json!([
            call.handle,
            call.name,
            call.generation,
            call.schema_id,
            args
        ]);
        Some(Self {
            request,
            digest: Sha256::digest(payload.to_string()).into(),
        })
    }
}

impl Receipts {
    pub fn check(&self, key: &Key) -> Result<Option<String>, String> {
        let mut count = 0;
        for receipt in &self.0 {
            let Some(previous) = &receipt.key else {
                continue;
            };
            count += 1;
            if previous.request == key.request {
                return if previous.digest == key.digest {
                    Ok(Some(receipt.id.clone()))
                } else {
                    Err("请求 ID 已用于不同的工具、会话或参数。".into())
                };
            }
        }
        if count >= KEYED {
            return Err("面板请求 ID 已达上限，请核对结果后重新关联会话。".into());
        }
        Ok(None)
    }

    pub fn record(
        &mut self,
        handle: String,
        id: String,
        generation: String,
        key: Option<Key>,
    ) -> Rc<OnceCell<Value>> {
        if key.is_none()
            && self.0.iter().filter(|r| r.key.is_none()).count() >= RECENT
            && let Some(index) = self
                .0
                .iter()
                .position(|r| r.key.is_none() && Rc::strong_count(&r.result) == 1)
        {
            self.0.remove(index);
        }
        let result = Rc::new(OnceCell::new());
        self.0.push_back(Receipt {
            handle,
            id,
            generation,
            key,
            result: result.clone(),
        });
        result
    }

    fn find(
        &self,
        handle: &str,
        by_call: Option<&str>,
        by_request: Option<&str>,
    ) -> Option<&Receipt> {
        self.0.iter().find(|r| {
            r.handle == handle
                && match (by_call, by_request) {
                    (Some(id), None) => r.id == id,
                    (None, Some(id)) => r.key.as_ref().is_some_and(|k| k.request == id),
                    _ => false,
                }
        })
    }

    pub fn recovery(
        &self,
        handle: &str,
        by_call: Option<&str>,
        by_request: Option<&str>,
    ) -> Option<(String, String)> {
        let item = self.find(handle, by_call, by_request)?;
        (Rc::strong_count(&item.result) == 1 && item.result.get().is_none())
            .then(|| (item.id.clone(), item.generation.clone()))
    }

    pub fn restore(&self, handle: &str, value: Value) {
        if let Some(item) = value["callId"]
            .as_str()
            .and_then(|id| self.find(handle, Some(id), None))
        {
            let _ = item.result.set(value);
        }
    }

    pub fn status(&self, handle: &str, by_call: Option<&str>, by_request: Option<&str>) -> Value {
        let Some(receipt) = self.find(handle, by_call, by_request) else {
            return json!({"state":"notFound"});
        };
        let Some(value) = receipt.result.get() else {
            if Rc::strong_count(&receipt.result) == 1 {
                return json!({"callId":receipt.id,"state":"unknown","result":{"callId":receipt.id,"unknown":true}});
            }
            return json!({"callId":receipt.id,"state":"pending"});
        };
        let state = if value["unknown"] == true {
            "unknown"
        } else if value["cancelled"] == true {
            "cancelled"
        } else if value["isError"] == true {
            "failed"
        } else {
            "completed"
        };
        json!({"callId":receipt.id,"state":state,"result":value})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn sample() -> Call {
        let mut call: Call = serde_json::from_value(json!({
            "handle":"h", "requestId":Uuid::new_v4(), "schemaId":"a".repeat(64),
            "generation":Uuid::new_v4(), "arguments":{"a":1,"b":true}
        }))
        .unwrap();
        call.name = "read".into();
        call
    }

    #[test]
    fn retries_share_a_receipt_and_never_cross_mount_or_handle() {
        let mut calls = Receipts::default();
        let mut call = sample();
        let key = Key::for_call(&call).unwrap();
        assert_eq!(calls.check(&key).unwrap(), None);
        let result = calls.record("h".into(), "call".into(), "g".into(), Some(key));
        let request = call.request_id.clone().unwrap();
        assert_eq!(calls.status("h", None, Some(&request))["state"], "pending");
        result
            .set(json!({"callId":"call","isError":false,"text":"receipt"}))
            .unwrap();
        call.arguments = json!({"b":true,"a":1}).as_object().unwrap().clone();
        assert_eq!(
            calls
                .check(&Key::for_call(&call).unwrap())
                .unwrap()
                .as_deref(),
            Some("call")
        );
        assert_eq!(
            calls.status("h", Some("call"), None)["result"]["text"],
            "receipt"
        );
        assert_eq!(
            calls.status("h", None, Some(&request))["state"],
            "completed"
        );
        assert_eq!(
            calls.status("other", None, Some(&request))["state"],
            "notFound"
        );
        assert_eq!(
            Receipts::default().status("h", Some("call"), None)["state"],
            "notFound"
        );
        call.name = "write".into();
        assert!(calls.check(&Key::for_call(&call).unwrap()).is_err());
        call.name = "read".into();
        call.arguments.insert("a".into(), json!(2));
        assert!(calls.check(&Key::for_call(&call).unwrap()).is_err());
    }

    #[test]
    fn bounded_retention_never_reexecutes_an_unknown_key() {
        let mut calls = Receipts::default();
        let original = sample();
        drop(calls.record(
            "h".into(),
            "original".into(),
            "g".into(),
            Key::for_call(&original),
        ));
        for i in 1..KEYED {
            drop(calls.record(
                "h".into(),
                i.to_string(),
                "g".into(),
                Key::for_call(&sample()),
            ));
        }
        for i in 0..RECENT * 2 {
            drop(calls.record("h".into(), format!("legacy{i}"), "g".into(), None));
        }
        assert_eq!(calls.0.len(), KEYED + RECENT);
        assert_eq!(
            calls.status("h", Some("original"), None)["state"],
            "unknown"
        );
        assert_eq!(
            calls
                .check(&Key::for_call(&original).unwrap())
                .unwrap()
                .as_deref(),
            Some("original")
        );
        assert!(calls.recovery("other", Some("original"), None).is_none());
        assert_eq!(
            calls.recovery("h", None, original.request_id.as_deref()),
            Some(("original".into(), "g".into()))
        );
        calls.restore(
            "h",
            json!({"callId":"original","isError":true,"text":"error"}),
        );
        assert_eq!(calls.status("h", Some("original"), None)["state"], "failed");
        assert!(calls.recovery("h", Some("original"), None).is_none());
        assert!(calls.check(&Key::for_call(&sample()).unwrap()).is_err());
    }
}
