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
            check_mobile_visibility(&server, &owner).await;
            check_mobile_reviews(&server, &owner).await;
            check_mobile_tasks(&server, &owner).await;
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

async fn check_mobile_tasks(server: &HttpServer, owner: &LocalWorkspace) {
    use serde_json::{Value, json};
    use std::time::Duration;
    let base = format!("http://{}/api/v1", server.address());
    let (http, other) = task_clients(&base).await;
    check_mobile_board(server, owner, &http).await;
    let post = |client: &reqwest::Client, action: &str, body: &Value| {
        client
            .post(format!("{base}/components/mobile/tasks/{action}"))
            .header("x-rpi-web", "1")
            .json(body)
            .send()
    };
    let install = |grants: &[&str]| install_audit(owner, grants);
    check_task_grants(owner, &base, &http).await;
    let read =
        |item: &Value, id: &str, after: usize| json!({"item":item,"taskId":id,"after":after});
    let cancel = |item: &Value, start: &Value| json!({"item":item,"taskId":start["taskId"]});
    let all = ["audit.status", "audit.start", "audit.cancel"];
    let item = install(&all);
    let mut forged = item.clone();
    forged["arguments"] = json!({"session":"other"});
    assert_eq!(post(&http, "start", &forged).await.unwrap().status(), 400);
    let started = post(&http, "start", &item).await.unwrap();
    assert_eq!(started.headers()["cache-control"], "no-store");
    let started = started.json::<Value>().await.unwrap();
    assert_eq!(started.as_object().unwrap().len(), 6);
    assert_eq!(started["state"], "running");
    assert_eq!(started["completed"], 0);
    assert_eq!(started["total"], 3);
    let task = started["taskId"].as_str().unwrap();
    let first = read(&item, task, 0);
    let stop = cancel(&item, &started);
    assert_eq!(post(&http, "start", &item).await.unwrap().status(), 400);
    assert_eq!(post(&other, "status", &first).await.unwrap().status(), 400);
    assert_eq!(post(&other, "cancel", &stop).await.unwrap().status(), 400);
    let progress = post(&http, "status", &first)
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(progress["completed"], 1);
    assert_eq!(progress["taskId"], task);
    let wait = post(&http, "status", &read(&item, task, 1));
    tokio::pin!(wait);
    assert!(
        tokio::time::timeout(Duration::from_millis(50), &mut wait)
            .await
            .is_err()
    );
    let stopped = post(&http, "cancel", &stop)
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(stopped["state"], "cancelled");
    assert_eq!(wait.await.unwrap().json::<Value>().await.unwrap(), stopped);
    let fresh = post(&http, "start", &item)
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert_ne!(fresh["taskId"], task);
    assert_eq!(post(&http, "cancel", &stop).await.unwrap().status(), 400);
    let wait = post(
        &http,
        "status",
        &read(&item, fresh["taskId"].as_str().unwrap(), 0),
    );
    tokio::pin!(wait);
    assert!(
        tokio::time::timeout(Duration::from_millis(50), &mut wait)
            .await
            .is_err()
    );
    owner.component_remove("tasks").unwrap();
    let reinstalled = install(&all);
    assert_ne!(reinstalled["generation"], item["generation"]);
    assert_eq!(wait.await.unwrap().status(), 400);
    assert_eq!(post(&http, "start", &item).await.unwrap().status(), 400);
    check_task_revocation(server, &http, &reinstalled).await;
    owner.component_remove("tasks").unwrap();
}

