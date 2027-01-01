//! Explicit navigation from a linked checkout preview to a separately running
//! project workspace. Resolving a file never registers or starts a project.
use super::{
    Context, Div, Instance, LAUNCH_WORKSPACE, READY, Shell, Store, Window, bridge, follow,
};
use crate::shell::workbench::Workbench;
use gpui::{Entity, div, prelude::*};
use std::{path::Path, time::Instant};
use work_core::api::ProjectFileLocation;
use work_viewmodel::conversation::markdown::FileReference;

fn matches_checkout(location: &ProjectFileLocation, root: &str, absolute: &str) -> bool {
    location.worktree
        && location.root == root
        && location.absolute_path() == absolute
        && follow::ordinary_file(Path::new(root), &location.path)
}

struct Destination {
    view: Entity<Shell>,
    root: String,
    started: Instant,
    nav: u64,
    revision: u64,
}
impl Destination {
    fn current<'a>(&self, s: &'a Shell) -> Option<&'a Instance> {
        let app = s.plugin_ui.provider.running.as_ref()?;
        (app.started == self.started
            && app.preferred
            && app.root == self.root
            && s.navigation_revision == self.nav
            && s.desktop_plugins.archives.revision == self.revision
            && s.provider_root(&app.surface) == Some(&self.root)
            && s.provider_granted(&app.surface, &app.digest)
            && app.last_state == READY
            && app.review.is_none()
            && app.captures.is_empty())
        .then_some(app)
    }
}
impl Shell {
    pub(in crate::shell) fn checkout_workspace_button(
        &self,
        file: &FileReference,
        preview: u64,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let project = self.snapshot.projects.get(self.project?)?;
        if project.removed || !file.absolute() || !self.node.as_ref()?.is_local() {
            return None;
        }
        let mut matches = self.other_columns(cx).into_iter().filter_map(|view| {
            let peer = view.read(cx);
            let app = peer.plugin_ui.provider.running.as_ref()?;
            if app.root == project.path || app.surface.binding.project.as_ref() == Some(&project.id)
            {
                return None;
            }
            let path = file.path.strip_prefix(&app.root)?.strip_prefix('/')?;
            if !bridge::safe_path(path) || path.split('/').any(|p| p.starts_with('.')) {
                return None;
            }
            let dest = Destination {
                view: view.clone(),
                root: app.root.clone(),
                started: app.started,
                nav: peer.navigation_revision,
                revision: peer.desktop_plugins.archives.revision,
            };
            dest.current(peer)?;
            Some(dest)
        });
        let dest = std::rc::Rc::new(matches.next()?);
        if matches.next().is_some() {
            return None;
        }
        let file = file.clone();
        let nav = self.navigation_revision;
        Some(
            div().child(
                self.button(
                    "workspace-open-checkout",
                    self.tr("在工作树分栏打开", "Open in worktree column"),
                )
                .on_click(cx.listener(move |s, _, w, cx| {
                    if s.navigation_revision == nav && s.current_checkout_preview(preview) {
                        s.open_checkout_workspace(dest.clone(), file.clone(), preview, w, cx);
                    }
                })),
            ),
        )
    }
    fn open_checkout_workspace(
        &self,
        dest: std::rc::Rc<Destination>,
        file: FileReference,
        preview: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(node) = self.node.clone().filter(|n| n.is_local()) else {
            return;
        };
        let Some(project) = self
            .project
            .and_then(|i| self.snapshot.projects.get(i))
            .filter(|p| !p.removed)
        else {
            return;
        };
        let Some(app) = dest.current(dest.view.read(cx)) else {
            return;
        };
        let (plugin, digest, revision) = (
            app.surface.key.plugin.clone(),
            app.digest.clone(),
            dest.revision,
        );
        let approved = app.service.project.clone();
        let Some(target_id) = app.surface.binding.project.clone() else {
            return;
        };
        let original_id = project.id.clone();
        let (nav, id, root) = (
            self.navigation_revision,
            project.id.clone(),
            project.path.clone(),
        );
        let (client, absolute, target_root) =
            (node.resource_client(), file.path.clone(), dest.root.clone());
        let request = node.provider_request_runtime().spawn(async move {
            let location = client.file_location(&id, &absolute).await.ok()?;
            if !matches_checkout(&location, &target_root, &absolute) || !approved.current() {
                return None;
            }
            let destination = client
                .file_location(&target_id, &location.path)
                .await
                .ok()?;
            if destination.worktree
                || destination.root != target_root
                || destination.path != location.path
                || !approved.current()
            {
                return None;
            }
            let grant =
                Store::admit_inspector_call(revision, &plugin, &digest, LAUNCH_WORKSPACE).ok()?;
            Some((location.path, grant))
        });
        cx.spawn_in(window, async move |source, cx| {
            let Ok(Some((relative, _grant))) = request.await else {
                return;
            };
            let _ = cx.update(|w, cx| {
                let Ok(true) = source.update(cx, |s, cx| {
                    s.navigation_revision == nav
                        && s.current_checkout_preview(preview)
                        && Workbench::shows(cx.entity_id(), w, cx)
                        && s.node.as_ref().is_some_and(|n| n.same_connection(&node))
                        && s.project
                            .and_then(|i| s.snapshot.projects.get(i))
                            .is_some_and(|p| !p.removed && p.path == root && p.id == original_id)
                        && s.other_columns(cx).contains(&dest.view)
                }) else {
                    return;
                };
                if !dest
                    .current(dest.view.read(cx))
                    .is_some_and(|app| app.view.state() == READY)
                    || !Workbench::activate(&dest.view, w, cx)
                {
                    return;
                }
                dest.view.update(cx, |s, cx| {
                    if dest.current(s).is_some_and(|app| app.view.state() == READY) {
                        s.route_workspace(&relative, file.line, false, w, cx);
                    }
                });
            });
        })
        .detach();
    }
}

