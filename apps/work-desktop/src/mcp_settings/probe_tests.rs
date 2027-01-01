use super::*;
use std::{
    io::{BufRead, BufReader, ErrorKind, Read, Write},
    net::{TcpListener, TcpStream},
    time::Instant,
};

struct Server(TcpListener);

impl Server {
    fn bind() -> Self {
        let socket = TcpListener::bind("127.0.0.1:0").unwrap();
        socket.set_nonblocking(true).unwrap();
        Self(socket)
    }

    fn url(&self) -> String {
        format!("http://{}/mcp", self.0.local_addr().unwrap())
    }

    fn idle(&self) {
        assert_eq!(self.0.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
    }

    fn request(&self, method: &str) -> TcpStream {
        let start = Instant::now();
        let socket = loop {
            match self.0.accept() {
                Ok((socket, _)) => break socket,
                Err(error)
                    if error.kind() == ErrorKind::WouldBlock && start.elapsed() < DEADLINE =>
                {
                    std::thread::sleep(Duration::from_millis(5))
                }
                Err(error) => panic!("missing {method}: {error}"),
            }
        };
        socket.set_nonblocking(false).unwrap();
        socket.set_read_timeout(Some(DEADLINE)).unwrap();
        let mut reader = BufReader::new(socket);
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        assert_eq!(line, "POST /mcp HTTP/1.1\r\n");
        let mut length = None;
        loop {
            line.clear();
            assert_ne!(reader.read_line(&mut line).unwrap(), 0);
            if line == "\r\n" {
                break;
            }
            let (header, value) = line.split_once(':').unwrap();
            match header.to_ascii_lowercase().as_str() {
                "content-length" => length = Some(value.trim().parse::<usize>().unwrap()),
                "host" => assert_eq!(value.trim(), self.0.local_addr().unwrap().to_string()),
                "mcp-protocol-version" => assert_eq!(value.trim(), VERSION),
                "content-type" | "accept" => (),
                _ => panic!("unexpected header {header}"),
            }
        }
        let length = length.unwrap();
        assert!(length < 1024);
        let mut bytes = vec![0; length];
        reader.read_exact(&mut bytes).unwrap();
        let body: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["method"], method);
        assert_eq!(body["jsonrpc"], "2.0");
        if method == "tools/list" {
            assert_eq!(body["params"], json!({}));
        }
        reader.into_inner()
    }

    fn respond(&self, method: &str, status: &str, body: &str) {
        let mut stream = self.request(method);
        write!(stream, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
    }

    fn success(&self) {
        self.respond("initialize", "200 OK", &json!({"jsonrpc":"2.0", "id":1, "result":{
            "protocolVersion":VERSION,"capabilities":{"tools":{}},"serverInfo":{"name":"fixture","version":"1"}
        }}).to_string());
        self.respond("notifications/initialized", "202 Accepted", "");
        self.respond(
            "tools/list",
            "200 OK",
            &json!({"jsonrpc":"2.0", "id":2,"result":{"tools":[
                {"name":"get_docs","description":"untrusted","inputSchema":{"type":"object"}},
                {"name":"get_private","inputSchema":{"type":"object"}}
            ]}})
            .to_string(),
        );
    }
}

#[test]
fn only_enabled_headerless_literal_loopback_mcp_is_eligible() {
    let url = "http://127.0.0.1:1024/mcp";
    for url in [url, "http://[::1]:65535/mcp"] {
        assert!(Target::read(&json!({"url":url,"enabled":true,"headers":{}})).is_some());
    }
    for url in [
        "http://localhost:8090/mcp",
        "https://127.0.0.1:8090/mcp",
        "http://127.0.0.1:80/mcp",
        "http://127.1:8090/mcp",
        "http://127.0.0.1:8090/mcp?x=y",
        "http://127.0.0.1:8090/secret",
        "http://user@127.0.0.1:8090/mcp",
        "http://192.0.2.1:8090/mcp",
        "http://127.0.0.1:8090/a/../mcp",
    ] {
        assert!(Target::read(&json!({"url":url})).is_none());
    }
    for server in [
        json!({"url":url,"enabled":false}),
        json!({"url":url,"enabled":"true"}),
        json!({"url":url,"command":"fixture"}),
        json!({"url":url,"headers":{"Authorization":"fixture"}}),
    ] {
        assert!(Target::read(&server).is_none());
    }
}

#[test]
fn rejects_partial_duplicate_or_malicious_tool_lists() {
    let tool = json!({"name":"read", "inputSchema":{"type":"object"}});
    assert_eq!(
        names(json!({"tools":[],"nextCursor":"more"})),
        Err(Failure::Unsupported)
    );
    assert_eq!(
        names(json!({"tools":vec![tool.clone(); MAX_TOOLS+1]})),
        Err(Failure::Limit)
    );
    for tools in [
        json!([tool, tool]),
        json!([{"name":"read"}]),
        json!([{"name":"read\nmore","inputSchema":{"type":"object"}}]),
    ] {
        assert_eq!(names(json!({"tools":tools})), Err(Failure::Invalid));
    }
}

#[test]
fn loopback_only_lists_tools_and_stops_on_protocol_or_size_errors() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let server = Server::bind();
    let target = Target::read(&json!({"url":server.url()})).unwrap();
    let task = runtime.spawn(target.clone().check());
    server.success();
    assert_eq!(
        runtime.block_on(task).unwrap().unwrap(),
        BTreeSet::from(["get_docs".into(), "get_private".into()])
    );
    server.idle();
    for (status, body, error) in [
        (
            format!("307 Temporary Redirect\r\nLocation: {}", server.url()),
            String::new(),
            Failure::Unsupported,
        ),
        (
            "200 OK\r\nMcp-Session-Id: fixture".into(),
            String::new(),
            Failure::Unsupported,
        ),
        (
            "200 OK".into(),
            json!(["2.0", 1, {}]).to_string(),
            Failure::Invalid,
        ),
        (
            "200 OK".into(),
            json!({"jsonrpc":"2.0","id":2,"result":{}}).to_string(),
            Failure::Invalid,
        ),
        (
            "200 OK".into(),
            r#"{"jsonrpc":"2.0","id":2,"id":1,"result":{}}"#.to_owned(),
            Failure::Invalid,
        ),
    ] {
        let task = runtime.spawn(target.clone().check());
        server.respond("initialize", &status, &body);
        assert_eq!(runtime.block_on(task).unwrap(), Err(error));
        server.idle();
    }
    let task = runtime.spawn(target.clone().check());
    let mut stream = server.request("initialize");
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
        MAX_BODY + 1
    )
    .unwrap();
    assert_eq!(runtime.block_on(task).unwrap(), Err(Failure::Limit));
    let task = runtime.spawn(target.check());
    let _silent = server.request("initialize");
    assert_eq!(runtime.block_on(task).unwrap(), Err(Failure::Timeout));
    server.idle();
}