async fn check_task_revocation(
    server: &HttpServer,
    http: &reqwest::Client,
    item: &serde_json::Value,
) {
    use serde_json::{Value, json};
    use std::time::Duration;
    let url = format!("http://{}/api/v1/components/mobile/tasks", server.address());
    let start = || {
        http.post(format!("{url}/start"))
            .header("x-rpi-web", "1")
            .json(item)
            .send()
    };
    let started = start().await.unwrap().json::<Value>().await.unwrap();
    let wait = http
        .post(format!("{url}/status"))
        .header("x-rpi-web", "1")
        .json(&json!({"item":item,"taskId":started["taskId"],"after":0}))
        .send();
    tokio::pin!(wait);
    assert!(
        tokio::time::timeout(Duration::from_millis(50), &mut wait)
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
    assert!(wait.await.unwrap().status().is_client_error());
    assert!(start().await.unwrap().status().is_client_error());
    sharing
        .set_scope(work_node_service::CollaborationScope::default())
        .unwrap();
}

fn install_audit(owner: &LocalWorkspace, grants: &[&str]) -> serde_json::Value {
    use serde_json::json;
    let items: Vec<_> = ["audit.status", "audit.start", "audit.cancel"]
        .iter()
        .map(|id| {
            json!({"id":id,"slot":"mobile.settings.sections","title":"Check","operation":"audit"})
        })
        .collect();
    let request = work_component_api::mobile::install_request(
        "tasks",
        "1.0.0",
        json!({"schemaVersion":1,"items":items}).to_string(),
        &grants.iter().map(ToString::to_string).collect(),
    )
    .unwrap();
    owner.component_install(request).unwrap();
    let item = owner.mobile_catalog().unwrap().items.remove(0);
    assert_eq!(item.operation, "show");
    assert!(owner.mobile_invoke(item.clone()).unwrap().matches(&item));
    json!(item)
}

async fn task_clients(base: &str) -> (reqwest::Client, reqwest::Client) {
    use serde_json::json;
    let client = || {
        reqwest::Client::builder()
            .cookie_store(true)
            .build()
            .unwrap()
    };
    let (http, other) = (client(), client());
    let status = http
        .post(format!("{base}/components/mobile/tasks/status"))
        .header("x-rpi-web", "1")
        .json(&json!({}))
        .send()
        .await
        .unwrap();
    assert_eq!(status.status(), 401);
    for browser in [&http, &other] {
        let response = browser
            .post(format!("{base}/auth"))
            .header("x-rpi-web", "1")
            .json(&json!({"password":"fixture-only"}))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 200);
    }
    (http, other)
}

async fn check_task_grants(owner: &LocalWorkspace, base: &str, http: &reqwest::Client) {
    use serde_json::{Value, json};
    let post = |client: &reqwest::Client, action: &str, body: &Value| {
        client
            .post(format!("{base}/components/mobile/tasks/{action}"))
            .header("x-rpi-web", "1")
            .json(body)
            .send()
    };
    let install = |grants: &[&str]| install_audit(owner, grants);
    let status = install(&["audit.status"]);
    let read =
        |item: &Value, id: &str, after: usize| json!({"item":item,"taskId":id,"after":after});
    assert_eq!(
        post(http, "status", &read(&status, "", 0))
            .await
            .unwrap()
            .json::<Value>()
            .await
            .unwrap()["state"],
        "idle"
    );
    assert_eq!(post(http, "start", &status).await.unwrap().status(), 400);
    owner.component_remove("tasks").unwrap();
    let partial = install(&["audit.status", "audit.start"]);
    let started = post(http, "start", &partial)
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    let cancel = |item: &Value, start: &Value| json!({"item":item,"taskId":start["taskId"]});
    assert_eq!(
        post(http, "cancel", &cancel(&partial, &started))
            .await
            .unwrap()
            .status(),
        400
    );
    let mut result = started;
    for after in 0..2 {
        let query = read(&partial, result["taskId"].as_str().unwrap(), after);
        result = post(http, "status", &query)
            .await
            .unwrap()
            .json::<Value>()
            .await
            .unwrap();
        if result["state"] == "completed" {
            break;
        }
    }
    assert_eq!(result["completed"], 2);
    assert_eq!(result["state"], "completed");
    owner.component_remove("tasks").unwrap();
}

async fn check_mobile_reviews(server: &HttpServer, owner: &LocalWorkspace) {
    use serde_json::{Value, json};
    let base = format!("http://{}/api/v1", server.address());
    let (client, other) = task_clients(&base).await;
    let path = format!("{base}/components/mobile/reviews");
    let post = |body: Value| {
        client
            .post(&path)
            .header("x-rpi-web", "1")
            .json(&body)
            .send()
    };
    assert_eq!(
        post(json!({"operation":"install","plugin":"sample","approve":true}))
            .await
            .unwrap()
            .status(),
        400
    );
    let ask = post(json!({"operation":"install","plugin":"sample"}))
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(ask["state"], "pending");
    let url = format!("{path}/{}", ask["reviewId"].as_str().unwrap());
    assert_eq!(other.get(&url).send().await.unwrap().status(), 400);
    assert!(
        !client
            .post(&url)
            .header("x-rpi-web", "1")
            .json(&json!({"approve":true}))
            .send()
            .await
            .unwrap()
            .status()
            .is_success()
    );
    let host = owner.component_host();
    let mut pending = host.pending_reviews().unwrap();
    assert_eq!(pending.len(), 1);
    let waiting = pending.remove(0);
    let mut review = waiting
        .preview_install(
            "sample",
            "1.0.0",
            include_str!("../../../../examples/mobile-actions/mobile.json").into(),
        )
        .unwrap();
    review.toggle_install_item("workspace.cards").unwrap();
    host.approve_review(&review).unwrap();
    let state = client
        .get(&url)
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(state["state"], "approved");
    let item = owner.mobile_catalog().unwrap().items.remove(0);
    let remove = json!({"operation":"remove","plugin":"sample","sha256":item.sha256,"generation":item.generation,"items":[]});
    assert_eq!(post(remove).await.unwrap().status(), 200);
    let pending = host.pending_reviews().unwrap().remove(0);
    host.reject_review(&pending).unwrap();
    assert!(host.mobile_invoke(item).is_ok());
    owner.component_remove("sample").unwrap();
}

