use super::{Command, Fixture, Store, install, json};

pub(super) async fn process_metrics(fixture: &mut Fixture) {
    let id = "sampled";
    fixture.store = install(
        id,
        "onDemand",
        &["background.run"],
        r"
        work.on('message', () => {
            const until = Date.now()+200
            while (Date.now() < until) {}
            return 'done'
        })
    ",
    );
    let cold = fixture.invoke(id, Command::Metrics).await.unwrap();
    assert_eq!(cold["processUsage"], json!({"status":"NotRunning"}));
    assert_eq!(cold["calls"], 0);
    assert_eq!(
        fixture.invoke(id, Command::Status).await.unwrap()["running"],
        false
    );
    fixture.invoke(id, Command::Start).await.unwrap();
    let before = fixture.invoke(id, Command::Metrics).await.unwrap();
    assert_eq!(
        fixture
            .invoke(id, Command::Message(json!(null)))
            .await
            .unwrap(),
        "done"
    );
    let mut after = fixture.invoke(id, Command::Metrics).await.unwrap();
    let usage = after
        .as_object_mut()
        .unwrap()
        .remove("processUsage")
        .unwrap();
    assert_eq!(usage["status"], "Ready");
    let cpu = usage["cpuTimeUs"].as_u64().unwrap();
    assert!(cpu > before["processUsage"]["cpuTimeUs"].as_u64().unwrap());
    let resident = usage["residentBytes"].as_u64().unwrap();
    assert!(resident > 0);
    assert_eq!(
        usage,
        json!({"status":"Ready","cpuTimeUs":cpu,"residentBytes":resident})
    );
    let panel = Command::from_panel("desktop.runtime.metrics", json!({})).unwrap();
    assert_eq!(fixture.invoke(id, panel).await.unwrap(), after);
    assert!(Command::from_panel("desktop.runtime.metrics", json!({"pid":1})).is_err());
    assert!(Command::from_panel("desktop.runtime.processUsage", json!({})).is_err());
    fixture.invoke(id, Command::Stop).await.unwrap();
    assert_eq!(
        fixture.invoke(id, Command::Metrics).await.unwrap()["processUsage"],
        cold["processUsage"]
    );

    fixture.invoke(id, Command::Start).await.unwrap();
    let record = fixture.record(id).clone();
    let stale = fixture
        .supervisor
        .client
        .invoke_if(
            id,
            fixture.store.revision,
            &record.sha256,
            Command::Metrics,
            {
                let old = record.clone();
                move || Store::revoke_inspector_grants(&old).map(drop)
            },
        )
        .await;
    assert!(stale.is_err());
    fixture.store = Store::load().unwrap();
    assert!(fixture.invoke(id, Command::Metrics).await.is_err());
}
