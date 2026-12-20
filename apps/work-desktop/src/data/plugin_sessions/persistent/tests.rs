use super::*;

#[test]
fn atomic_revision_and_isolated_recovery() {
    let tmp = tempfile::tempdir().unwrap();
    let open = |plugin, project| Store::open(tmp.path(), plugin, project, "root").unwrap();
    let call = |name: &str, args| {
        Op::parse(&format!("desktop.{name}"), args)
            .unwrap()
            .state(&open("a", "one"))
    };
    assert_eq!(
        call("state.set", json!({"key":"k","value":true,"revision":0})).unwrap()["revision"],
        1
    );
    assert!(
        call(
            "state.transaction",
            json!({"revision":0,"values":{"k":false}})
        )
        .is_err()
    );
    assert_eq!(
        call("state.get", json!({"key":"k"})).unwrap()["value"],
        true
    );
    call(
        "state.transaction",
        json!({"revision":1,"values":{"n":7},"remove":["k"]}),
    )
    .unwrap();
    assert_eq!(
        call("state.get", json!({"key":"k"})).unwrap()["found"],
        false
    );
    assert_eq!(call("state.get", json!({"key":"n"})).unwrap()["value"], 7);
    call(
        "checkpoints.save",
        json!({"revision":2,"key":"n","value":{"offset":9}}),
    )
    .unwrap();
    assert_eq!(
        call("checkpoints.restore", json!({"key":"n"})).unwrap()["value"]["offset"],
        9
    );
    for foreign in [open("b", "one"), open("a", "two")] {
        assert_eq!(
            foreign.transact(false, |s| Ok(s.get("n", true))).unwrap()["found"],
            false
        );
    }
    assert!(
        Op::parse(
            "desktop.state.transaction",
            json!({"revision":0,"values":{"k":true},"remove":["k"]})
        )
        .is_err()
    );
    assert!(Op::parse("desktop.jobs.create",json!({"requestId":uuid::Uuid::new_v4().to_string(),"task":{"kind":"suite","suite":"git","args":["push"]}})).is_err());
    assert!(Op::parse("desktop.jobs.get", json!({"id":"other","project":"other"})).is_err());
}

#[test]
fn interrupted_job_identity_is_not_replayed_after_reopening() {
    let tmp = tempfile::tempdir().unwrap();
    let open = || Store::open(tmp.path(), "a", "one", "root").unwrap();
    let task = Task::Suite { suite: Suite::Git };
    let key = uuid::Uuid::new_v4().to_string();
    let (job, lease) = Job::reserve(&open(), task.clone(), &key, None).unwrap();
    assert!(lease.is_some());
    assert!(Job::reserve(&open(), task.clone(), "another", None).is_err());
    assert!(Job::reserve(&open(), Task::Suite { suite: Suite::Npm }, &key, None).is_err());
    assert!(
        Job::reserve(&open(), task.clone(), &key, None)
            .unwrap()
            .1
            .is_none()
    );
    drop(lease);
    let (recovered, duplicate) = Job::reserve(&open(), task.clone(), &key, None).unwrap();
    assert!(duplicate.is_none());
    assert!(recovered.status == Status::Interrupted);
    let (resumed, _lock) = Job::reserve(&open(), task.clone(), &job.id, Some(1)).unwrap();
    assert_eq!(resumed.view(false)["attempt"], 2);
    assert!(Job::reserve(&open(), task, &job.id, Some(1)).is_err());
}