async fn check_mobile_visibility(server: &HttpServer, owner: &LocalWorkspace) {
    use serde_json::{Value, json};
    let base = format!("http://{}/api/v1", server.address());
    let url = format!("{base}/components/mobile/visibility");
    let (publisher, reader) = task_clients(&base).await;
    owner.component_install(declarative_package()).unwrap();
    let item = owner.mobile_catalog().unwrap().items.remove(0);
    let pin = json!({"generation":item.generation});
    let read = |client: &reqwest::Client, body: &Value| {
        client
            .post(format!("{url}/read"))
            .header("x-rpi-web", "1")
            .json(body)
            .send()
    };
    let publish = |body: &Value| {
        publisher
            .post(format!("{url}/publish"))
            .header("x-rpi-web", "1")
            .json(body)
            .send()
    };
    assert_eq!(
        read(&reqwest::Client::new(), &pin).await.unwrap().status(),
        401
    );
    let response = read(&publisher, &pin).await.unwrap();
    assert_eq!(response.headers()["cache-control"], "no-store");
    let mut draft = response.json::<Value>().await.unwrap();
    assert_eq!(draft["items"], json!([]));
    let entry = json!({"plugin":item.plugin, "id":item.id, "sha256":item.sha256, "visible":false});
    draft["items"] = json!([entry]);
    check_bad_visibility(&publisher, &url, &draft).await;
    let saved = publish(&draft)
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert_ne!(saved["revision"], draft["revision"]);
    assert_eq!(saved["items"], draft["items"]);
    assert_eq!(publish(&draft).await.unwrap().status(), 409);
    assert_eq!(
        read(&reader, &pin)
            .await
            .unwrap()
            .json::<Value>()
            .await
            .unwrap(),
        saved
    );
    assert!(owner.mobile_invoke(item.clone()).is_ok());
    let host = owner.component_host();
    let pending = host
        .read_mobile_visibility(serde_json::from_value(pin.clone()).unwrap())
        .unwrap();
    assert_eq!(
        publisher
            .delete(format!("{base}/auth"))
            .header("x-rpi-web", "1")
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    assert_eq!(publish(&saved).await.unwrap().status(), 401);
    assert_eq!(
        reader
            .post(format!("{url}/publish"))
            .header("x-rpi-web", "1")
            .json(&saved)
            .send()
            .await
            .unwrap()
            .status(),
        409
    );
    let retired = serde_json::to_value(host.finish_mobile_visibility(pending).unwrap()).unwrap();
    assert_eq!(retired["items"], json!([]));
    assert_ne!(retired["revision"], saved["revision"]);
    check_visibility_reinstall(owner, &reader, &url, &retired).await;
}

async fn check_visibility_reinstall(
    owner: &LocalWorkspace,
    reader: &reqwest::Client,
    url: &str,
    retired: &serde_json::Value,
) {
    use serde_json::{Value, json};
    let item = owner.mobile_catalog().unwrap().items.remove(0);
    let host = owner.component_host();
    let pin = json!({"generation":item.generation});
    let read = |client: &reqwest::Client, body: &Value| {
        client
            .post(format!("{url}/read"))
            .header("x-rpi-web", "1")
            .json(body)
            .send()
    };
    let mut draft = read(reader, &pin)
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(&draft, retired);
    draft["items"] =
        json!([{"plugin":item.plugin,"id":item.id,"sha256":item.sha256,"visible":true}]);
    assert_eq!(
        reader
            .post(format!("{url}/publish"))
            .header("x-rpi-web", "1")
            .json(&draft)
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    let pending = host
        .read_mobile_visibility(serde_json::from_value(pin.clone()).unwrap())
        .unwrap();
    owner.component_remove(&item.plugin).unwrap();
    owner.component_install(declarative_package()).unwrap();
    assert!(host.finish_mobile_visibility(pending).is_none());
    assert_eq!(read(reader, &pin).await.unwrap().status(), 409);
    let fresh = owner.mobile_catalog().unwrap().items.remove(0);
    let after = read(reader, &json!({"generation":fresh.generation}))
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(after["items"], json!([]));
    owner.component_remove(&item.plugin).unwrap();
}

async fn check_bad_visibility(client: &reqwest::Client, url: &str, draft: &serde_json::Value) {
    use serde_json::json;
    let post = |raw: String| {
        client
            .post(format!("{url}/publish"))
            .header("x-rpi-web", "1")
            .body(raw)
            .send()
    };
    for (key, value) in [
        ("text", json!("body")),
        ("account", json!("x")),
        ("visible", json!(1)),
        ("visible", json!("false")),
        ("config", json!({})),
    ] {
        let mut bad = draft.clone();
        bad["items"][0][key] = value;
        assert_eq!(post(bad.to_string()).await.unwrap().status(), 400);
    }
    for (key, value) in [("id", "context"), ("plugin", "other"), ("sha256", "other")] {
        let mut bad = draft.clone();
        bad["items"][0][key] = json!(value);
        assert_eq!(post(bad.to_string()).await.unwrap().status(), 409);
    }
    let mut duplicate = draft.clone();
    duplicate["items"] = json!([draft["items"][0], draft["items"][0]]);
    assert_eq!(post(duplicate.to_string()).await.unwrap().status(), 409);
    let repeated = draft
        .to_string()
        .replace("\"visible\":", "\"visible\":true,\"visible\":");
    assert_eq!(post(repeated).await.unwrap().status(), 400);
    assert_eq!(
        post(format!("{}{draft}", " ".repeat(24_576)))
            .await
            .unwrap()
            .status(),
        400
    );
}

async fn check_mobile_board(server: &HttpServer, owner: &LocalWorkspace, http: &reqwest::Client) {
    use serde_json::{Value, json};
    let base = format!("http://{}/api/v1", server.address());
    let invoke = |body: &Value| {
        http.post(format!("{base}/components/mobile/invoke"))
            .header("x-rpi-web", "1")
            .json(body)
            .send()
    };
    let install = |op: &str| {
        let mut doc: Value = serde_json::from_str(include_str!(
            "../../../../examples/mobile-actions/board.json"
        ))
        .unwrap();
        if op == "show" {
            doc["items"][0]["operation"] = json!(op);
            doc["items"][0]["text"] = json!("ordinary");
        }
        let grants = [work_component_api::mobile::TASK_BOARD.to_owned()]
            .into_iter()
            .collect();
        owner
            .component_install(
                work_component_api::mobile::install_request(
                    "board-test",
                    "1.0.0",
                    doc.to_string(),
                    &grants,
                )
                .unwrap(),
            )
            .unwrap();
        let item = owner
            .mobile_catalog()
            .unwrap()
            .items
            .into_iter()
            .find(|i| i.plugin == "board-test")
            .unwrap();
        assert_eq!(item.operation, "show");
        json!(item)
    };
    let item = install("board");
    let legacy = invoke(&item).await.unwrap().json::<Value>().await.unwrap();
    assert_eq!(legacy["item"], item);
    let mut typed = item.clone();
    typed["operation"] = json!("board");
    let reply = invoke(&typed).await.unwrap();
    assert_eq!(reply.headers()["cache-control"], "no-store");
    assert_eq!(reply.json::<Value>().await.unwrap(), legacy);
    let mut forged = typed.clone();
    forged["sessionId"] = json!("other");
    assert_eq!(invoke(&forged).await.unwrap().status(), 400);
    owner.component_remove("board-test").unwrap();
    assert_eq!(invoke(&typed).await.unwrap().status(), 400);
    let replacement = install("board");
    assert_ne!(item["generation"], replacement["generation"]);
    assert_eq!(invoke(&typed).await.unwrap().status(), 400);
    owner.component_remove("board-test").unwrap();
    let mut plain = install("show");
    assert_eq!(
        invoke(&plain).await.unwrap().json::<Value>().await.unwrap()["text"],
        "ordinary"
    );
    plain["operation"] = json!("board");
    assert_eq!(invoke(&plain).await.unwrap().status(), 400);
    owner.component_remove("board-test").unwrap();
}
