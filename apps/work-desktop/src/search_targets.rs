//! Host-only lookup for workbench search actions. The panel invocation owns the
//! plugin, document, grant and single-use receipt. Row keys never select a result.
use super::{App, Context, EntityId, ResultRow, Shell, Target, UiSlot};
use super::{Window, Workbench};
use crate::data::Node;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

// Bound the retained connection even if no panel is created or claims its receipt.
const RETENTION_LIMIT: Duration = Duration::from_secs(30);

struct Scope {
    connection: Option<Node>,
    address: String,
    node: Option<String>,
    navigation: u64,
    catalog: u64,
    project: Option<String>,
    session: Option<String>,
}

impl Scope {
    fn capture(shell: &Shell) -> Self {
        Self {
            connection: shell.node.clone(),
            address: shell.snapshot.node.clone(),
            node: shell.snapshot.node_id.clone(),
            navigation: shell.navigation_revision,
            catalog: shell.session_catalog_revision,
            project: shell
                .project
                .and_then(|i| shell.snapshot.projects.get(i))
                .map(|p| p.id.clone()),
            session: shell
                .session
                .and_then(|i| shell.snapshot.sessions.get(i))
                .map(|s| s.id.clone()),
        }
    }

    fn current(&self, shell: &Shell) -> bool {
        let connected = match (&self.connection, &shell.node) {
            (Some(old), Some(now)) => old.same_connection(now),
            // Device-only navigation in a disconnected or sample workbench.
            (None, None) => true,
            _ => false,
        };
        connected
            && self.address == shell.snapshot.node
            && self.node == shell.snapshot.node_id
            && self.navigation == shell.navigation_revision
            && self.catalog == shell.session_catalog_revision
            && self.project.is_some() == shell.project.is_some()
            && self.session.is_some() == shell.session.is_some()
            && self.project.as_ref()
                == shell
                    .project
                    .and_then(|i| shell.snapshot.projects.get(i))
                    .filter(|p| !p.removed)
                    .map(|p| &p.id)
            && self.session.as_ref()
                == shell
                    .session
                    .and_then(|i| shell.snapshot.sessions.get(i))
                    .filter(|s| !s.deleted && !s.project_removed)
                    .map(|s| &s.id)
    }
}

enum Item {
    Session(EntityId, usize, String, String, String),
    Project(EntityId, usize, String, String, String),
    Command(&'static str),
    Plugin(Box<crate::shell::desktop_plugins::PluginCommand>),
}

impl Item {
    fn capture(target: &Target, workspace: &Shell) -> Option<Self> {
        Some(match target {
            Target::Session(owner, i) => {
                let s = workspace.snapshot.sessions.get(*i)?;
                Self::Session(
                    *owner,
                    *i,
                    s.id.clone(),
                    s.project_id.clone(),
                    s.title.clone(),
                )
            }
            Target::Project(owner, i) => {
                let p = workspace.snapshot.projects.get(*i)?;
                Self::Project(*owner, *i, p.id.clone(), p.name.clone(), p.path.clone())
            }
            Target::Command(command) => Self::Command(command.id),
            Target::Plugin(command) => Self::Plugin(command.clone()),
        })
    }

    fn owner(&self, origin: EntityId) -> EntityId {
        match self {
            Self::Session(owner, ..) | Self::Project(owner, ..) => *owner,
            _ => origin,
        }
    }

    fn current_kind(&self, workspace: &Shell) -> Option<&'static str> {
        match self {
            Self::Session(_, i, id, project, title) => {
                let s = workspace.snapshot.sessions.get(*i)?;
                (s.visible() && s.id == *id && s.project_id == *project && s.title == *title)
                    .then_some("session")
            }
            Self::Project(_, i, id, name, path) => {
                let p = workspace.snapshot.projects.get(*i)?;
                (!p.removed && p.id == *id && p.name == *name && p.path == *path)
                    .then_some("project")
            }
            Self::Command(_) => Some("command"),
            Self::Plugin(command) => workspace
                .search_plugin_available(command)
                .then_some("plugin"),
        }
    }

    // The provider list is frozen at open. Keep keys stable across layout-only
    // redraws (including an overflow menu), never across a new set of results.
    fn matches(&self, target: &Target) -> bool {
        match (self, target) {
            (Self::Session(a, i, ..), Target::Session(b, j))
            | (Self::Project(a, i, ..), Target::Project(b, j)) => a == b && i == j,
            (Self::Command(id), Target::Command(command)) => *id == command.id,
            (Self::Plugin(old), Target::Plugin(new)) => old.same_search_result(new),
            _ => false,
        }
    }
}

enum Phase {
    Open { revision: u64, query: String },
    Clicked,
    Closed(Instant),
}

pub(super) struct Snapshot {
    origin: EntityId,
    archives: u64,
    scopes: HashMap<EntityId, Scope>,
    rows: Vec<(String, Item)>,
    phase: Phase,
}

impl Snapshot {
    pub(super) fn reference(&self, index: usize) -> Option<&str> {
        Some(&self.rows.get(index)?.0)
    }