#[cfg(feature = "ui-tests")]
#[gpui::test]
fn settings_click_checks_loopback_and_discards_stale_policy(cx: &mut gpui::TestAppContext) {
    use crate::shell::{
        resource_settings::outlet_tests::{fixture, plugin},
        session_storage,
    };
    let server = Server::bind();
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("mcp.json");
    let mut config = json!({"mcpServers":{"test":{"url":server.url(),"toolPolicy":{"readOnly":["get_*"],"deny":["get_private"]}}}});
    session_storage::write(&path, &config).unwrap();
    let (view, cx) = fixture(cx);
    cx.update(|window, cx| {
        view.update(cx, |shell, cx| {
            shell
                .desktop_settings_section("settings-desktop-tools", window, cx)
                .unwrap();
        })
    });
    cx.run_until_parked();
    let click = |cx: &mut gpui::VisualTestContext, key: &'static str| {
        let bounds = cx
            .debug_bounds(key)
            .unwrap_or_else(|| panic!("missing {key}"));
        cx.simulate_click(bounds.center(), Default::default());
        cx.run_until_parked();
    };
    // Select before inserting a synthetic local node to avoid real configuration.
    click(cx, "tools-mcp");
    assert!(!crate::frame_probe::painted(cx, "mcp-check"));
    cx.update(|_, cx| {
        view.update(cx, |shell, cx| {
            shell.node = Some(crate::data::Node::share_test_node(root.path()));
            shell.mcp_settings.config = Some((path.clone(), config.clone()));
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert!(!crate::frame_probe::painted(cx, "mcp-review-test"));
    cx.update(|_, cx| {
        view.update(cx, |shell, cx| {
            shell
                .desktop_plugins
                .set_archives(plugin(&[work_plugin_api::UiSlot::McpToolActions]));
            cx.notify();
        })
    });
    cx.run_until_parked();
    click(cx, "mcp-review-test");
    assert!(crate::frame_probe::painted(cx, "mcp-policy-summary"));
    server.idle();
    click(cx, "mcp-check");
    server.success();
    let wait_for = |cx: &mut gpui::VisualTestContext, key: &'static str| {
        let start = Instant::now();
        while cx.debug_bounds(key).is_none() {
            assert!(start.elapsed() < DEADLINE, "missing {key}");
            std::thread::sleep(Duration::from_millis(5));
            cx.run_until_parked();
        }
    };
    wait_for(cx, "mcp-check-success");
    assert!(cx.debug_bounds("mcp-allowed").is_some());
    assert!(cx.debug_bounds("mcp-denied").is_some());
    assert_eq!(crate::shell::mcp_config::load(&path).unwrap(), config);
    // Closing the review cancels the pending request and a fresh review
    // cannot inherit the previous result.
    click(cx, "mcp-check");
    let pending = server.request("initialize");
    click(cx, "mcp-review-test");
    drop(pending);
    click(cx, "mcp-review-test");
    assert!(!crate::frame_probe::painted(cx, "mcp-check-failed"));
    assert!(!crate::frame_probe::painted(cx, "mcp-check-success"));
    click(cx, "mcp-check");
    server.success();
    config["mcpServers"]["test"]["enabled"] = json!(false);
    session_storage::write(&path, &config).unwrap();
    // The GPUI completion has not run yet. A revoked configuration must drop it.
    let start = Instant::now();
    while crate::frame_probe::painted(cx, "mcp-policy-summary") {
        assert!(start.elapsed() < DEADLINE);
        std::thread::sleep(Duration::from_millis(5));
        cx.run_until_parked();
    }
    assert!(!crate::frame_probe::painted(cx, "mcp-check-success"));
    click(cx, "mcp-review-test");
    click(cx, "mcp-check");
    assert!(!crate::frame_probe::painted(cx, "mcp-check"));
    server.idle();
}
