//! Project and session icon metadata follows the existing Package bindings.
use super::{LocalWorkspace, Path, Registry};
use rpi_extcore::resources::{MainPackage, ResourceScope};
use std::{collections::HashMap, io::Read, path::PathBuf};
use work_node_api::api::{NavigationIcons, PackageAppearance, SessionSummary};

pub(super) fn package_appearance(name: &str, root: Option<&Path>) -> PackageAppearance {
    PackageAppearance {
        package: name.to_owned(),
        icons: root.and_then(read_icons).unwrap_or_default(),
    }
}

pub(super) fn read_icons(root: &Path) -> Option<NavigationIcons> {
    const LIMIT: u64 = 4096;
    if !root.is_absolute() || root.canonicalize().ok()? != root {
        return None;
    }
    let path = root.join("workrpi-icons.json");
    let metadata = path.symlink_metadata().ok()?;
    if !metadata.is_file() || metadata.len() > LIMIT || path.canonicalize().ok()? != path {
        return None;
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > LIMIT {
        return None;
    }
    serde_json::from_slice(&bytes).ok()
}

impl LocalWorkspace {
    pub(super) fn apply_session_icons(
        &self,
        registry: &Registry,
        project_root: &Path,
        sessions: &mut [SessionSummary],
    ) {
        let mut appearances = HashMap::new();
        for session in sessions {
            let Some(package) = registry
                .resource_configuration(&session.session_id)
                .and_then(|config| config.selection.main_package.as_ref())
            else {
                continue;
            };
            let appearance = appearances
                .entry((
                    package.name.as_str(),
                    package.scope == Some(ResourceScope::Global),
                ))
                .or_insert_with(|| {
                    let root = self.selected_package_root(project_root, package);
                    package_appearance(&package.name, root.as_deref())
                });
            session.package_appearance = Some(appearance.clone());
        }
    }

    pub(super) fn selected_package_root(
        &self,
        project_root: &Path,
        package: &MainPackage,
    ) -> Option<PathBuf> {
        let mut components = Path::new(&package.name).components();
        if !matches!(components.next(), Some(std::path::Component::Normal(_)))
            || components.next().is_some()
            || package.name.contains(['/', '\\', ':'])
        {
            return None;
        }
        let scope = match package.scope.unwrap_or(ResourceScope::Project) {
            ResourceScope::Project => project_root.join(".rpi"),
            ResourceScope::Global => self.inner.providers.root().ok()?.to_path_buf(),
        };
        let scope = scope
            .parent()?
            .canonicalize()
            .ok()?
            .join(scope.file_name()?);
        Some(scope.join("packages").join(&package.name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use work_node_api::api::NavigationIcon;

    #[test]
    fn session_icons_follow_the_sessions_saved_package() {
        use serde_json::json;

        let directory = tempfile::tempdir().unwrap();
        let project = directory.path().canonicalize().unwrap();
        let package = project.join(".rpi/packages/review");
        std::fs::create_dir_all(&package).unwrap();
        std::fs::write(
            package.join("workrpi-icons.json"),
            br#"{"project":"blocks","session":"goal"}"#,
        )
        .unwrap();
        let workspace = LocalWorkspace::new(PathBuf::from("rpi"), project.join("data")).unwrap();
        let registry_path = project.join("registry.json");
        let configuration = json!({
            "selection": {"version":1,"main_package":{"name":"review","scope":"project"},"tools":{"mode":"default"}},
            "revision": 1, "operations": []
        });
        std::fs::write(
            &registry_path,
            serde_json::to_vec(&json!({
                "sessions":[{"sessionId":"configured"}, {"sessionId":"legacy"}],
                "resources":{"configured":configuration}
            }))
            .unwrap(),
        )
        .unwrap();
        let registry = Registry::load(registry_path).unwrap();
        let mut sessions = ["configured", "legacy"].map(|id| {
            serde_json::from_value(json!({
                "sessionId":id,"status":"closed","createdAt":0,"updatedAt":0,"lastSeq":0
            }))
            .unwrap()
        });
        workspace.apply_session_icons(&registry, &project, &mut sessions);
        assert_eq!(
            sessions[0]
                .package_appearance
                .as_ref()
                .unwrap()
                .icons
                .session,
            Some(NavigationIcon::Goal)
        );
        assert!(sessions[1].package_appearance.is_none());
    }

    #[test]
    fn only_reads_supported_icons_from_package_root() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let path = root.join("workrpi-icons.json");
        std::fs::write(&path, br#"{"project":"blocks","session":"git-branch"}"#).unwrap();
        let appearance = package_appearance("review", Some(&root));
        assert_eq!(appearance.package, "review");
        assert_eq!(appearance.icons.project, Some(NavigationIcon::Blocks));
        assert_eq!(appearance.icons.session, Some(NavigationIcon::GitBranch));
        std::fs::write(&path, br#"{"session":"../external.svg"}"#).unwrap();
        assert_eq!(
            package_appearance("review", Some(&root)).icons,
            NavigationIcons::default()
        );
        std::fs::write(&path, vec![b' '; 4097]).unwrap();
        assert!(read_icons(&root).is_none());
    }
}
