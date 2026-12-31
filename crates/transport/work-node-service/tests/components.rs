use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};
use work_client::{WorkClient, WorkspaceClient};
use work_core::components::{Action, Bundle, Call, InstallRequest, Manifest, Panel};
use work_node_runtime::workspace::LocalWorkspace;
use work_node_service::{HttpServer, ServerConfig};

struct SharingOwner {
    control: work_node_service::SharingControl,
    address: String,
    discovery: AtomicBool,
    port: Mutex<Option<u16>>,
}
impl work_http_component::RemoteAccessOwner for SharingOwner {
    fn snapshot(&self) -> work_http_component::Snapshot {
        work_http_component::Snapshot {
            listening: true,
            enabled: self.control.enabled(),
            status: "fixture".into(),
            warning: String::new(),
            public_url: self.address.clone(),
            app_url: self.address.clone(),
            app_cert_sha256: None,
            address: self.address.clone(),
            can_configure: false,
            address_hint: String::new(),
            node_id: "component-test".into(),
            web_hosted: false,
            web: work_http_component::WebAccess::default(),
            configuration: None,
            web_public_url: None,
            web_trusted_hosts: None,
            web_allow_prompts: None,
            web_workspace: None,
            restart_required: false,
            discovery_enabled: Some(self.discovery.load(Ordering::Relaxed)),
            device_name: None,
            relay_available: false,
            login_code_required: None,
            password_configured: Some(true),
            web_port: Some(work_http_component::WebPort {
                configured: *self.port.lock().unwrap(),
                ..Default::default()
            }),
        }
    }
    fn qr_receipt(&self, _: &str) -> Result<serde_json::Value, String> {
        Ok(serde_json::json!({"state":"pending"}))
    }
    fn set_enabled(&self, enabled: bool) -> Result<(), String> {
        self.control.set_enabled(enabled);
        Ok(())
    }
    fn set_discovery_enabled(&self, enabled: bool) -> Result<(), String> {
        self.discovery.store(enabled, Ordering::Relaxed);
        Ok(())
    }
    fn set_web_port(&self, port: Option<u16>) -> Result<(), String> {
        *self.port.lock().unwrap() = port;
        Ok(())
    }
    fn relay_credentials(&self, revoke: Option<&str>) -> Result<serde_json::Value, String> {
        Ok(serde_json::json!({"revoke": revoke}))
    }
}
#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn components_share_the_owner_and_do_not_start_an_agent() {
    tokio::task::LocalSet::new()
        .run_until(async {
            let root = tempfile::tempdir().unwrap();
            let owner = Arc::new(
                LocalWorkspace::new(root.path().join("must-not-run"), root.path().join("data"))
                    .unwrap(),
            );
            let local = WorkspaceClient::Local(Arc::new(
                work_client::LocalWorkspace::from_node_owner(owner.clone()),
            ));
            let initial = local.component_catalog().await.unwrap();
            let jobs = initial
                .iter()
                .find(|component| component.manifest.id == work_component_api::jobs::COMPONENT_ID)
                .unwrap();
            assert_eq!(jobs.source, "bundled");
            assert!(
                jobs.manifest
                    .actions
                    .values()
                    .all(|action| action.local_only)
            );
            let project_dir = root.path().join("project");
            std::fs::create_dir(&project_dir).unwrap();
            let project = local
                .create_project("demo", project_dir.to_str(), false)
                .await
                .unwrap();
            let context = serde_json::json!({"__workProject":project.id});
            let list = local
                .component_capability_bound("node.jobs.list", context.clone())
                .await
                .unwrap();
            assert_eq!(list["jobs"], serde_json::json!([]));
            assert_eq!(
                local
                    .component_capability_bound("node.scheduler.list", context.clone())
                    .await
                    .unwrap(),
                list
            );
            let projects_cap = work_component_api::jobs::LIST_PROJECTS;
            let other_dir = root.path().join("other");
            std::fs::create_dir(&other_dir).unwrap();
            let other = local
                .create_project("other", other_dir.to_str(), false)
                .await
                .unwrap();
            let page = local
                .component_capability_bound(projects_cap, context.clone())
                .await
                .unwrap();
            let rows = page["projects"].as_array().unwrap();
            assert_eq!(rows.len(), 2);
            assert!(rows.contains(
                &serde_json::json!({"name":project.name,"path":project.path,"current":true})
            ));
            assert!(rows.contains(
                &serde_json::json!({"name":other.name,"path":other.path,"current":false})
            ));
            assert!(page["nextCursor"].is_null());
            let mut cursor = context.clone();
            cursor["cursor"] = serde_json::json!(1);
            let second = local
                .component_capability_bound(projects_cap, cursor)
                .await
                .unwrap();
            assert_eq!(second["projects"], serde_json::json!([rows[1]]));
            local.remove_project(&other.id).await.unwrap();
            let after = local
                .component_capability_bound(projects_cap, context.clone())
                .await
                .unwrap();
            assert_eq!(after["projects"].as_array().unwrap().len(), 1);
            assert_eq!(after["projects"][0]["current"], true);
            let mut forged = context.clone();
            forged["project"] = serde_json::json!(other.id);
            assert!(
                local
                    .component_capability_bound(projects_cap, forged)
                    .await
                    .is_err()
            );
            for invalid in [
                serde_json::json!({}),
                serde_json::json!({"__workProject":"missing"}),
            ] {
                assert!(
                    local
                        .component_capability_bound(projects_cap, invalid.clone())
                        .await
                        .is_err()
                );
                assert!(
                    local
                        .component_capability_bound("node.jobs.list", invalid)
                        .await
                        .is_err()
                );
            }
            assert!(
                local
                    .component_capability_bound("node.scheduler.cancel", context.clone())
                    .await
                    .is_err()
            );
            owner
                .component_host()
                .register_capability(
                    "owner.identity",
                    false,
                    Arc::new(|_, _| Ok(serde_json::json!("same-owner"))),
                )
                .unwrap();
            let mut server = HttpServer::start(
                owner.clone(),
                ServerConfig {
                    bind: "127.0.0.1:0".parse().unwrap(),
                    password: "fixture-only".into(),
                    allowed_hosts: vec![],
                    node_id: "component-fixture".into(),
                    assets: None,
                    web_proxy: false,
                    allow_sharing: true,
                },
            )
            .unwrap();
            let remote = WorkClient::new(&format!("http://{}/", server.address())).unwrap();
            assert!(remote.component_catalog().await.is_err());
            remote.login("fixture-only").await.unwrap();
            for capability in ["node.scheduler.list", "node.jobs.list", projects_cap] {
                assert!(
                    WorkspaceClient::Remote(remote.clone())
                        .component_capability_bound(capability, context.clone())
                        .await
                        .is_err()
                );
            }
            let bundle = Bundle::new(
                Manifest {
                    schema_version: 1,
                    rpidive_providers: vec![],
                    runtime: None,
                    id: "custom-panel".into(),
                    version: "1.0.0".into(),
                    title: "Custom".into(),
                    description: "fixture".into(),
                    panels: vec![Panel {
                        id: "settings".into(),
                        title: "Settings".into(),
                        slot: "settings".into(),
                        entry: "index.html".into(),
                        protocol: 1,
                    }],
                    actions: BTreeMap::from([(
                        "identity".into(),
                        Action {
                            capability: "owner.identity".into(),
                            local_only: false,
                        },
                    )]),
                },
                BTreeMap::from([("index.html".into(), "<h1>Independent UI</h1>".into())]),
            )
            .unwrap();
            remote
                .component_install(InstallRequest {
                    bundle,
                    grants: BTreeSet::from(["owner.identity".into()]),
                })
                .await
                .unwrap();
            assert_eq!(
                local.component_catalog().await.unwrap(),
                remote.component_catalog().await.unwrap()
            );
            let call = || Call {
                action: "identity".into(),
                expected_sha256: None,
                arguments: serde_json::json!({}),
            };
            assert_eq!(
                local.component_call("custom-panel", call()).await.unwrap(),
                remote.component_call("custom-panel", call()).await.unwrap()
            );
            let mut stale = call();
            stale.expected_sha256 = Some("0".repeat(64));
            assert!(remote.component_call("custom-panel", stale).await.is_err());
            assert_eq!(
                local
                    .component_capability_bound("owner.identity", serde_json::json!({}))
                    .await
                    .unwrap(),
                WorkspaceClient::Remote(remote.clone())
                    .component_capability_bound("owner.identity", serde_json::json!({}))
                    .await
                    .unwrap()
            );
            assert_eq!(
                remote
                    .component_panel("custom-panel", "settings")
                    .await
                    .unwrap(),
                "<h1>Independent UI</h1>"
            );
            assert!(
                remote
                    .component_panel("../escape", "settings")
                    .await
                    .is_err()
            );
            remote.component_remove("custom-panel").await.unwrap();
            assert_eq!(local.component_catalog().await.unwrap(), initial);

            work_http_component::register(
                owner.component_host(),
                Arc::new(SharingOwner {
                    control: server.sharing_control(),
                    address: format!("http://{}/", server.address()),
                    discovery: AtomicBool::new(true),
                    port: Mutex::new(None),
                }),
            )
            .unwrap();
            let status = remote
                .component_call(
                    "rpi-http",
                    Call {
                        action: "status".into(),
                        expected_sha256: None,
                        arguments: serde_json::json!({}),
                    },
                )
                .await
                .unwrap();
            assert_eq!(status["canConfigure"], false);
            assert!(status.get("password").is_none());
            assert!(status.get("passwordConfigured").is_none());
            assert!(
                remote
                    .component_call(
                        "rpi-http",
                        Call {
                            action: "manage-remote-devices".into(),
                            expected_sha256: None,
                            arguments: serde_json::json!({}),
                        }
                    )
                    .await
                    .is_err()
            );
            let remote_workspace = WorkspaceClient::Remote(remote.clone());
            for (capability, args) in [
                (
                    "node.sharing.receipt",
                    serde_json::json!({"id":"ab".repeat(32)}),
                ),
                ("node.easytier.credentials", serde_json::json!({})),
                (
                    "node.easytier.credentials",
                    serde_json::json!({"revoke":"device-a"}),
                ),
                ("node.discovery.write", serde_json::json!({"enabled":false})),
                ("node.web.port", serde_json::json!({"port":23841})),
            ] {
                assert!(
                    remote_workspace
                        .component_capability(capability, args.clone())
                        .await
                        .is_err()
                );
                local.component_capability(capability, args).await.unwrap();
            }
            for args in [
                serde_json::json!({"revoke":null}),
                serde_json::json!({"revoke":"device-id"}),
            ] {
                assert!(
                    remote_workspace
                        .component_capability("node.easytier.credentials", args.clone())
                        .await
                        .is_err()
                );
                assert_eq!(
                    local
                        .component_capability("node.easytier.credentials", args.clone())
                        .await
                        .unwrap(),
                    args
                );
            }
            let sharing = local
                .component_capability("node.sharing.read", serde_json::json!({}))
                .await
                .unwrap();
            assert_eq!(sharing["passwordConfigured"], true);
            assert_eq!(sharing["discoveryEnabled"], false);
            assert_eq!(sharing["webPort"]["configured"], 23841);
            for args in [serde_json::json!({}), serde_json::json!({"port":65536})] {
                assert!(
                    local
                        .component_capability("node.web.port", args)
                        .await
                        .is_err()
                );
            }
            local
                .component_capability("node.web.port", serde_json::json!({"port":null}))
                .await
                .unwrap();
            let sharing = local
                .component_capability("node.sharing.read", serde_json::json!({}))
                .await
                .unwrap();
            assert!(sharing["webPort"]["configured"].is_null());
            let set = |enabled| Call {
                action: "set-enabled".into(),
                expected_sha256: None,
                arguments: serde_json::json!({"enabled":enabled}),
            };
            assert!(remote.component_call("rpi-http", set(false)).await.is_err());
            assert!(server.sharing_control().enabled());
            local.component_call("rpi-http", set(false)).await.unwrap();
            assert!(!server.sharing_control().enabled());
            assert!(remote.component_catalog().await.is_err());
            assert_eq!(
                local.component_catalog().await.unwrap().len(),
                initial.len() + 1
            );
            local.component_call("rpi-http", set(true)).await.unwrap();
            remote.login("fixture-only").await.unwrap();
            assert_eq!(
                remote.component_catalog().await.unwrap().len(),
                initial.len() + 1
            );
            server.drain().await.unwrap();
            owner.shutdown().await;
        })
        .await;
}

