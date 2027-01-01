use super::*;
use crate::data::Snapshot;
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

// Real WorkspaceClient requests against an isolated, local-control-only fixture.
// Only the caller's project has a route. The foreground project must never be read.
fn local_node() -> Node {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let node = Node::desktop_tool_test_node(&format!("http://{}", listener.local_addr().unwrap()));
    node.provider_request_runtime()
        .spawn(serve_project(listener));
    node
}

async fn serve_project(listener: std::net::TcpListener) {
    let server = tokio::net::TcpListener::from_std(listener).unwrap();
    while let Ok((mut socket, _)) = server.accept().await {
        let mut lines = BufReader::new(&mut socket).lines();
        let Some(line) = lines.next_line().await.unwrap() else {
            continue;
        };
        while lines
            .next_line()
            .await
            .unwrap()
            .is_some_and(|h| !h.is_empty())
        {}
        let body = match line.split_whitespace().nth(1).unwrap() {
            "/api/v1/sessions/dark" => json!({
                "sessionId":"dark", "projectId":"rpi-work", "createdAt":1,
                "updatedAt":1,"lastSeq":1,"status":"running"
            }),
            "/api/v1/projects" => {
                json!({"projects":[{"id":"rpi-work","name":"Caller","path":"/caller"}]})
            }
            "/api/v1/projects/rpi-work/files?path=&page=1" => json!({
                "path":"", "entries":[{"name":"note.txt","path":"note.txt","kind":"file","size":11}]
            }),
            "/api/v1/projects/rpi-work/file-location?path=note.txt" => json!({
                "root":"/caller", "path":"note.txt", "worktree":false
            }),
            "/api/v1/projects/rpi-work/file?path=first.md" => {
                json!({"path":"first.md","content":"# One"})
            }
            "/api/v1/projects/rpi-work/file?path=second.md" => {
                json!({"path":"second.md","content":"# Two"})
            }
            "/api/v1/projects/rpi-work/file?path=note.txt" => {
                json!({"path":"note.txt","content":"from caller"})
            }
            _ => json!(null),
        }
        .to_string();
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let _ = socket.write_all(response.as_bytes()).await;
    }
}

fn fixture(cx: &mut gpui::TestAppContext) -> (Entity<Shell>, &mut gpui::VisualTestContext) {
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::updates::Updates::initialize(vec![], cx);
    });
    let (_, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| {
            let mut snapshot = Snapshot::fixture();
            snapshot.projects[0].path = "/caller".into();
            let mut shell = Shell::new(snapshot, None, window.appearance(), cx);
            shell.node = Some(local_node());
            shell.session_tabs.bind_reader("dark");
            shell.session = Some(3);
            shell.project = Some(1);
            shell
        });
        Workbench::root(view, window, cx)
    });
    let view = cx.update(|window, cx| {
        Workbench::from_window(window, cx)
            .unwrap()
            .read(cx)
            .active()
    });
    (view, cx)
}

fn submit(
    cx: &mut gpui::VisualTestContext,
    view: &Entity<Shell>,
    action: &str,
    args: serde_json::Value,
) -> mpsc::Receiver<Reply> {
    let (tx, rx) = mpsc::channel();
    cx.update(|window, cx| {
        route(
            view,
            Request::new("dark", action, args),
            move |reply| tx.send(reply).unwrap(),
            window,
            cx,
        )
    });
    rx
}
fn finish(cx: &mut gpui::VisualTestContext, rx: &mpsc::Receiver<Reply>) -> Reply {
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        cx.run_until_parked();
        match rx.try_recv() {
            Ok(reply) => return reply,
            Err(mpsc::TryRecvError::Empty) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(5))
            }
            _ => panic!("missing desktop reply"),
        }
    }
}

