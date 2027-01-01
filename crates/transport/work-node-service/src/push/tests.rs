use super::*;
use crate::push::Relay;
use serde_json::json;

fn row() -> SessionSummary {
    serde_json::from_value(json!({"sessionId":"s","projectId":"p","status":"running","createdAt":1,"updatedAt":1,"lastSeq":5})).unwrap()
}

#[test]
fn requires_new_main_settlement_and_never_replays_old_results() {
    let mut row = row();
    let running = Cursor::from(&row, "p");
    row.last_seq += 1;
    row.status = "ready".into();
    for (outcome, kind) in [
        ("completed", Some(Kind::Completed)),
        ("failed", Some(Kind::Failed)),
        ("interrupted", Some(Kind::Failed)),
        ("cancelled", None),
        ("unknown", None),
    ] {
        row.latest_settlement = Some(json!({"runId":"one","seq":6,"outcome":outcome}));
        let settled = Cursor::from(&row, "p");
        assert_eq!(settled.change(&running, &row), kind);
        assert_eq!(settled.change(&settled, &row), None);
        assert_eq!(settled.change(&Cursor::from(&row, "foreign"), &row), None);
    }
    for invalid in [json!({"seq":5}), json!({"seq":7}), json!({"lane":"child"})] {
        let mut value = invalid;
        value["outcome"] = json!("completed");
        row.latest_settlement = Some(value);
        assert_eq!(Cursor::from(&row, "p").change(&running, &row), None);
    }
    row.latest_settlement = Some(json!({"outcome":"completed"}));
    row.archived = true;
    assert_eq!(Cursor::from(&row, "p").change(&running, &row), None);
}

#[test]
fn classify_dialog_transitions_without_using_text() {
    let mut row = row();
    let running = Cursor::from(&row, "p");
    row.activity = Some(SessionActivity::AwaitingApproval);
    let waiting = Cursor::from(&row, "p");
    assert_eq!(waiting.change(&running, &row), Some(Kind::Approval));
    assert_eq!(waiting.change(&waiting, &row), None);
    for (purpose, kind) in [("permission", Kind::Approval), ("question", Kind::Question)] {
        let dialog = serde_json::from_value(
            json!({"requestId":"r","ui":{"purpose":purpose,"question":"synthetic"}}),
        )
        .unwrap();
        assert_eq!(dialog_kind(&dialog), kind);
    }
}

#[test]
fn reject_unsafe_relay_urls_and_untrusted_registration_fields() {
    let cert = rcgen::generate_simple_self_signed(vec!["localhost".into()]).unwrap();
    let relay = |origin| Relay::new(origin, "a".repeat(64), cert.cert.der().to_vec());
    for origin in [
        "http://localhost",
        "https://user@localhost",
        "https://localhost/path",
        "https://localhost/?q=1",
    ] {
        assert!(relay(origin).is_none());
    }
    assert_eq!(
        relay("https://localhost:8443").unwrap().resolve_ttl,
        Duration::from_secs(900)
    );
    let mut raw = json!({"provider":"apns","token":"a".repeat(64),"kinds":["question"]});
    let device = serde_json::from_value::<Registration>(raw.clone()).unwrap();
    assert!(device.valid() && !device.sound && device.muted_project_ids.is_empty());
    raw["principal"] = json!("foreign");
    assert!(serde_json::from_value::<Registration>(raw.clone()).is_err());
    raw.as_object_mut().unwrap().remove("principal");
    raw["token"] = json!("x".repeat(64));
    assert!(!serde_json::from_value::<Registration>(raw).unwrap().valid());
}

#[test]
fn notification_targets_are_bounded_and_invalidated_by_inventory() {
    let mut row = row();
    let mut targets = Targets::default();
    let target = || Target {
        session_id: "s".into(),
        project_id: "p".into(),
    };
    let ttl = Duration::from_secs(60);
    for index in 0..=MAX_TARGETS {
        targets.record(index.to_string(), target(), ttl);
    }
    assert_eq!(targets.0.len(), MAX_TARGETS);
    assert!(targets.lookup("0").is_none());
    let mut tracker = Tracker::default();
    tracker.0.insert("s".into(), Cursor::from(&row, "p"));
    targets.retain_current(&tracker);
    assert!(targets.lookup("1").is_some());
    tracker.0.insert("s".into(), Cursor::from(&row, "moved"));
    targets.retain_current(&tracker);
    assert!(targets.0.is_empty());

    targets.record("archived".into(), target(), ttl);
    row.archived = true;
    tracker.0.insert("s".into(), Cursor::from(&row, "p"));
    targets.retain_current(&tracker);
    assert!(targets.0.is_empty());
    targets.record("missing".into(), target(), ttl);
    targets.retain_current(&Tracker::default());
    assert!(targets.0.is_empty());
}