#[tokio::test]
async fn scheduled_jobs_work_through_both_generations_of_the_panel() {
    use serde_json::json;
    use std::time::Duration;
    use tokio::time::{sleep, timeout};

    let root = tempfile::tempdir().unwrap();
    let owner = Arc::new(
        LocalWorkspace::new(root.path().join("unused-agent"), root.path().join("data")).unwrap(),
    );
    let local = WorkspaceClient::Local(Arc::new(work_client::LocalWorkspace::from_node_owner(
        owner.clone(),
    )));
    let path = root.path().join("project");
    std::fs::create_dir(&path).unwrap();
    assert!(
        std::process::Command::new("git")
            .args(["init", "-q"])
            .current_dir(&path)
            .status()
            .unwrap()
            .success()
    );
    let project = local
        .create_project("jobs", path.to_str(), false)
        .await
        .unwrap();
    std::fs::write(path.join("demo.txt"), "test").unwrap();
    let call = |capability: &'static str, mut args: serde_json::Value| {
        args["__workProject"] = json!(project.id);
        local.component_capability_bound(capability, args)
    };
    for [list, save, get, enable, run, delete] in [
        [
            "node.scheduler.list",
            "node.scheduler.save",
            "node.scheduler.get",
            "node.scheduler.setEnabled",
            "node.scheduler.run",
            "node.scheduler.delete",
        ],
        [
            "node.jobs.list",
            "node.jobs.create",
            "node.jobs.get",
            "node.jobs.enable",
            "node.jobs.run",
            "node.jobs.delete",
        ],
    ] {
        let page = call(list, json!({})).await.unwrap();
        assert_eq!(page["jobs"], json!([]));
        let create = json!({"revision":page["revision"],"title":"Check changes", "requestId":format!("create-{save}"),
            "schedule":{"type":"every","seconds":2}, "action":{"type":"command","argv":["git","status","--short"]}});
        let saved = call(save, create.clone()).await.unwrap();
        assert_eq!(call(save, create).await.unwrap(), saved);
        let id = &saved["id"];
        let paused = call(
            enable,
            json!({"id":id,"revision":saved["revision"],"enabled":false}),
        )
        .await
        .unwrap();
        let trial = call(run, json!({"id":id,"revision":paused["revision"]}))
            .await
            .unwrap();
        let trial = &trial;
        let finished = |manual: bool| async move {
            timeout(Duration::from_secs(12), async {
                loop {
                    let detail = call(get, json!({"id":id})).await.unwrap();
                    let last = &detail["lastRun"];
                    if !last.is_null()
                        && (last["id"] == trial["runId"]) == manual
                        && !matches!(last["status"].as_str(), Some("queued" | "running"))
                    {
                        assert_eq!(last["status"], "succeeded", "{last}");
                        assert_eq!(last["exitCode"], 0);
                        assert!(last["stdout"].as_str().unwrap().contains("?? demo.txt"));
                        break;
                    }
                    sleep(Duration::from_millis(100)).await;
                }
            })
            .await
            .unwrap();
        };
        finished(true).await;
        let resumed = call(
            enable,
            json!({"id":id,"revision":paused["revision"],"enabled":true}),
        )
        .await
        .unwrap();
        finished(false).await;
        call(delete, json!({"id":id,"revision":resumed["revision"]}))
            .await
            .unwrap();
        assert_eq!(call(list, json!({})).await.unwrap()["jobs"], json!([]));
    }
    owner.shutdown().await;
}

