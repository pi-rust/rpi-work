//! Only the active tree's loaded, expanded rows are eligible. Control IDs are
//! scoped to this project and never decoded into caller-supplied file paths.
use super::{Context, Route, Shell, Window};
use crate::{data::plugin_project::visible, shell::desktop_tools::ui::Control};
use sha2::{Digest, Sha256};

pub(in crate::shell) enum FileControl {
    Folder(String),
    File(String),
    Page(String),
    Mode,
}

fn control_id(kind: &str, project: &str, path: &str) -> String {
    let mut digest = Sha256::new();
    digest.update(project);
    digest.update([0]);
    digest.update(path);
    format!("tree/{kind}/{:x}", digest.finalize())
}

fn openable(path: &str) -> bool {
    work_viewmodel::conversation::markdown::FileReference::parse(path)
        .is_some_and(|file| file.line.is_none() && file.path == path)
}

impl Shell {
    pub(in crate::shell) fn file_controls(
        &self,
        controls: &mut Vec<Control>,
        open: bool,
        tabs: bool,
    ) {
        let tree = &self.files.tree;
        let Some(project) = self
            .project
            .and_then(|i| self.snapshot.projects.get(i))
            .filter(|p| !p.removed && tree.project.as_ref() == Some(&p.id))
        else {
            return;
        };
        if tree.operations.active() || tree.context_menu.is_some() || self.node.is_none() {
            return;
        }
        controls.push(Control::scroll(
            "files.tree",
            self.tr("文件树", "File tree"),
            &tree.scroll,
        ));
        if tabs && open {
            self.preview_controls(controls);
            // An open document remains selectable after its directory collapses.
            if let Some(strip) = self.files.source_tabs.get(&project.id) {
                for path in &strip.paths {
                    if visible(path) && openable(path) {
                        controls.push(
                            Control::file(
                                control_id("tab", &project.id, path),
                                path,
                                "fileTab",
                                FileControl::File(path.clone()),
                            )
                            .state(strip.active.as_ref() == Some(path)),
                        );
                    }
                }
            }
        }
        let active = match &self.files.route {
            Some(Route::Source(path)) if tabs => Some(path.as_str()),
            _ => None,
        };
        let mut loading = false;
        let mut failed = false;
        let mut pending = vec![""];
        while let Some(parent) = pending.pop() {
            let Some(directory) = tree.directories.get(parent).filter(|d| d.expanded) else {
                continue;
            };
            loading |= directory.pending.is_some();
            failed |= directory.error.is_some();
            let Some(listing) = directory.listing.as_ref().filter(|l| l.path == parent) else {
                continue;
            };
            for entry in &listing.entries {
                let path = entry.path.as_str();
                let (base, name) = path.rsplit_once('/').unwrap_or(("", path));
                if base != parent || entry.name != name || !visible(path) {
                    continue;
                }
                match entry.kind.as_str() {
                    "directory" => {
                        let expanded = tree.directories.get(path).is_some_and(|d| d.expanded);
                        controls.push(
                            Control::file(
                                control_id("dir", &project.id, path),
                                path,
                                "folder",
                                FileControl::Folder(path.to_owned()),
                            )
                            .state(expanded),
                        );
                        if expanded {
                            pending.push(path);
                        }
                    }
                    "file" if open && openable(path) && self.tree_filter_matches(path) => {
                        let mut item = Control::file(
                            control_id("file", &project.id, path),
                            path,
                            "file",
                            FileControl::File(path.to_owned()),
                        );
                        if tabs {
                            item = item.state(active == Some(path));
                        }
                        controls.push(item);
                    }
                    _ => {}
                }
            }
            if directory.pending.is_none()
                && listing
                    .pagination
                    .as_ref()
                    .is_some_and(|page| page.next_cursor.is_some())
            {
                controls.push(Control::file(
                    control_id("more", &project.id, parent),
                    &format!("{} {parent}", self.tr("加载更多", "Load more")),
                    "button",
                    FileControl::Page(parent.to_owned()),
                ));
            }
        }
        let state = if loading {
            "loading"
        } else if failed {
            "failed"
        } else {
            "ready"
        };
        controls.push(Control::status(
            "files.tree.status".into(),
            self.tr("文件树状态", "File tree status").into(),
            state,
        ));
    }