#[gpui::test]
fn background_reads_use_original_project_without_switching_focus(cx: &mut gpui::TestAppContext) {
    let (view, cx) = fixture(cx);
    let call = |cx: &mut gpui::VisualTestContext, action, args| {
        let rx = submit(cx, &view, action, args);
        finish(cx, &rx).unwrap()
    };
    let caps = call(cx, "capabilities", json!({}));
    assert_eq!(caps["background"], true);
    let actions = caps["actions"].as_array().unwrap();
    assert!(actions.iter().any(|a| a["action"] == "files.read"));
    for denied in [
        "files.open",
        "browser.screenshot",
        "plugins.call_tool",
        #[cfg(target_os = "macos")]
        "plugins.workspace_context",
        "plugin/sample/refresh",
        "ui.tree",
        "ui.wait_for",
        "ui.click",
        "settings.open",
        "files.save",
        "sessions.open",
    ] {
        assert!(!actions.iter().any(|a| a["action"] == denied));
        assert_eq!(
            submit(cx, &view, denied, json!({}))
                .try_recv()
                .unwrap()
                .unwrap_err(),
            FOREGROUND
        );
    }
    assert_eq!(call(cx, "sessions.info", json!({}))["id"], "dark");
    assert_eq!(
        call(cx, "files.read", json!({"path":"note.txt"}))["content"],
        "from caller"
    );
    assert!(call(cx, "plugins.panels", json!({}))["panels"].is_array());
    assert!(call(cx, "resources.list", json!({"kind":"plugin"}))["resources"].is_array());
    assert!(call(cx, "plugins.tools", json!({}))["providers"].is_array());
    cx.update(|_, cx| {
        let shell = view.read(cx);
        assert_eq!((shell.session, shell.project), (Some(3), Some(1)));
        assert!(!shell.settings.open);
    });
}

#[gpui::test]
fn close_reopen_revocation_and_project_change_discard_pending_reads(cx: &mut gpui::TestAppContext) {
    let (view, cx) = fixture(cx);
    for change in 0..4 {
        let rx = submit(cx, &view, "files.read", json!({"path":"note.txt"}));
        cx.update(|_, cx| {
            view.update(cx, |shell, _| match change {
                0 => {
                    shell.session_tabs.remove("dark");
                    shell.session_tabs.bind_reader("dark");
                }
                1 => {
                    shell.snapshot.projects[0].path = "/replaced".into();
                }
                2 => {
                    shell
                        .preferences
                        .disabled_desktop_actions
                        .insert("files.read".into());
                }
                _ => shell.node = Some(local_node()),
            })
        });
        assert!(finish(cx, &rx).is_err());
        cx.update(|_, cx| {
            view.update(cx, |shell, _| {
                shell.snapshot.projects[0].path = "/caller".into();
                shell.preferences.disabled_desktop_actions.clear();
            })
        });
    }
    cx.update(|window, cx| {
        let request = Request::new("architecture", "capabilities", json!({}));
        assert!(matches!(target(&view,&request,window,cx),Err(e) if e==CLOSED));
        view.update(cx, |shell, _| shell.node = Some(Node::column_test_node()));
        assert!(matches!(target(&view,&request,window,cx),Err(e) if e==OFFLINE));
    });
}