#[tokio::test]
#[ignore = "run with tests/e2e/plugin-jobs.py and the actual desktop binary"]
async fn live_worker_recovery() {
    use work_host::plugins::{Store as Registry, background::Supervisor};
    let registry = Registry::load().unwrap();
    let record = registry
        .records()
        .iter()
        .find(|r| r.manifest.id == "example.monitor")
        .unwrap();
    let supervisor = Supervisor::start_fixture(
        std::env::var_os("WORKER_DESKTOP").unwrap().into(),
        env!("CARGO_PKG_VERSION"),
    )
    .unwrap();
    let call = |name: &str, args: Value| {
        let capability = format!("desktop.jobs.{name}");
        let op = Op::parse(&capability, args)?;
        op.run(Access {
            project_worker: None,
            changed: tokio::sync::watch::channel(()).1,
            limits: None,
            revision: registry.revision,
            plugin: record.manifest.id.clone(),
            digest: record.sha256.clone(),
            project: "fixture-project".into(),
            root: std::env::current_dir()
                .unwrap()
                .to_string_lossy()
                .into_owned(),
            worker: Some(supervisor.client.clone()),
            capability,
        })
    };
    let create = || {
        call("create",json!({"requestId":"a9231c4a-67d2-4fa5-a224-600ed58c9759","task":{"kind":"worker","input":8}})).unwrap()
    };
    let receipt = create();
    let id = receipt["id"].as_str().unwrap();
    let get = || call("get", json!({"id":id}));
    let wait = |field: &'static str, value: Value| async move {
        for _ in 0..120 {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            if let Ok(detail) = get()
                && detail[field] == value
            {
                return detail;
            }
        }
        panic!("Expected {field}={value}, got {:?}", get());
    };
    let resume = |attempt| {
        call(
            "resume",
            json!({"id":id,"attempt":attempt,"task":{"kind":"worker","input":8}}),
        )
    };
    match std::env::var("WORKER_PHASE").unwrap().as_str() {
        "interrupt" => {
            assert_eq!(receipt["status"], "running");
            wait("checkpoint", json!(2)).await;
            // This dedicated test host exits without running destructors.
            std::process::exit(73);
        }
        "recover" => {
            assert_eq!(receipt["status"], "interrupted");
            assert!(get().unwrap()["checkpoint"].as_u64().unwrap() >= 2);
            assert_eq!(resume(1).unwrap()["attempt"], 2);
            wait("checkpoint", json!(5)).await;
            call("cancel", json!({"id":id})).unwrap();
            wait("status", json!("cancelled")).await;
            assert!(resume(1).is_err());
            assert_eq!(resume(2).unwrap()["attempt"], 3);
            let completed = wait("status", json!("completed")).await;
            assert_eq!(completed["result"], 8);
            assert!(resume(3).is_err());
        }
        "reopen" => {
            assert_eq!(receipt["status"], "completed");
            assert_eq!(receipt["attempt"], 3);
            assert_eq!(get().unwrap()["result"], 8);
            assert_eq!(
                call("list", json!({})).unwrap()["jobs"]
                    .as_array()
                    .unwrap()
                    .len(),
                1
            );
            let command=call("create",json!({"requestId":uuid::Uuid::new_v4().to_string(),"task":{"kind":"suite","suite":"git"}})).unwrap();
            let job_status = |job: &Value| call("get", json!({"id":job["id"]}));
            tokio::time::timeout(std::time::Duration::from_secs(5), async {
                loop {
                    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                    if let Ok(job) = job_status(&command)
                        && job["status"] != "running"
                    {
                        assert_eq!(job["result"]["code"], 0);
                        assert_eq!(job["status"], "completed");
                        break;
                    }
                }
            })
            .await
            .unwrap();
            let task=call("create",json!({"requestId":uuid::Uuid::new_v4().to_string(),"task":{"kind":"worker","input":60}})).unwrap();
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
            assert_eq!(job_status(&task).unwrap()["status"], "running");
            Registry::revoke_inspector_grants(record).unwrap();
            assert!(job_status(&task).is_err());
            let state = Store::open(
                &work_client::native_config_directory().unwrap(),
                &record.sha256,
                "fixture-project",
                std::env::current_dir().unwrap().to_str().unwrap(),
            )
            .unwrap();
            tokio::time::timeout(std::time::Duration::from_secs(5), async {
                loop {
                    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                    if let Ok(job) = state.transact(false, |s| {
                        Ok(s.job(task["id"].as_str().unwrap())?.view(true))
                    }) && job["status"] != "running"
                    {
                        assert_eq!(job["status"], "interrupted");
                        assert!(job["result"].is_null());
                        break;
                    }
                }
            })
            .await
            .unwrap();
        }
        _ => panic!(),
    }
}