    pub(in crate::shell) fn perform_file_control(
        &mut self,
        control: FileControl,
        value: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        match control {
            FileControl::Folder(path) => self.toggle_tree_directory(&path, cx),
            FileControl::Page(path) => {
                let cursor = self
                    .files
                    .tree
                    .directories
                    .get(&path)
                    .and_then(|d| d.listing.as_ref())
                    .and_then(|l| l.pagination.as_ref())
                    .and_then(|p| p.next_cursor.clone())
                    .ok_or("Directory page unavailable")?;
                self.load_tree_directory(&path, Some(cursor), cx);
            }
            FileControl::Mode => {
                let source = match value {
                    Some("source") => true,
                    Some("preview") => false,
                    _ => return Err("Unknown document mode".into()),
                };
                let id = self.active_document_id().ok_or("No current document")?;
                self.select_document_mode(id, source, window, cx);
            }
            FileControl::File(_) => return Err("File opening requires node verification".into()),
        }
        Ok(())
    }
}

#[cfg(all(test, feature = "ui-tests"))]
#[gpui::test]
fn controls_only_expose_loaded_rows_in_the_bound_project(cx: &mut gpui::TestAppContext) {
    use super::{Directory, FileEntry, FileListing};
    use crate::data::{Node, Snapshot};
    use gpui::AppContext;
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::updates::Updates::initialize(vec![], cx);
        let view =
            cx.new(|cx| Shell::new(Snapshot::fixture(), None, gpui::WindowAppearance::Light, cx));
        view.update(cx, |shell, _| {
            shell.node = Some(Node::column_test_node());
            shell.project = Some(0);
            let project = shell.snapshot.projects[0].id.clone();
            let tree = &mut shell.files.tree;
            tree.project = Some(project.clone());
            let entry = |name: &str, path: &str, kind: &str| FileEntry {
                name: name.into(),
                path: path.into(),
                kind: kind.into(),
                size: 0,
            };
            for (path, entries) in [
                (
                    "",
                    vec![
                        entry("docs", "docs", "directory"),
                        entry(".env.local", ".env.local", "file"),
                        entry("node_modules", "node_modules", "directory"),
                        entry("fake", "../fake", "file"),
                        entry("file#L2", "file#L2", "file"),
                    ],
                ),
                ("docs", vec![entry("文 档.md", "docs/文 档.md", "file")]),
            ] {
                tree.directories.insert(
                    path.into(),
                    Directory {
                        expanded: path.is_empty(),
                        listing: Some(FileListing {
                            path: path.into(),
                            entries,
                            pagination: None,
                        }),
                        ..Default::default()
                    },
                );
            }
            let items = |shell: &Shell, open| {
                let mut controls = Vec::new();
                shell.file_controls(&mut controls, open, true);
                controls
                    .iter()
                    .map(|control| control.describe(shell))
                    .filter(|e| matches!(e["role"].as_str(), Some("folder" | "file")))
                    .collect::<Vec<_>>()
            };
            let collapsed = items(shell, true);
            assert_eq!(collapsed.len(), 1);
            assert_eq!(collapsed[0]["label"], "docs");
            assert_eq!(collapsed[0]["state"], false);
            shell
                .files
                .tree
                .directories
                .get_mut("docs")
                .unwrap()
                .expanded = true;
            let expanded = items(shell, true);
            assert_eq!(expanded.len(), 2);
            assert_eq!(expanded[0]["state"], true);
            assert_eq!(expanded[1]["label"], "docs/文 档.md");
            assert_ne!(
                expanded[1]["id"],
                control_id("file", "another-project", "docs/文 档.md")
            );
            assert_eq!(items(shell, false).len(), 1);
            let tabs = shell.files.source_tabs.entry(project).or_default();
            tabs.paths = vec!["docs/文 档.md".into(), ".env.local".into()];
            tabs.active = Some(tabs.paths[0].clone());
            shell
                .files
                .tree
                .directories
                .get_mut("docs")
                .unwrap()
                .expanded = false;
            let tab_rows = |shell: &Shell, open, tabs| {
                let mut controls = Vec::new();
                shell.file_controls(&mut controls, open, tabs);
                controls
                    .iter()
                    .map(|control| control.describe(shell))
                    .filter(|item| item["role"] == "fileTab")
                    .collect::<Vec<_>>()
            };
            let rows = tab_rows(shell, true, true);
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0]["label"], "docs/文 档.md");
            assert_eq!(rows[0]["state"], true);
            assert_ne!(rows[0]["id"], expanded[1]["id"]);
            assert!(tab_rows(shell, true, false).is_empty());
            assert!(tab_rows(shell, false, true).is_empty());
            shell.project = Some(1);
            assert!(tab_rows(shell, true, true).is_empty());
            assert!(items(shell, true).is_empty());
        });
    });
}
