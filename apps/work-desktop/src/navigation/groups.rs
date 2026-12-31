//! Device-local project groups. Project IDs are meaningful only within their node.
use super::{Preferences, Shell};
use crate::data::ProjectItem;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use uuid::Uuid;

#[path = "group_editor.rs"]
mod editor;
pub(super) use editor::Editor;

pub(super) type Groups = BTreeMap<String, BTreeMap<Uuid, Group>>;
pub(super) const NAME_LIMIT: usize = 40;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Group {
    pub(super) name: String,
    pub(super) color: String,
    pub(super) projects: BTreeSet<String>,
    #[serde(default)]
    pub(super) collapsed: bool,
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name == name.trim()
        && !name.contains(char::is_control)
        && name.chars().count() <= NAME_LIMIT
}

fn color(value: &str) -> Option<gpui::Hsla> {
    let hex = value.strip_prefix('#')?;
    (hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit())).then_some(())?;
    Some(gpui::rgb(u32::from_str_radix(hex, 16).ok()?).into())
}

pub(in crate::shell) fn valid(value: &serde_json::Value) -> bool {
    let Ok(nodes) = serde_json::from_value::<Groups>(value.clone()) else {
        return false;
    };
    nodes.iter().all(|(node, groups)| {
        let mut names = HashSet::new();
        let mut members = HashSet::new();
        !node.is_empty()
            && groups.values().all(|group| {
                valid_name(&group.name)
                    && names.insert(group.name.to_lowercase())
                    && color(&group.color).is_some()
                    && !group.projects.is_empty()
                    && group
                        .projects
                        .iter()
                        .all(|id| !id.is_empty() && members.insert(id))
            })
    })
}

