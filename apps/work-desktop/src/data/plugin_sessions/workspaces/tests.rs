use super::*;
use std::{fs, future::ready, path::Path, sync::Arc};

async fn init(root: &Path) {
    git::text(root, &["init", "-q"]).await.unwrap();
    for (key, value) in [
        ("user.name", "test"),
        ("user.email", "test@example.invalid"),
        ("core.autocrlf", "false"),
    ] {
        git::text(root, &["config", key, value]).await.unwrap();
    }
    fs::write(root.join("file.txt"), "base\n").unwrap();
    fs::write(root.join(".gitignore"), "ignored\n").unwrap();
    commit(root).await;
}
async fn commit(root: &Path) {
    git::text(root, &["add", "-A"]).await.unwrap();
    git::text(root, &["commit", "-qm", "revision"])
        .await
        .unwrap();
}

#[test]
fn typed_operations_reject_paths_refs_and_unknown_fields() {
    let id = uuid::Uuid::new_v4().to_string();
    for (action, args) in [
        ("create", json!({"base":"-b"})),
        ("create", json!({"path":"../other"})),
        ("inspect", json!({"workspace":"../other"})),
        ("session", json!({"workspace":id,"tools":"develop"})),
        ("diff", json!({"workspace":id,"path":".env"})),
        ("apply", json!({"workspace":id,"patch":"custom"})),
        (
            "merge",
            json!({"workspace":id,"commit":"main","expectedHead":"main"}),
        ),
        ("remove", json!({"workspace":id,"force":true})),
        ("list", json!({"projectId":"foreign"})),
    ] {
        assert!(Operation::parse(&format!("desktop.workspaces.{action}"), args).is_err());
    }
}

async fn check_linked_project(owner: &Owner, client: &WorkspaceClient, path: &Path, id: &str) {
    assert_eq!(git::sibling(path).unwrap(), format!("../workrpi-{id}"));
    let registered = client
        .create_project("linked", path.to_str(), false)
        .await
        .unwrap();
    assert_eq!(registered.path, store::project_path(path).unwrap());
    assert!(owner.remove(client, id, ready(Ok(()))).await.is_err());
    client.remove_project(&registered.id).await.unwrap();
}

