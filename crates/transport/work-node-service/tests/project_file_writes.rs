//! Project file mutations are opt-in on collaboration and unavailable to Web observers.
use reqwest::StatusCode;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{fs, sync::Arc};
use work_client::{WorkClient, WorkspaceClient};
use work_node_api::api::{PROJECT_FILE_SAVE_ACTION, PROJECT_FILE_UPLOAD_ACTION, ProjectFileUpload};
use work_node_runtime::workspace::LocalWorkspace;
use work_node_service::{HttpServer, ServerConfig, SharingControl};

const FIXTURE_LOGIN: &str = "isolated-file-test";

fn config() -> ServerConfig {
    ServerConfig {
        bind: "127.0.0.1:0".parse().unwrap(),
        password: FIXTURE_LOGIN.into(),
        allowed_hosts: vec![],
        node_id: "project-file-test".into(),
        assets: None,
        web_proxy: false,
        allow_sharing: true,
    }
}

fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .no_proxy()
        .cookie_store(true)
        .build()
        .unwrap()
}

fn origin(server: &HttpServer) -> String {
    format!("http://{}/api/v1", server.address())
}

async fn login(browser: &reqwest::Client, base: &str) {
    browser
        .post(format!("{base}/auth"))
        .header("x-rpi-web", "1")
        .json(&json!({"password": FIXTURE_LOGIN}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "Compare remote and local write paths against the same project state"
)]
async fn file_write_policy_and_existing_file_revision_are_enforced() {
    let root = tempfile::tempdir().unwrap();
    let owner =
        Arc::new(LocalWorkspace::new("unused-rpi".into(), root.path().join("node")).unwrap());
    let project = owner.create_project("files", None, false).await.unwrap();
    let project_dir = std::path::Path::new(&project.path);
    let saved = project_dir.join("origin.txt");
    fs::write(&saved, "old").unwrap();
    let mut public = HttpServer::start_collaboration(
        owner.clone(),
        config(),
        None,
        SharingControl::new(true),
        true,
    )
    .unwrap();
    let mut disabled = HttpServer::start_collaboration(
        owner.clone(),
        config(),
        None,
        SharingControl::new(true),
        false,
    )
    .unwrap();
    let token = "f".repeat(64);
    let mut observer =
        HttpServer::start_observer_control(owner.clone(), config(), token.clone()).unwrap();
    let browser = client();
    let base = origin(&public);
    let path = format!("projects/{}/file", project.id);
    let digest = format!("{:x}", Sha256::digest(b"old"));
    let request = json!({"path":"origin.txt","expectedSha256":digest,"content":"new"});
    let post = |base: &str, path: &str| {
        browser
            .post(format!("{base}/{path}"))
            .header("x-rpi-web", "1")
            .json(&request)
    };
    assert_eq!(
        post(&base, &path).send().await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
    login(&browser, &base).await;
    let disabled_base = origin(&disabled);
    let disabled_browser = client();
    login(&disabled_browser, &disabled_base).await;
    assert_eq!(
        disabled_browser
            .post(format!("{disabled_base}/{path}"))
            .header("x-rpi-web", "1")
            .json(&request)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        post(&origin(&observer), &format!("local/{path}"))
            .header("x-rpi-node-control", &token)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(fs::read_to_string(&saved).unwrap(), "old");
    let remote = WorkClient::new(&format!("http://{}/", public.address())).unwrap();
    assert!(remote.login(FIXTURE_LOGIN).await.unwrap().authenticated);
    let actions = remote.capabilities().await.unwrap().supported_actions;
    assert!(
        actions
            .iter()
            .any(|action| action == PROJECT_FILE_SAVE_ACTION)
    );
    assert!(
        actions
            .iter()
            .any(|action| action == PROJECT_FILE_UPLOAD_ACTION)
    );
    let remote = WorkspaceClient::Remote(remote);
    remote
        .save_project_file(
            &project.id,
            serde_json::from_value(request.clone()).unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(fs::read_to_string(&saved).unwrap(), "new");
    fs::write(&saved, "external change").unwrap();
    assert_eq!(
        post(&base, &path).send().await.unwrap().status(),
        StatusCode::CONFLICT
    );
    assert_eq!(fs::read_to_string(&saved).unwrap(), "external change");

    remote
        .upload_project_file(
            &project.id,
            ProjectFileUpload {
                path: "new.bin".into(),
                bytes: vec![0, 255, 1],
            },
        )
        .await
        .unwrap();
    for (name, expectation) in [
        ("../outside", StatusCode::BAD_REQUEST),
        ("browser.bin", StatusCode::NO_CONTENT),
        ("new.bin", StatusCode::CONFLICT),
    ] {
        let result = browser
            .post(format!("{base}/projects/{}/upload", project.id))
            .query(&[("path", name)])
            .header("x-rpi-web", "1")
            .header("content-type", "application/octet-stream")
            .body(vec![0, 255, 1])
            .send()
            .await
            .unwrap();
        assert_eq!(result.status(), expectation, "{name}");
    }
    assert_eq!(fs::read(project_dir.join("new.bin")).unwrap(), [0, 255, 1]);
    assert_eq!(
        fs::read(project_dir.join("browser.bin")).unwrap(),
        [0, 255, 1]
    );
    assert!(!project_dir.parent().unwrap().join("outside").exists());
    public.drain().await.unwrap();
    disabled.drain().await.unwrap();
    observer.drain().await.unwrap();
    owner.shutdown().await;
}
