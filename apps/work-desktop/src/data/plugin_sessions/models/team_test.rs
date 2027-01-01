//! Dedicated CLI-installed archive, isolated owner node and a loopback SSE fixture.
use super::{Access, Reply};
use crate::data::{Node, plugin_sessions::Request};
use serde_json::{Value, json};
use work_host::plugins::Store;

#[test]
#[ignore = "run with tests/e2e/agent-team.py in its private registry"]
fn live_agent_team() {
    let root = std::env::current_dir().unwrap();
    assert_eq!(std::env::var_os("WORK_TEAM_FIXTURE").unwrap(), root);
    assert_eq!(
        std::env::var_os("RPI_CODING_AGENT_DIR").unwrap(),
        root.join("agent")
    );
    assert_eq!(
        std::env::var_os("RPI_WORK_CONFIG_DIR").unwrap(),
        root.join("config")
    );
    let registry = Store::load().unwrap();
    assert_eq!(registry.records().len(), 1);
    let record = &registry.records()[0];
    assert_eq!(record.manifest.id, "example.agent-team");
    let node = Node::share_test_node(&root);
    let (_alive, changed) = tokio::sync::watch::channel(());
    let project = node
        .runtime
        .block_on(
            node.client
                .create_project("team", root.join("project").to_str(), false),
        )
        .unwrap();
    let streams = std::cell::RefCell::new(std::collections::HashMap::new());
    let request = |name: &str, args: Value, approved: bool| -> Result<Reply, String> {
        let capability = format!("desktop.models.{name}");
        let scope = Access {
            revision: registry.revision,
            plugin: record.manifest.id.clone(),
            digest: record.sha256.clone(),
            root: project.path.clone(),
            project: project.id.clone(),
            capability: capability.clone(),
            worker: None,
            project_worker: None,
            changed: changed.clone(),
            limits: record.manifest.limits.clone(),
        };
        drop(scope.grant()?);
        let mut op = Request::parse(&capability, args)?;
        let Request::Model(model) = &mut op else {
            panic!()
        };
        let key = model.bind_stream(&streams.borrow(), "stale")?;
        assert_eq!(op.review(name).is_some(), name == "stream");
        let task = node.panel_session(
            project.id.clone(),
            project.path.clone(),
            scope.clone(),
            None,
            op,
            move || async move {
                if approved {
                    Ok(())
                } else {
                    Err("declined".to_owned())
                }
            },
        );
        let reply = node.runtime.block_on(task).unwrap()?;
        drop(scope.grant()?);
        if let Some(key) = key
            && let Reply::Value(value) = &reply
            && (value["done"] == true || value["cancelled"] == true)
        {
            streams.borrow_mut().remove(&key);
        }
        Ok(reply)
    };
    assert!(request("list", json!({}), false).is_err());
    let Reply::Value(catalog) = request("capabilities", json!({}), false).unwrap() else {
        panic!()
    };
    assert_eq!(
        catalog["models"],
        json!([{"provider":"fixture","id":"text","text":true,"reasoning":true,"maxTokens":2048,"contextWindow":16384}])
    );
    let input = |prompt: &str, budget: u64| json!({"revision":catalog["revision"],"model":{"provider":"fixture","id":"text"},"prompt":prompt,"maxOutputTokens":1024,"maxTotalTokens":8192,"maxCostMicros":budget});
    assert!(request("stream", input("denied", 10000), false).is_err());
    assert!(request("stream", input("underfunded", 1), true).is_err());
    let start = |prompt| {
        let Reply::Model(stream) = request("stream", input(prompt, 10000), true).unwrap() else {
            panic!()
        };
        assert!(
            Request::parse(
                "desktop.models.read",
                json!({"stream":stream.id,"offset":0})
            )
            .is_err()
        );
        let id = uuid::Uuid::new_v4().to_string();
        streams.borrow_mut().insert(id.clone(), stream);
        id
    };
    let author = start("author");
    let critic = start("critic");
    let read = |id: &str| {
        let mut text = String::new();
        for _ in 0..200 {
            let Reply::Value(frame) =
                request("read", json!({"stream":id,"offset":text.len()}), false).unwrap()
            else {
                panic!()
            };
            assert_eq!(frame["error"], Value::Null);
            text.push_str(frame["delta"].as_str().unwrap());
            assert_eq!(frame["offset"], text.len());
            if frame["done"] == true {
                assert_eq!(
                    frame["usage"],
                    json!({"inputTokens":12,"outputTokens":2,"costMicros":16})
                );
                return text;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        panic!("missing settlement");
    };
    assert_ne!(author, critic);
    assert_eq!(read(&author), "author 已完成");
    assert_eq!(read(&critic), "critic 已完成");
    let pending = start("cancel");
    let Reply::Value(response) = request("cancel", json!({"stream":pending}), false).unwrap()
    else {
        panic!()
    };
    assert_eq!(response["cancelled"], true);
    assert!(request("read", json!({"stream":pending,"offset":0}), false).is_err());
    Store::revoke_inspector_grants(record).unwrap();
    assert!(request("capabilities", json!({}), false).is_err());
    assert!(request("stream", input("revoked", 10000), true).is_err());
    assert!(request("read", json!({"stream":author,"offset":0}), false).is_err());
}