#[gpui::test]
fn split_routes_each_inbox_ticket_without_activating_the_caller(cx: &mut gpui::TestAppContext) {
    use desktop_tools_protocol::{Call, prepare, serve};
    let (first, cx) = fixture(cx);
    cx.simulate_resize(gpui::size(gpui::px(1500.), gpui::px(900.)));
    cx.update(|window, cx| {
        first.update(cx, |shell, _| {
            shell.session = Some(0);
            shell.project = Some(0);
        });
        Workbench::split(first.clone(), "architecture".into(), window, cx);
    });
    cx.run_until_parked();
    let active = cx.update(|window, cx| {
        Workbench::from_window(window, cx)
            .unwrap()
            .read(cx)
            .active()
    });
    assert_ne!(first, active);
    let dir = tempfile::tempdir().unwrap();
    prepare(dir.path()).unwrap();
    let submit =
        |id| Call::submit(dir.path(), &Request::new(id, "sessions.info", json!({}))).unwrap();
    let a = submit("dark");
    let b = submit("architecture");
    cx.update(|window, cx| {
        serve(dir.path(), |request, response| {
            route(
                &first,
                request,
                move |result| response.send(result),
                window,
                cx,
            );
        })
        .unwrap()
    });
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        cx.run_until_parked();
        if let Some(result) = a.reply().unwrap() {
            assert_eq!(result.unwrap()["id"], "dark");
            break;
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(b.reply().unwrap().unwrap().unwrap()["id"], "architecture");
    cx.update(|window, cx| assert!(Workbench::shows(active.entity_id(), window, cx)));
}

#[gpui::test]
fn switching_after_dispatch_keeps_the_original_reader_but_not_ui_navigation(
    cx: &mut gpui::TestAppContext,
) {
    let (view, cx) = fixture(cx);
    // Dispatch and switch inside one window update so the async result cannot
    // arrive before the change of focus, regardless of the loopback latency.
    for action in ["files.read", "files.open"] {
        let (tx, rx) = mpsc::channel();
        cx.update(|window, cx| {
            view.update(cx, |shell, _| {
                shell.session = Some(0);
                shell.project = Some(0);
            });
            route(
                &view,
                Request::new("dark", action, json!({"path":"note.txt"})),
                move |result| tx.send(result).unwrap(),
                window,
                cx,
            );
            view.update(cx, |shell, _| {
                shell.session = Some(3);
                shell.project = Some(1);
                shell.navigation_revision += 1;
            });
        });
        let result = finish(cx, &rx);
        if action == "files.read" {
            assert_eq!(result.unwrap()["content"], "from caller");
        } else {
            assert_eq!(result.unwrap_err(), FOREGROUND);
        }
    }
}

#[gpui::test]
fn pending_ui_wait_cannot_survive_takeover_rebinding_or_revocation(cx: &mut gpui::TestAppContext) {
    let clock = cx.executor();
    let (view, cx) = fixture(cx);
    for change in 0..5 {
        cx.update(|window, cx| {
            view.update(cx, |shell, cx| {
                shell.session = Some(0);
                shell.project = Some(0);
                shell.preferences.disabled_desktop_actions.clear();
                shell.snapshot.projects[0].path = "/caller".into();
                if change == 4 {
                    shell.with_agent_navigation(|shell| shell.open_settings(window, cx));
                    assert!(shell.agent_owns_page());
                }
            })
        });
        let rx = submit(
            cx,
            &view,
            "ui.wait_for",
            json!({"id":"not-ready","timeout_ms":2000}),
        );
        cx.run_until_parked();
        assert!(matches!(rx.try_recv(), Err(mpsc::TryRecvError::Empty)));
        cx.update(|_, cx| {
            view.update(cx, |shell, _| match change {
                0 => {
                    shell.session_tabs.remove("dark");
                    shell.session_tabs.bind_reader("dark");
                }
                1 => shell.snapshot.projects[0].path = "/replaced".into(),
                2 => {
                    shell
                        .preferences
                        .disabled_desktop_actions
                        .insert("ui.wait_for".into());
                }
                3 => shell.node = Some(local_node()),
                _ => shell.agent_navigation = None,
            })
        });
        clock.advance_clock(Duration::from_millis(150));
        cx.run_until_parked();
        let error = rx.try_recv().unwrap().unwrap_err();
        assert!(!error.contains("Timed out"), "{error}");
    }
}

#[gpui::test]
fn file_click_rechecks_permissions_and_selection_after_node_resolution(
    cx: &mut gpui::TestAppContext,
) {
    use crate::shell::project_files::Tab;
    let (view, cx) = fixture(cx);
    cx.simulate_resize(gpui::size(gpui::px(1600.), gpui::px(900.)));
    cx.update(|window, cx| {
        view.update(cx, |shell, cx| {
            shell.session = Some(0);
            shell.project = Some(0);
            shell.files.tab = Tab::Files;
            shell.reveal_inspector(window);
            shell.reset_project_files(cx);
        })
    });
    let deadline = Instant::now() + Duration::from_secs(5);
    let id = loop {
        let rx = submit(
            cx,
            &view,
            "ui.find",
            json!({"role":"file","query":"note.txt"}),
        );
        let result = finish(cx, &rx).unwrap();
        if let Some(id) = result["elements"][0]["id"].as_str() {
            break id.to_owned();
        }
        assert!(Instant::now() < deadline, "{result}");
        std::thread::sleep(Duration::from_millis(5));
    };
    for change in ["files.list", "files.open", "ui.click", "selection", "none"] {
        let (tx, rx) = mpsc::channel();
        cx.update(|window, cx| {
            route(
                &view,
                Request::new("dark", "ui.click", json!({"id":id})),
                move |reply| tx.send(reply).unwrap(),
                window,
                cx,
            );
            view.update(cx, |shell, cx| match change {
                "selection" => shell.reset_project_files(cx),
                "none" => (),
                permission => {
                    shell
                        .preferences
                        .disabled_desktop_actions
                        .insert(permission.into());
                }
            });
        });
        let result = finish(cx, &rx);
        if change == "none" {
            assert_eq!(result.unwrap()["status"], "open_requested");
        } else {
            assert!(result.is_err(), "{change}");
            cx.update(|_, cx| {
                view.update(cx, |shell, _| {
                    assert!(!shell.files.has_open_document("rpi-work", "note.txt"));
                    shell.preferences.disabled_desktop_actions.clear();
                })
            });
        }
    }
}

#[gpui::test]
fn document_wait_and_mode_selection_cannot_follow_a_different_file(cx: &mut gpui::TestAppContext) {
    let clock = cx.executor();
    let (view, cx) = fixture(cx);
    cx.simulate_resize(gpui::size(gpui::px(1600.), gpui::px(900.)));
    let open = |cx: &mut gpui::VisualTestContext, path: &str| {
        cx.update(|window, cx| {
            view.update(cx, |shell, cx| {
                shell.session = Some(0);
                shell.project = Some(0);
                shell.reset_project_files(cx);
                shell.open_tool_source("rpi-work", path, None, window, cx);
                shell.open_document_instance(path).unwrap().to_string()
            })
        })
    };
    let first = open(cx, "first.md");
    let pending = submit(
        cx,
        &view,
        "ui.wait_for",
        json!({"id":"files.document","state":"source"}),
    );
    cx.run_until_parked();
    assert!(matches!(pending.try_recv(), Err(mpsc::TryRecvError::Empty)));
    let second = open(cx, "second.md");
    assert_ne!(first, second);
    clock.advance_clock(Duration::from_millis(150));
    cx.run_until_parked();
    assert!(
        pending
            .try_recv()
            .unwrap()
            .unwrap_err()
            .contains("instance")
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let read = submit(
            cx,
            &view,
            "ui.inspect",
            json!({"id":"files.document","instance":second}),
        );
        let result = finish(cx, &read).unwrap();
        if result["element"]["state"] == "preview" {
            break;
        }
        assert!(Instant::now() < deadline, "{result}");
        std::thread::sleep(Duration::from_millis(5));
    }
    let stale = submit(
        cx,
        &view,
        "ui.select",
        json!({"id":"files.mode","instance":first,"value":"source"}),
    );
    assert!(finish(cx, &stale).unwrap_err().contains("instance"));
    let read = submit(
        cx,
        &view,
        "ui.inspect",
        json!({"id":"files.mode","instance":second}),
    );
    assert_eq!(finish(cx, &read).unwrap()["element"]["state"], "preview");
}