#[tokio::test]
async fn isolation_diff_apply_merge_and_safe_removal() {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    let root = base.join("project with spaces");
    fs::create_dir(&root).unwrap();
    init(&root).await;
    let client = WorkspaceClient::Local(Arc::new(
        work_client::LocalWorkspace::with_session_dir(
            std::env::current_exe().unwrap(),
            base.join("node"),
            Some(base.join("sessions")),
        )
        .unwrap(),
    ));
    let open = |digest| Owner::open(&base, root.to_str().unwrap(), "project", digest);
    let owner = open("a").await.unwrap();
    let origin = git::head(&root).await.unwrap();
    assert!(
        owner
            .create(None, ready(Err("revoked".into())))
            .await
            .is_err()
    );
    assert!(owner.ids().unwrap().is_empty());
    let created = owner
        .create(Some(origin.clone()), ready(Ok(())))
        .await
        .unwrap();
    let id = created["workspace"].as_str().unwrap();
    let path = owner.path(id).unwrap();
    check_linked_project(&owner, &client, &path, id).await;
    assert!(open("a").await.is_err());
    assert!(open("b").await.unwrap().verify(id).await.is_err());
    drop(owner);
    let owner = open("a").await.unwrap();
    assert_eq!(owner.ids().unwrap(), [id]);
    let diff = || Operation::Diff {
        workspace: id.into(),
        offset: 0,
    };
    fs::write(path.join("file.txt"), "updated\n").unwrap();
    fs::write(path.join("extra.txt"), "extra\n").unwrap();
    fs::write(path.join(".env"), "private").unwrap();
    assert!(owner.deliver(diff(), ready(Ok(()))).await.is_err());
    fs::remove_file(path.join(".env")).unwrap();
    let page = owner.deliver(diff(), ready(Ok(()))).await.unwrap();
    assert!(page["content"].as_str().unwrap().contains("extra.txt"));
    assert!(owner.remove(&client, id, ready(Ok(()))).await.is_err());
    let apply = || Operation::Apply {
        workspace: id.into(),
        expected_head: origin.clone(),
        sha256: page["sha256"].as_str().unwrap().into(),
    };
    fs::write(path.join("extra.txt"), "changed after review").unwrap();
    assert!(owner.deliver(apply(), ready(Ok(()))).await.is_err());
    fs::write(path.join("extra.txt"), "extra\n").unwrap();
    assert!(
        owner
            .deliver(apply(), ready(Err("revoked".into())))
            .await
            .is_err()
    );
    assert!(git::clean(&root).await.unwrap());
    assert_eq!(
        owner.deliver(apply(), ready(Ok(()))).await.unwrap()["applied"],
        true
    );
    assert_eq!(
        fs::read_to_string(root.join("file.txt")).unwrap(),
        "updated\n"
    );
    assert!(
        git::text(&root, &["diff", "--cached"])
            .await
            .unwrap()
            .is_empty()
    );
    commit(&path).await;
    let source = git::head(&path).await.unwrap();
    let merge = || Operation::Merge {
        workspace: id.into(),
        expected_head: origin.clone(),
        commit: source.clone(),
    };
    assert!(owner.deliver(merge(), ready(Ok(()))).await.is_err());
    fs::write(root.join("file.txt"), "base\n").unwrap();
    fs::remove_file(root.join("extra.txt")).unwrap();
    assert_eq!(
        owner.deliver(merge(), ready(Ok(()))).await.unwrap()["merged"],
        true
    );
    assert_eq!(git::head(&root).await.unwrap(), source);
    fs::write(path.join("ignored"), "keep me").unwrap();
    assert!(owner.remove(&client, id, ready(Ok(()))).await.is_err());
    assert!(path.join("ignored").is_file());
    fs::remove_file(path.join("ignored")).unwrap();
    git::text(&path, &["switch", "-c", "foreign"])
        .await
        .unwrap();
    assert!(owner.remove(&client, id, ready(Ok(()))).await.is_err());
    git::text(&path, &["switch", created["branch"].as_str().unwrap()])
        .await
        .unwrap();
    assert!(
        owner
            .remove(&client, id, ready(Err("revoked".into())))
            .await
            .is_err()
    );
    owner.remove(&client, id, ready(Ok(()))).await.unwrap();
    assert!(!path.exists());
    assert!(owner.ids().unwrap().is_empty());
}

pub(in crate::data::plugin_sessions) async fn live(
    client: &WorkspaceClient,
    project: &str,
    root: &Path,
) {
    init(root).await;
    let root = root.to_str().unwrap();
    let call = |op| {
        dispatch(
            client,
            project,
            root,
            "fixture",
            None,
            Request::Workspace(op),
            || ready(Ok(())),
        )
    };
    let Reply::Value(data) = call(Operation::Create { base: None }).await.unwrap() else {
        panic!()
    };
    let workspace = data["workspace"].as_str().unwrap().to_owned();
    let Reply::Bound(target) = call(Operation::Session {
        workspace: workspace.clone(),
        tools: Policy::Read,
    })
    .await
    .unwrap() else {
        panic!()
    };
    let linked = &target.workspace.as_ref().unwrap().project;
    assert_ne!(linked, project);
    let row = client.get_session(&target.id).await.unwrap();
    assert_eq!(row.project_id.as_ref(), Some(linked));
    let read = || Request::Resources {
        handle: "fixture".into(),
    };
    assert!(
        dispatch(
            client,
            project,
            root,
            "other",
            Some(target.clone()),
            read(),
            || ready(Ok(()))
        )
        .await
        .is_err()
    );
    let Reply::Value(resources) = dispatch(
        client,
        project,
        root,
        "fixture",
        Some(target.clone()),
        read(),
        || ready(Ok(())),
    )
    .await
    .unwrap() else {
        panic!()
    };
    assert_eq!(resources["tools"], json!(["read"]));
    assert!(
        call(Operation::Remove {
            workspace: workspace.clone()
        })
        .await
        .is_err()
    );
    dispatch(
        client,
        project,
        root,
        "fixture",
        Some(target.clone()),
        Request::Archive {
            handle: "fixture".into(),
        },
        || ready(Ok(())),
    )
    .await
    .unwrap();
    call(Operation::Remove { workspace }).await.unwrap();
    assert!(
        dispatch(
            client,
            project,
            root,
            "fixture",
            Some(target),
            read(),
            || ready(Ok(()))
        )
        .await
        .is_err()
    );
}