    fn current(&self, shell: &Shell, cx: &App) -> bool {
        let panel = &shell.workbench_search;
        let valid = match &self.phase {
            Phase::Open { revision, query } => {
                panel.open
                    && *revision == shell.search.buffer.revision
                    && *query == shell.search.buffer.text
                    && shell.search.buffer.is_committed()
            }
            Phase::Clicked => false,
            Phase::Closed(deadline) => !panel.open && Instant::now() < *deadline,
        };
        valid
            && panel.native.is_none()
            && self.archives == shell.desktop_plugins.archives.revision
            && shell.has_plugin_slot(UiSlot::WorkspaceSearchResultActions)
            && shell.workbench.as_ref().is_none_or(|weak| {
                weak.upgrade()
                    .is_some_and(|bench| bench.read(cx).active().entity_id() == self.origin)
            })
            && self.scopes.iter().all(|(id, scope)| {
                shell
                    .search_owner(self.origin, *id, cx)
                    .is_some_and(|owner| scope.current(owner))
            })
    }
}

impl Shell {
    fn search_owner<'a>(&'a self, origin: EntityId, id: EntityId, cx: &'a App) -> Option<&'a Self> {
        if id == origin {
            return Some(self);
        }
        let bench = self.workbench.as_ref()?.upgrade()?;
        Some(
            bench
                .read(cx)
                .nodes()
                .iter()
                .find(|view| view.entity_id() == id)?
                .read(cx),
        )
    }

    pub(super) fn refresh_plugin_search_targets(
        &mut self,
        results: &[ResultRow],
        cx: &Context<Self>,
    ) {
        let panel = &self.workbench_search;
        if !panel.open
            || panel.native.is_some()
            || !self.has_plugin_slot(UiSlot::WorkspaceSearchResultActions)
            || !self.search.buffer.is_committed()
        {
            self.workbench_search.targets = None;
            return;
        }
        let origin = cx.entity_id();
        if let Some(old) = &panel.targets
            && old.current(self, cx)
            && old.rows.len() == results.len()
            && old.rows.iter().zip(results).all(|((_, item), row)| {
                item.matches(&row.target)
                    && self
                        .search_owner(origin, item.owner(origin), cx)
                        .and_then(|workspace| item.current_kind(workspace))
                        .is_some()
            })
        {
            return;
        }
        let mut scopes = HashMap::from([(origin, Scope::capture(self))]);
        let rows = results
            .iter()
            .map(|row| {
                let owner = match &row.target {
                    Target::Session(id, _) | Target::Project(id, _) => *id,
                    _ => origin,
                };
                let workspace = self.search_owner(origin, owner, cx)?;
                scopes
                    .entry(owner)
                    .or_insert_with(|| Scope::capture(workspace));
                Some((
                    uuid::Uuid::new_v4().simple().to_string(),
                    Item::capture(&row.target, workspace)?,
                ))
            })
            .collect::<Option<Vec<_>>>();
        self.workbench_search.targets = rows.map(|rows| Snapshot {
            origin,
            archives: self.desktop_plugins.archives.revision,
            scopes,
            rows,
            phase: Phase::Open {
                revision: self.search.buffer.revision,
                query: self.search.buffer.text.clone(),
            },
        });
    }

    /// Validate a rendered key at click and again for the owning panel's claim.
    pub(in crate::shell) fn plugin_search_target(
        &self,
        reference: &str,
        cx: &App,
    ) -> Option<Value> {
        let snapshot = self.workbench_search.targets.as_ref()?;
        if !snapshot.current(self, cx) {
            return None;
        }
        let (_, item) = snapshot.rows.iter().find(|(key, _)| key == reference)?;
        let workspace = self.search_owner(snapshot.origin, item.owner(snapshot.origin), cx)?;
        // A different offline node in the list must not block a local result.
        for shell in [self, workspace] {
            if shell
                .node
                .as_ref()
                .is_some_and(|node| !node.is_local() && !shell.remote_online())
            {
                return None;
            }
        }
        Some(json!({"kind": item.current_kind(workspace)?}))
    }

