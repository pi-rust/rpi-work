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
    let (resumed, _lock) = Job::reserve(&open(), task.clone(), &job.id, Some((1, false))).unwrap();
    assert_eq!(resumed.view(false)["attempt"], 2);
    assert!(Job::reserve(&open(), task, &job.id, Some((1, false))).is_err());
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
    let access = |name: &str| {
        let capability = format!("desktop.jobs.{name}");
        Access {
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
        }
    };
    let call = |name: &str, args: Value| {
        let scope = access(name);
        Op::parse(&scope.capability, args)?.run(scope)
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
            wait("checkpoint", json!(4)).await;
            assert_eq!(call("pause", json!({"id":id})).unwrap()["requested"], true);
            let paused = wait("status", json!("paused")).await;
            let mut progress = super::super::feed::Feed::jobs(access("subscribe"), id.into());
            let event =
                tokio::time::timeout(std::time::Duration::from_secs(2), progress.receiver.recv())
                    .await
                    .unwrap()
                    .unwrap();
            assert_eq!(event["job"]["status"], "paused");
            assert!(event["job"].get("task").is_none());
            drop(progress);
            assert!(paused["steps"].as_u64().unwrap() >= 4);
            assert_eq!(resume(2).unwrap()["attempt"], 3);
            wait("checkpoint", json!(6)).await;
            call("cancel", json!({"id":id})).unwrap();
            wait("status", json!("cancelled")).await;
            assert!(resume(1).is_err());
            let retry = call(
                "retry",
                json!({"id":id,"attempt":3,"task":{"kind":"worker","input":8}}),
            )
            .unwrap();
            assert_eq!(retry["attempt"], 4);
            assert_eq!(retry["steps"], 0);
            let completed = wait("status", json!("completed")).await;
            assert_eq!(completed["result"], 8);
            assert!(resume(3).is_err());
        }
        "reopen" => {
            assert_eq!(receipt["status"], "completed");
            assert_eq!(receipt["attempt"], 4);
            assert_eq!(get().unwrap()["result"], 8);
            assert_eq!(
                call("list", json!({})).unwrap()["jobs"]
                    .as_array()
                    .unwrap()
                    .len(),
                1
            );
            let previous = call("archive", json!({"id":id})).unwrap();
            assert_eq!(previous["archived"], true);
            call("delete", json!({"id":id})).unwrap();
            assert!(get().is_err());
            assert_eq!(create()["id"], id);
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

#[test]
fn automatic_retention_survives_restart_and_upgrade_without_replaying() {
    let tmp = tempfile::tempdir().unwrap();
    let open = |digest| Store::open(tmp.path(), digest, "one", "root").unwrap();
    let old = open("a");
    let task = Task::Worker {
        input: json!({"data":"private"}),
    };
    let mut first = String::new();
    for i in 0..129 {
        let (job, lease) = Job::reserve(&old, task.clone(), &format!("key-{i}"), None).unwrap();
        if i == 0 {
            first = job.id.clone();
        }
        assert!(lease.is_some());
        old.transact(true, |state| {
            state.job(&job.id)?.status = Status::Completed;
            Ok(())
        })
        .unwrap();
    }
    assert_eq!(
        Op::List {}.state(&old).unwrap()["jobs"]
            .as_array()
            .unwrap()
            .len(),
        97
    );
    let (same, lease) = Job::reserve(&open("a"), task.clone(), "key-0", None).unwrap();
    assert!(lease.is_none() && same.archived);
    assert_eq!(same.id, first);
    assert!(Job::reserve(&old, Task::Suite { suite: Suite::Git }, "key-0", None).is_err());
    let (running, lease) = Job::reserve(&old, task.clone(), "unfinished", None).unwrap();
    assert!(
        Op::Delete {
            id: running.id.clone()
        }
        .state(&old)
        .is_err()
    );
    assert!(old.copy_into(&open("b"), &BTreeMap::new()).is_err());
    drop(lease);
    let before = Op::Prune { keep: 1 }.state(&old).unwrap();
    assert_eq!(before["removed"], 96);
    let settings = serde_json::from_value(
        json!({"limit":{"type":"integer","label":"Depth","min":0,"max":3,"default":0}}),
    )
    .unwrap();
    old.transact(true, |s| {
        s.config.insert("limit".into(), json!(2));
        s.config.insert("unknown".into(), json!(true));
        Ok(())
    })
    .unwrap();
    Op::Save {
        key: "last".into(),
        value: json!(123),
        revision: 0,
    }
    .state(&old)
    .unwrap();
    let new = open("b");
    assert_eq!(old.copy_into(&new, &settings).unwrap(), 1);
    assert!(old.copy_into(&new, &settings).is_err());
    assert_eq!(
        Op::Restore { key: "last".into() }.state(&new).unwrap()["value"],
        123
    );
    assert_eq!(
        Op::Progress {
            id: running.id.clone()
        }
        .state(&new)
        .unwrap()["status"],
        "interrupted"
    );
    let (retired, lease) = Job::reserve(&new, task, "key-0", None).unwrap();
    assert!(lease.is_none() && retired.archived);
    assert_eq!(retired.id, first);
    assert_eq!(
        Op::Archive {
            id: running.id.clone()
        }
        .state(&new)
        .unwrap()["archived"],
        true
    );
    Op::Delete {
        id: running.id.clone(),
    }
    .state(&new)
    .unwrap();
    assert!(
        Op::Job {
            id: running.id.clone()
        }
        .state(&new)
        .is_err()
    );
    assert!(Op::Job { id: running.id }.state(&old).is_ok());
}
