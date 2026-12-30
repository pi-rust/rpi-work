//! Real owner + authenticated HTTP image contract; no agent process is started.
#[path = "../../../../tests/support/legacy_fixture.rs"]
mod legacy_fixture;
use sha2::{Digest, Sha256};
use std::{path::PathBuf, sync::Arc};
use work_client::{
    ClientError, LocalWorkspace, PROJECT_IMAGE_MAX_BYTES, WorkClient, WorkspaceClient,
};
use work_node_service::{CollaborationScope, HttpServer, ServerConfig};

fn status(error: ClientError) -> u16 {
    match error {
        ClientError::Api { status, .. } => status.as_u16(),
        error => panic!("expected HTTP error, got {error:?}"),
    }
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn project_images_preserve_auth_scope_and_binary_text_separation() {
    let root = tempfile::tempdir().unwrap();
    let local = Arc::new(
        LocalWorkspace::with_session_dir(
            PathBuf::from(env!("CARGO_BIN_EXE_work-server-rpc-fixture")),
            root.path().join("data"),
            Some(root.path().join("sessions")),
        )
        .unwrap(),
    );
    let project_root = root.path().join("project");
    std::fs::create_dir(&project_root).unwrap();
    let project = local
        .create_project("images", Some(project_root.to_str().unwrap()), false)
        .await
        .unwrap();
    let session =
        legacy_fixture::seed_legacy(&root.path().join("data"), &project.id, "image-session");
    let other =
        legacy_fixture::seed_legacy(&root.path().join("data"), &project.id, "other-session");
    let name = "image # & space.PNG";
    let png = b"\x89PNG\r\n\x1a\n\0binary\xff";
    std::fs::write(project_root.join(name), png).unwrap();
    std::fs::write(project_root.join("notes.txt"), "plain UTF-8 text").unwrap();
    std::fs::write(project_root.join("fake.png"), "not an image").unwrap();
    std::fs::write(project_root.join("active.svg"), "<svg/>").unwrap();
    std::fs::write(root.path().join("outside.png"), png).unwrap();
    let oversized = std::fs::File::create(project_root.join("large.png")).unwrap();
    oversized
        .set_len(PROJECT_IMAGE_MAX_BYTES as u64 + 1)
        .unwrap();
    drop(oversized);
    let mut server = HttpServer::start(
        local.node_owner(),
        ServerConfig {
            bind: "127.0.0.1:0".parse().unwrap(),
            password: "image-password".into(),
            allowed_hosts: vec![],
            node_id: "image-test".into(),
            assets: None,
            web_proxy: false,
            allow_sharing: true,
        },
    )
    .unwrap();
    let base = format!("http://{}/", server.address());
    let http = WorkClient::new(&base).unwrap();
    assert_eq!(
        status(http.image(&project.id, name).await.unwrap_err()),
        401
    );
    assert!(http.login("image-password").await.unwrap().authenticated);
    let remote = WorkspaceClient::from(http.clone());
    let native = WorkspaceClient::Local(local.clone());
    let image = remote.image(&project.id, name).await.unwrap();
    assert_eq!(image.bytes, png);
    assert_eq!(image.media_type, "image/png");
    assert_eq!(native.image(&project.id, name).await.unwrap(), image);
    // Exercise the neutral port adapters as well as the UI-facing facade.
    assert_eq!(
        work_core::api::NodeApi::image(&remote, &project.id, name)
            .await
            .unwrap(),
        image
    );
    assert_eq!(
        work_core::api::NodeApi::image(&native, &project.id, name)
            .await
            .unwrap(),
        image
    );
    assert_eq!(
        work_core::api::NodeApi::image(&http, &project.id, name)
            .await
            .unwrap(),
        image
    );
    assert_eq!(status(http.file(&project.id, name).await.unwrap_err()), 415);
    assert_eq!(
        http.file(&project.id, "notes.txt").await.unwrap().content,
        "plain UTF-8 text"
    );
    for path in ["notes.txt", "fake.png", "active.svg"] {
        assert_eq!(
            status(http.image(&project.id, path).await.unwrap_err()),
            415,
            "{path}"
        );
    }
    assert_eq!(
        status(http.image(&project.id, "large.png").await.unwrap_err()),
        413
    );
    assert_eq!(
        status(http.image(&project.id, "missing.png").await.unwrap_err()),
        404
    );
    assert_eq!(
        status(http.image("unknown-project", name).await.unwrap_err()),
        404
    );
    assert_eq!(
        status(http.image(&project.id, "../outside.png").await.unwrap_err()),
        403
    );
    assert_eq!(
        status(
            http.image(
                &project.id,
                root.path().join("outside.png").to_str().unwrap()
            )
            .await
            .unwrap_err()
        ),
        // Windows drive prefixes/backslashes are invalid input before scope checking.
        if cfg!(windows) { 400 } else { 403 }
    );

    // Raw authenticated response is binary (not JSON/base64), with defensive headers.
    let raw = reqwest::Client::builder()
        .cookie_store(true)
        .build()
        .unwrap();
    raw.post(format!("{base}api/v1/auth"))
        .header("x-rpi-web", "1")
        .json(&serde_json::json!({"password":"image-password"}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    assert_eq!(
        local
            .get_session(&session)
            .await
            .unwrap()
            .project_id
            .as_deref(),
        Some(project.id.as_str())
    );
    let sha = format!("{:x}", Sha256::digest(png));
    let url = format!("{base}api/v1/projects/{}/attachment-image", project.id);
    let attachment = |session: &str, filename: &str| {
        raw.get(&url).query(&[
            ("sessionId", session),
            ("name", filename),
            ("sha256", sha.as_str()),
        ])
    };
    assert_eq!(reqwest::get(&url).await.unwrap().status(), 401);
    assert_eq!(
        attachment(&session, "../file.png")
            .send()
            .await
            .unwrap()
            .status(),
        400
    );
    assert_eq!(attachment(&other, name).send().await.unwrap().status(), 404);
    // An isolated child owns the staging root; never touch the user's profile.
    if let Some(root) = std::env::var_os("WORK_TEST_ATTACHMENT_ROOT") {
        let root = PathBuf::from(root);
        assert_eq!(
            work_client::session_attachments::staging_root().unwrap(),
            root.join("tmp")
        );
        let scope = work_client::session_attachments::scope(&project.id, &session);
        for storage in ["config", "tmp"] {
            let folder = root.join(storage).join(&scope).join(&sha);
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join(name), png).unwrap();
            let image = attachment(&session, name).send().await.unwrap();
            assert_eq!(image.status(), 200);
            assert_eq!(image.headers()["cache-control"], "no-store");
            assert_eq!(image.headers()["content-type"], "image/png");
            assert_eq!(image.bytes().await.unwrap().as_ref(), png);
            assert_eq!(attachment(&other, name).send().await.unwrap().status(), 404);
            std::fs::write(folder.join(name), b"changed").unwrap();
            assert_eq!(
                attachment(&session, name).send().await.unwrap().status(),
                404
            );
        }
    }
    let response = raw
        .get(format!("{base}api/v1/projects/{}/image", project.id))
        .query(&[("path", name)])
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    assert_eq!(response.headers()["content-type"], "image/png");
    assert_eq!(response.headers()["cache-control"], "no-store");
    assert_eq!(response.headers()["x-content-type-options"], "nosniff");
    assert_eq!(response.bytes().await.unwrap().as_ref(), png);
    // A PDF larger than the preview limit is returned as an opaque download.
    let filename = "理赔原型 #1.pdf";
    let mut pdf = vec![0; 2 * 1024 * 1024];
    pdf[..5].copy_from_slice(b"%PDF-");
    std::fs::write(project_root.join(filename), &pdf).unwrap();
    std::fs::write(project_root.join(".env.local"), b"test fixture").unwrap();
    std::fs::File::create(project_root.join("oversized.pdf"))
        .unwrap()
        .set_len(40 * 1024 * 1024 + 1)
        .unwrap();
    let url = format!("{base}api/v1/projects/{}/download", project.id);
    let get = |path| raw.get(&url).query(&[("path", path)]);
    assert_eq!(
        reqwest::Client::new()
            .get(&url)
            .query(&[("path", filename)])
            .send()
            .await
            .unwrap()
            .status(),
        401
    );
    assert_eq!(
        status(http.file(&project.id, filename).await.unwrap_err()),
        413
    );
    let file = get(filename)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    assert_eq!(file.headers()["content-type"], "application/octet-stream");
    assert_eq!(file.headers()["content-disposition"], "attachment");
    assert_eq!(file.headers()["cache-control"], "no-store");
    assert_eq!(file.bytes().await.unwrap().as_ref(), pdf);
    for (path, expected) in [
        (".env.local", 403),
        ("../outside.png", 403),
        ("missing.pdf", 404),
        ("oversized.pdf", 413),
    ] {
        assert_eq!(get(path).send().await.unwrap().status(), expected, "{path}");
    }
    server
        .sharing_control()
        .set_scope(CollaborationScope {
            projects: Some(vec![project.id.clone()]),
            ..CollaborationScope::default()
        })
        .unwrap();
    assert_eq!(get(filename).send().await.unwrap().status(), 401);
    raw.post(format!("{base}api/v1/auth"))
        .header("x-rpi-web", "1")
        .json(&serde_json::json!({"password":"image-password"}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    assert_eq!(get(filename).send().await.unwrap().status(), 403);
    assert_eq!(
        attachment(&session, name).send().await.unwrap().status(),
        403
    );
    server.sharing_control().set_enabled(false);
    assert_eq!(get(filename).send().await.unwrap().status(), 403);
    server.drain().await.unwrap();
    local.shutdown().await;
}

#[test]
fn scoped_attachment_storage() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .env("WORK_TEST_ATTACHMENT_ROOT", &root)
        .env("RPI_WORK_HOME", &root)
        .env_remove("RPI_WORK_CONFIG_DIR")
        .args([
            "--exact",
            "project_images_preserve_auth_scope_and_binary_text_separation",
        ])
        .status()
        .unwrap();
    assert!(status.success());
}