    // Only retained rows may be located. The caller repeats this lookup after
    // native consent and async authorization, in the same UI turn as navigation.
    pub(in crate::shell) fn search_location(
        &self,
        reference: &str,
        window: &Window,
        cx: &App,
    ) -> Option<Location> {
        let snapshot = self.workbench_search.targets.as_ref()?;
        let [(key, item)] = snapshot.rows.as_slice() else {
            return None;
        };
        if key != reference
            || !matches!(snapshot.phase, Phase::Closed(_))
            || !Workbench::shows(snapshot.origin, window, cx)
            || !snapshot.current(self, cx)
            || !self.navigation_keyboard_enabled()
            || self.composer_is_marked()
        {
            return None;
        }
        let owner = item.owner(snapshot.origin);
        let workspace = self.search_owner(snapshot.origin, owner, cx)?;
        item.current_kind(workspace)?;
        if !workspace.navigation_keyboard_enabled() || workspace.composer_is_marked() {
            return None;
        }
        let mut remotes = Vec::new();
        for (id, scope) in &snapshot.scopes {
            let node = scope.connection.as_ref()?;
            if !node.is_local() {
                if !self.search_owner(snapshot.origin, *id, cx)?.remote_online() {
                    return None;
                }
                remotes.push((
                    node.clone(),
                    scope.node.clone().filter(|id| !id.is_empty())?,
                ));
            }
        }
        let (target, kind, title) = match item {
            Item::Session(_, index, _, project, title) => {
                if !workspace
                    .snapshot
                    .projects
                    .iter()
                    .any(|p| !p.removed && p.id == *project)
                {
                    return None;
                }
                (
                    Target::Session(owner, *index),
                    self.tr("会话", "Conversation"),
                    title.as_str(),
                )
            }
            Item::Project(_, index, _, name, _) => (
                Target::Project(owner, *index),
                self.tr("项目", "Project"),
                name.as_str(),
            ),
            Item::Command(id) => {
                let command = super::COMMANDS
                    .iter()
                    .find(|command| command.id == *id && command.available(self, window))?;
                (
                    Target::Command(command),
                    self.tr("仅聚焦命令", "Focus command only"),
                    self.tr(command.label.0, command.label.1),
                )
            }
            Item::Plugin(command) => (
                Target::Plugin(command.clone()),
                self.tr("仅聚焦插件结果", "Focus plugin result only"),
                command.title.as_str(),
            ),
        };
        let node = self.navigation_label_for(workspace);
        Some(Location {
            owner,
            target,
            remotes,
            detail: format!("{kind} · {} · {}", prompt_label(&node), prompt_label(title)),
        })
    }

    /// Called only after validating the plugin action, immediately before close.
    pub(in crate::shell) fn retain_plugin_search_target(
        &mut self,
        reference: &str,
        cx: &App,
    ) -> bool {
        if !self.workbench_search.open || self.plugin_search_target(reference, cx).is_none() {
            return false;
        }
        let Some(snapshot) = self.workbench_search.targets.as_mut() else {
            return false;
        };
        snapshot.rows.retain(|(key, _)| key == reference);
        let owner = snapshot.rows[0].1.owner(snapshot.origin);
        snapshot
            .scopes
            .retain(|id, _| *id == snapshot.origin || *id == owner);
        snapshot.phase = Phase::Clicked;
        true
    }

    pub(super) fn close_plugin_search_targets(&mut self, cx: &mut Context<Self>) {
        let panel = &mut self.workbench_search;
        let Some(snapshot) = &mut panel.targets else {
            return;
        };
        if !panel.open || panel.native.is_some() || !matches!(snapshot.phase, Phase::Clicked) {
            panel.targets = None;
            return;
        }
        let deadline = Instant::now() + RETENTION_LIMIT;
        snapshot.phase = Phase::Closed(deadline);
        let key = snapshot.rows[0].0.clone();
        let timer = cx.background_executor().timer(RETENTION_LIMIT);
        cx.spawn(async move |this, cx| {
            timer.await;
            let _ = this.update(cx, |shell, _| {
                let targets = &mut shell.workbench_search.targets;
                if targets.as_ref().and_then(|s| s.reference(0)) == Some(key.as_str()) {
                    *targets = None;
                }
            });
        })
        .detach();
    }
}

fn prompt_label(text: &str) -> String {
    const MAX_PROMPT_CHARS: usize = 120;
    text.chars()
        .filter(|c| {
            !c.is_control() && !matches!(*c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        .take(MAX_PROMPT_CHARS)
        .collect()
}

pub(in crate::shell) struct Location {
    owner: EntityId,
    target: Target,
    remotes: Vec<(Node, String)>,
    pub(in crate::shell) detail: String,
}

impl Location {
    pub(in crate::shell) async fn authenticated(&self) -> bool {
        for (node, id) in &self.remotes {
            if !matches!(node.check_remote_login(id.clone()).await, Ok(Ok(true))) {
                return false;
            }
        }
        true
    }

    pub(in crate::shell) fn show(self, window: &mut Window, cx: &mut App) {
        let Some(bench) = Workbench::from_window(window, cx) else {
            return;
        };
        let active = bench.read(cx).active();
        let view = if active.entity_id() == self.owner {
            active
        } else {
            let Some(owner) = bench
                .read(cx)
                .nodes()
                .iter()
                .find(|view| view.entity_id() == self.owner)
                .cloned()
            else {
                return;
            };
            owner
        };
        if !Workbench::activate(&view, window, cx) {
            return;
        }
        view.update(cx, |shell, cx| match self.target {
            Target::Session(_, index) => {
                shell.dismiss_drawer(window);
                shell.select_session(index, cx);
                shell.focus_composer(window);
            }
            Target::Project(_, index) => {
                shell.dismiss_drawer(window);
                shell.open_project_welcome(index, window, cx);
            }
            target => shell.focus_search_result(target, window, cx),
        });
    }
}

#[cfg(all(test, feature = "ui-tests"))]
#[path = "search_targets_tests.rs"]
mod tests;