#[tokio::test]
async fn prompt_job_returns_main_agent_result_instead_of_acceptance() {
    use serde_json::json;
    use std::time::Duration;
    let root = tempfile::tempdir().unwrap();
    // The creation fixture advertises the native resource query used during session startup.
    let executable = root.path().join(format!(
        "creation-native-queries-fixture{}",
        std::env::consts::EXE_SUFFIX
    ));
    std::fs::copy(env!("CARGO_BIN_EXE_work-server-rpc-fixture"), &executable).unwrap();
    let owner = Arc::new(
        LocalWorkspace::with_session_dir(
            executable,
            root.path().join("data"),
            Some(root.path().join("sessions")),
        )
        .unwrap(),
    );
    let project = owner.create_project("jobs", None, false).await.unwrap();
    let local = WorkspaceClient::Local(Arc::new(work_client::LocalWorkspace::from_node_owner(
        owner.clone(),
    )));
    let saved = local.component_capability_bound("node.scheduler.save",json!({
        "__workProject":project.id, "revision":0,"title":"Agent test","schedule":{"type":"manual"},
        "action":{"type":"prompt","text":"job-settlement-fixture"}
    })).await.unwrap();
    let args = json!({"__workProject":project.id,"id":saved["id"],"revision":saved["revision"]});
    local
        .component_capability_bound("node.scheduler.run", args.clone())
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            let detail = local
                .component_capability_bound("node.scheduler.get", args.clone())
                .await
                .unwrap();
            let run = &detail["lastRun"];
            if !matches!(run["status"].as_str(), Some("queued" | "running")) {
                assert_eq!(run["status"], "succeeded", "{run}");
                assert_eq!(run["stdout"], "job answer");
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap();
    assert!(!root.path().join("data/rpc/job-work").exists());
    owner.shutdown().await;
}

#[tokio::test]
async fn jobs_do_not_register_or_remove_user_projects_or_sessions() {
    use serde_json::json;
    use std::time::Duration;
    let root = tempfile::tempdir().unwrap();
    let executable = root.path().join(format!(
        "creation-native-queries-fixture{}",
        std::env::consts::EXE_SUFFIX
    ));
    std::fs::copy(env!("CARGO_BIN_EXE_work-server-rpc-fixture"), &executable).unwrap();
    let owner = Arc::new(
        LocalWorkspace::with_session_dir(
            executable,
            root.path().join("data"),
            Some(root.path().join("sessions")),
        )
        .unwrap(),
    );
    let project = owner.create_project("jobs", None, false).await.unwrap();
    let chat = owner.create_session(Some(&project.id)).await.unwrap();
    let custom = root.path().join("custom work");
    std::fs::create_dir(&custom).unwrap();
    std::fs::write(custom.join("keep"), "original").unwrap();
    let target = owner.create_project("target", None, false).await.unwrap();
    let projects = owner.projects().await.unwrap();
    let local = WorkspaceClient::Local(Arc::new(work_client::LocalWorkspace::from_node_owner(
        owner.clone(),
    )));
    let call = |capability: &'static str, mut args: serde_json::Value| {
        args["__workProject"] = json!(project.id);
        local.component_capability_bound(capability, args)
    };
    let choices = call(work_component_api::jobs::LIST_PROJECTS, json!({}))
        .await
        .unwrap();
    let selected = choices["projects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["current"] == false)
        .unwrap();
    assert_eq!(selected["path"], target.path);
    let selected_dir = std::path::Path::new(selected["path"].as_str().unwrap());
    let prompt = json!({"type":"prompt","text":"job-cwd-fixture"});
    let mut last_temp = None;
    for (cwd, action) in [
        (None, prompt.clone()),
        (None, prompt.clone()),
        (Some(std::path::Path::new(&project.path)), prompt.clone()),
        (Some(selected_dir), prompt.clone()),
        (Some(custom.as_path()), prompt),
        (
            Some(custom.as_path()),
            json!({"type":"command","argv":["git","-C",".","rev-parse","--show-toplevel"]}),
        ),
    ] {
        if action["type"] == "command" {
            assert!(
                std::process::Command::new("git")
                    .args(["init", "-q"])
                    .current_dir(&custom)
                    .status()
                    .unwrap()
                    .success()
            );
        }
        let page = call("node.jobs.list", json!({})).await.unwrap();
        let saved=call("node.jobs.create",json!({"revision":page["revision"],"title":"Check working directory","schedule":{"type":"manual"},"action":action,"cwd":cwd})).await.unwrap();
        let args = json!({"id":saved["id"],"revision":saved["revision"]});
        let run = call("node.jobs.run", args.clone()).await.unwrap();
        let actual = tokio::time::timeout(Duration::from_secs(15), async {
            loop {
                assert_eq!(owner.projects().await.unwrap(), projects);
                assert_eq!(owner.sessions().await.unwrap().len(), 1);
                let detail = call("node.jobs.get", args.clone()).await.unwrap();
                let last = &detail["lastRun"];
                assert_eq!(last["id"], run["runId"]);
                if !matches!(last["status"].as_str(), Some("queued" | "running")) {
                    assert_eq!(last["status"], "succeeded", "{last}");
                    break std::path::PathBuf::from(last["stdout"].as_str().unwrap().trim());
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .unwrap();
        if let Some(cwd) = cwd {
            assert_eq!(actual.canonicalize().unwrap(), cwd.canonicalize().unwrap());
        } else {
            assert!(actual.is_absolute());
            assert!(!actual.exists());
            assert_ne!(last_temp.as_ref(), Some(&actual));
            last_temp = Some(actual);
        }
        assert_eq!(owner.snapshot(&chat).await.unwrap().session_id, chat);
        assert_eq!(
            std::fs::read_to_string(custom.join("keep")).unwrap(),
            "original"
        );
    }
    owner.shutdown().await;
}

fn declarative_package() -> InstallRequest {
    let items = serde_json::json!({"schemaVersion":1,"items":[
        {"id":"welcome","title":"Welcome","slot":"mobile.workspace.cards","operation":"show","text":"Hello"},
        {"id":"context","title":"Context","slot":"mobile.composer.context.items","operation":"context","text":"Optional text"}
    ]});
    let manifest = Manifest {
        schema_version: 1,
        id: "mobile-example".into(),
        version: "1.0.0".into(),
        title: "Demo".into(),
        description: String::new(),
        runtime: None,
        rpidive_providers: vec![],
        panels: vec![Panel {
            id: "settings".into(),
            slot: "settings".into(),
            title: "Demo".into(),
            entry: "index.html".into(),
            protocol: 1,
        }],
        actions: ["welcome", "context"]
            .into_iter()
            .map(|id| {
                (
                    id.into(),
                    Action {
                        capability: format!("node.mobile.{id}"),
                        local_only: false,
                    },
                )
            })
            .collect(),
    };
    let bundle = Bundle::new(
        manifest,
        BTreeMap::from([
            ("index.html".into(), "<p>Demo</p>".into()),
            ("mobile.json".into(), items.to_string()),
        ]),
    )
    .unwrap();
    InstallRequest {
        bundle,
        grants: BTreeSet::from(["node.mobile.welcome".into()]),
    }
}

// Use the HTTP contract directly: legacy clients deliberately ignore the header.
async fn check_mobile_wait(server: &HttpServer, owner: &LocalWorkspace) {
    use std::time::Duration;
    const REVISION: &str = "x-work-mobile-revision";
    let http = reqwest::Client::builder()
        .cookie_store(true)
        .build()
        .unwrap();
    let base = format!("http://{}/api/v1", server.address());
    let url = format!("{base}/components/mobile");
    let get = |suffix: &str| http.get(format!("{url}{suffix}")).header("x-rpi-web", "1");
    let login = || {
        http.post(format!("{base}/auth"))
            .header("x-rpi-web", "1")
            .json(&serde_json::json!({"password":"fixture-only"}))
    };
    assert_eq!(get("").send().await.unwrap().status(), 401);
    assert_eq!(login().send().await.unwrap().status(), 200);
    let first = get("").send().await.unwrap();
    let empty = first.headers()[REVISION].to_str().unwrap().to_owned();
    assert_eq!(
        first.json::<serde_json::Value>().await.unwrap(),
        serde_json::json!({"schemaVersion":1,"items":[]})
    );
    for query in [
        "?after=".to_owned(),
        format!("?after={}", "A".repeat(64)),
        format!("?after={empty}&after={empty}"),
        format!("?after={empty}&session=other"),
    ] {
        assert_eq!(get(&query).send().await.unwrap().status(), 400);
    }
    let wait = get(&format!("?after={empty}")).send();
    tokio::pin!(wait);
    assert!(
        tokio::time::timeout(Duration::from_millis(100), &mut wait)
            .await
            .is_err()
    );
    owner.component_install(declarative_package()).unwrap();
    let changed = tokio::time::timeout(Duration::from_secs(3), wait)
        .await
        .unwrap()
        .unwrap();
    let installed = changed.headers()[REVISION].to_str().unwrap().to_owned();
    assert_ne!(installed, empty);
    assert_eq!(
        changed.json::<serde_json::Value>().await.unwrap()["items"][0]["generation"],
        installed
    );
    owner.component_remove("mobile-example").unwrap();
    // A commit between reads must also be observed, even for an empty snapshot.
    let removed = get(&format!("?after={installed}")).send().await.unwrap();
    let revision = removed.headers()[REVISION].to_str().unwrap().to_owned();
    assert_ne!(empty, revision);
    assert_eq!(
        removed.json::<serde_json::Value>().await.unwrap()["items"],
        serde_json::json!([])
    );
    let query = format!("?after={revision}");
    let wait = get(&query).send();
    tokio::pin!(wait);
    assert!(
        tokio::time::timeout(Duration::from_millis(100), &mut wait)
            .await
            .is_err()
    );
    let sharing = server.sharing_control();
    sharing
        .set_scope(work_node_service::CollaborationScope {
            read_only: true,
            ..Default::default()
        })
        .unwrap();
    let denied = tokio::time::timeout(Duration::from_secs(3), wait)
        .await
        .unwrap()
        .unwrap();
    assert!(denied.status().is_client_error());
    assert!(!denied.headers().contains_key(REVISION));
    assert_eq!(login().send().await.unwrap().status(), 200);
    assert_eq!(get(&query).send().await.unwrap().status(), 403);
    sharing
        .set_scope(work_node_service::CollaborationScope::default())
        .unwrap();
}

#[tokio::test]
async fn mobile_components_bind_node_owner_grant_and_installation() {
    tokio::task::LocalSet::new()
        .run_until(async {
            let root = tempfile::tempdir().unwrap();
            let owner = Arc::new(
                LocalWorkspace::new(root.path().join("must-not-run"), root.path().join("data"))
                    .unwrap(),
            );
            let local = WorkspaceClient::Local(Arc::new(
                work_client::LocalWorkspace::from_node_owner(owner.clone()),
            ));
            let mut server = HttpServer::start(
                owner.clone(),
                ServerConfig {
                    bind: "127.0.0.1:0".parse().unwrap(),
                    password: "fixture-only".into(),
                    allowed_hosts: vec![],
                    node_id: "mobile-fixture".into(),
                    assets: None,
                    web_proxy: false,
                    allow_sharing: true,
                },
            )
            .unwrap();
            check_mobile_wait(&server, &owner).await;
            let client = WorkClient::new(&format!("http://{}/", server.address())).unwrap();
            let remote = WorkspaceClient::Remote(client.clone());
            assert!(remote.mobile_catalog().await.is_err());
            client.login("fixture-only").await.unwrap();
            assert!(
                remote
                    .component_install(declarative_package())
                    .await
                    .is_err()
            );
            assert_eq!(remote.mobile_catalog().await.unwrap().items, Vec::new());
            local
                .component_install(declarative_package())
                .await
                .unwrap();
            let catalog = remote.mobile_catalog().await.unwrap();
            assert_eq!(catalog, local.mobile_catalog().await.unwrap());
            let [item] = catalog.items.as_slice() else {
                panic!("expected exactly one granted entry")
            };
            let reply = remote.mobile_invoke(item.clone()).await.unwrap();
            assert_eq!(reply.text, "Hello");
            assert_eq!(reply, local.mobile_invoke(item.clone()).await.unwrap());
            let mut forged = item.clone();
            forged.id = "context".into();
            assert!(remote.mobile_invoke(forged).await.is_err());
            assert!(remote.component_remove(&item.plugin).await.is_err());
            assert_eq!(remote.mobile_invoke(item.clone()).await.unwrap(), reply);
            local.component_remove(&item.plugin).await.unwrap();
            assert!(remote.mobile_invoke(item.clone()).await.is_err());
            local
                .component_install(declarative_package())
                .await
                .unwrap();
            assert!(remote.mobile_invoke(item.clone()).await.is_err());
            let fresh = remote.mobile_catalog().await.unwrap().items.remove(0);
            assert_ne!(fresh.generation, item.generation);
            server
                .sharing_control()
                .set_scope(work_node_service::CollaborationScope {
                    read_only: true,
                    ..Default::default()
                })
                .unwrap();
            assert!(remote.mobile_invoke(fresh.clone()).await.is_err());
            client.login("fixture-only").await.unwrap();
            assert!(remote.mobile_catalog().await.is_err());
            assert!(remote.mobile_invoke(fresh.clone()).await.is_err());
            assert_eq!(local.mobile_invoke(fresh).await.unwrap().text, "Hello");
            server.drain().await.unwrap();
            owner.shutdown().await;
        })
        .await;
}