#[cfg(all(test, feature = "ui-tests"))]
#[test]
fn linked_location_requires_the_registered_checkout_and_an_existing_ordinary_file() {
    use std::fs;
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().canonicalize().unwrap();
    let primary = base.join("primary");
    let linked = base.join("linked checkout");
    fs::create_dir(&primary).unwrap();
    let git = |args: &[&str]| {
        assert!(
            std::process::Command::new("git")
                .current_dir(&primary)
                .env_clear()
                .env("PATH", "/usr/bin:/bin")
                .env("HOME", &base)
                .args([
                    "-c",
                    "user.name=Fixture",
                    "-c",
                    "user.email=test@example.invalid",
                    "-c",
                    "core.hooksPath=/dev/null"
                ])
                .args(args)
                .status()
                .unwrap()
                .success()
        );
    };
    git(&["init", "-q"]);
    fs::write(primary.join("a.rs"), "primary\n").unwrap();
    git(&["add", "a.rs"]);
    git(&["commit", "-qm", "base"]);
    git(&[
        "worktree",
        "add",
        "-q",
        "--detach",
        linked.to_str().unwrap(),
        "HEAD",
    ]);
    let node = crate::data::Node::share_test_node(&base);
    let client = node.resource_client();
    let file = linked.join("a.rs");
    let root = linked.to_str().unwrap();
    let absolute = file.to_str().unwrap();
    node.provider_request_runtime().block_on(async {
        let origin = client
            .create_project("Primary", primary.to_str(), false)
            .await
            .unwrap();
        let dest = client
            .create_project("Linked", Some(root), false)
            .await
            .unwrap();
        assert_ne!(origin.id, dest.id);
        let found = client.file_location(&origin.id, absolute).await.unwrap();
        assert!(matches_checkout(&found, root, absolute));
        assert!(!matches_checkout(
            &found,
            primary.to_str().unwrap(),
            absolute
        ));
        let local = client.file_location(&dest.id, "a.rs").await.unwrap();
        assert!(!matches_checkout(&local, root, absolute));
        assert_eq!(local.root, found.root);
        assert_eq!(local.path, found.path);
        fs::remove_file(&file).unwrap();
        std::os::unix::fs::symlink(primary.join("a.rs"), &file).unwrap();
        assert!(!matches_checkout(&found, root, absolute));
        assert!(client.file_location(&origin.id, absolute).await.is_err());
        fs::remove_file(&file).unwrap();
        git(&["worktree", "remove", "--force", root]);
        assert!(!matches_checkout(&found, root, absolute));
        assert!(client.file_location(&origin.id, absolute).await.is_err());
        assert_eq!(
            fs::read_to_string(primary.join("a.rs")).unwrap(),
            "primary\n"
        );
    });
}