pub(super) enum Row<'a> {
    Heading(Uuid, &'a Group, usize),
    Project(usize, &'a ProjectItem, bool),
}

impl Shell {
    /// IDs only. The caller still has to filter members by the plugin's grant.
    pub(in crate::shell) fn plugin_local_groups(&self) -> Vec<(String, Vec<String>)> {
        if !self.local_session_plugins_available() || self.local_node_unavailable() {
            return Vec::new();
        }
        let Some(groups) = self
            .preferences
            .navigation
            .groups
            .get(&self.navigation_node_key())
        else {
            return Vec::new();
        };
        let registered: HashSet<_> = self
            .snapshot
            .registered_projects()
            .map(|(_, project)| project.id.as_str())
            .collect();
        groups
            .iter()
            .filter_map(|(id, group)| {
                let projects: Vec<_> = group
                    .projects
                    .iter()
                    .filter(|project| registered.contains(project.as_str()))
                    .cloned()
                    .collect();
                (!projects.is_empty()).then(|| (id.to_string(), projects))
            })
            .collect()
    }
}

impl Preferences {
    pub(super) fn group_for(&self, node: &str, project: &str) -> Option<Uuid> {
        self.groups
            .get(node)?
            .iter()
            .find_map(|(id, g)| g.projects.contains(project).then_some(*id))
    }

    pub(super) fn reveal_group(&mut self, node: &str, project: &str) -> bool {
        self.groups
            .get_mut(node)
            .and_then(|groups| groups.values_mut().find(|g| g.projects.contains(project)))
            .is_some_and(|g| std::mem::take(&mut g.collapsed))
    }

    // Input already excludes hidden/removed projects and has pinned projects first.
    // Grouping preserves that order within each section. Only emit visible rows.
    pub(super) fn project_tree<'a>(
        &'a self,
        node: &str,
        projects: Vec<(usize, &'a ProjectItem)>,
    ) -> Vec<Row<'a>> {
        let mut rows = Vec::new();
        let mut grouped = BTreeMap::<_, Vec<_>>::new();
        let mut rest = Vec::new();
        let mut groups: Vec<_> = self.groups.get(node).into_iter().flatten().collect();
        groups.sort_by_key(|(_, group)| &group.name);
        let membership: BTreeMap<_, _> = groups
            .iter()
            .flat_map(|(id, group)| group.projects.iter().map(move |project| (project, **id)))
            .collect();
        for (index, project) in projects {
            if let Some(id) = membership.get(&project.id) {
                grouped
                    .entry(*id)
                    .or_default()
                    .push(Row::Project(index, project, true));
            } else if self.pinned(node, &project.id) {
                rows.push(Row::Project(index, project, false));
            } else {
                rest.push(Row::Project(index, project, false));
            }
        }
        for (id, group) in groups {
            if let Some(children) = grouped.remove(id) {
                rows.push(Row::Heading(*id, group, children.len()));
                if !group.collapsed {
                    rows.extend(children);
                }
            }
        }
        rows.extend(rest);
        rows
    }

    fn replace_group(&mut self, node: &str, id: Uuid, next: Option<Group>) {
        let groups = self.groups.entry(node.to_owned()).or_default();
        groups.remove(&id);
        if let Some(group) = next {
            groups.retain(|_, other| {
                other
                    .projects
                    .retain(|project| !group.projects.contains(project));
                !other.projects.is_empty()
            });
            groups.insert(id, group);
        }
        if groups.is_empty() {
            self.groups.remove(node);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::Snapshot;
    use serde_json::json;

    fn group(name: &str, projects: &[&str]) -> Group {
        Group {
            name: name.into(),
            color: "#0099AA".into(),
            projects: projects.iter().map(|id| (*id).to_owned()).collect(),
            collapsed: false,
        }
    }

    #[test]
    fn groups_keep_members_unique_and_restore_projects_on_dissolve() {
        let mut nav = Preferences::default();
        let first = Uuid::new_v4();
        let second = Uuid::new_v4();
        nav.replace_group("local", first, Some(group("开发", &["a", "b"])));
        nav.replace_group("server", first, Some(group("server", &["a"])));
        nav.replace_group("local", second, Some(group("Review", &["b"])));
        assert_eq!(nav.group_for("local", "a"), Some(first));
        assert_eq!(nav.group_for("local", "b"), Some(second));
        let mut edited = group("归档", &["a", "b"]);
        edited.collapsed = true;
        edited.color = "#996633".into();
        nav.replace_group("local", second, Some(edited.clone()));
        assert_eq!(nav.groups["local"].len(), 1);
        assert!(valid(&nav.value()["projectGroups"]));
        let mut saved = Preferences::load(&nav.value());
        assert_eq!(saved.groups["local"][&second], edited);
        assert!(saved.reveal_group("local", "a"));
        assert!(!saved.reveal_group("local", "b"));
        saved.replace_group("local", second, None);
        assert_eq!(saved.group_for("local", "a"), None);
        assert_eq!(saved.group_for("server", "a"), Some(first));
    }

    #[test]
    fn collapsed_groups_emit_no_children_and_count_only_visible_projects() {
        let mut nav = Preferences::default();
        let snapshot = Snapshot::fixture();
        let projects = || snapshot.registered_projects().collect();
        let id = Uuid::new_v4();
        let mut g = group("Work", &["rpi-work", "pi-rust", "removed"]);
        g.collapsed = true;
        nav.replace_group("local", id, Some(g));
        assert!(matches!(
            &nav.project_tree("local", projects())[..],
            [Row::Heading(_, _, 2)]
        ));
        assert!(matches!(
            &nav.project_tree("local", snapshot.registered_projects().take(1).collect())[..],
            [Row::Heading(_, _, 1)]
        ));
        assert!(nav.project_tree("local", Vec::new()).is_empty());
        assert!(nav.reveal_group("local", "pi-rust"));
        assert!(matches!(
            &nav.project_tree("local", projects())[..],
            [
                Row::Heading(_, _, 2),
                Row::Project(0, _, true),
                Row::Project(1, _, true)
            ]
        ));
        assert!(matches!(
            &nav.project_tree("remote", projects())[..],
            [Row::Project(0, _, false), Row::Project(1, _, false)]
        ));
    }

    #[test]
    fn invalid_settings_cannot_hide_projects_or_override_memberships() {
        let a = Uuid::new_v4().to_string();
        let b = Uuid::new_v4().to_string();
        for other in [
            group("A", &["p"]),
            group("B", &["q"]),
            group("", &["p"]),
            group("🌿", &[]),
        ] {
            assert!(!valid(
                &json!({"local":{a.clone():group("a", &["q"]), b.clone():other}})
            ));
        }
        for value in ["red", "#ff1", "#00zz00", "#11223344"] {
            assert!(color(value).is_none());
        }
        assert!(!valid_name(&"x".repeat(NAME_LIMIT + 1)));
        assert!(!valid_name("one\ntwo"));
    }
}
