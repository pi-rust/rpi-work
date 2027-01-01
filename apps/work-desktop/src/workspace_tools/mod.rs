//! Project developer tools. The optional authoring view only uses the host registry.
mod authoring;
mod calls;
#[cfg(all(test, feature = "ui-tests"))]
mod tests;
mod view;

use super::Shell;
use crate::data::Node;
use calls::Calls;
use gpui::Context;
use std::rc::Rc;
use uuid::Uuid;
use work_plugin_api::UiSlot::{self, *};

// Only a discriminator for the shared native drawer. Any of the eleven slots
// can expose the launcher, including a standalone test explorer.
pub(super) const LAUNCHER: UiSlot = TerminalToolbarActions;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Terminal,
    Debug,
    Tests,
}

impl Section {
    const ALL: [Self; 3] = [Self::Terminal, Self::Debug, Self::Tests];
    fn slots(self) -> &'static [UiSlot] {
        match self {
            Self::Terminal => &[
                TerminalToolbarActions,
                TerminalProfileProviders,
                TerminalTabActions,
                TerminalStatusItems,
                TerminalOutputActions,
                TerminalSelectionActions,
            ],
            Self::Debug => &[DebugToolbarActions, DebugVariableActions],
            Self::Tests => &[TestExplorerProviders, TestResultActions, TestCoverageItems],
        }
    }
    fn available(self, shell: &Shell, cx: &Context<Shell>) -> bool {
        self.slots()
            .iter()
            .any(|&slot| shell.plugin_outlet(slot, None, cx).is_some())
    }
}

struct Owner {
    node: Node,
    project: String,
    session: Option<String>,
}

fn scope(shell: &Shell) -> Option<(&Node, &str, Option<&str>)> {
    let node = shell
        .node
        .as_ref()
        .filter(|node| node.is_local() || shell.remote_online())?;
    let project = shell
        .snapshot
        .projects
        .get(shell.project?)
        .filter(|p| !p.removed && !p.id.is_empty())?;
    let session = match shell.session {
        None => None,
        Some(i) => Some(
            shell
                .snapshot
                .sessions
                .get(i)
                .filter(|s| s.visible() && s.project_id == project.id && !s.id.is_empty())?
                .id
                .as_str(),
        ),
    };
    Some((node, &project.id, session))
}

#[derive(Clone)]
pub(super) struct Panel {
    owner: Rc<Owner>,
    section: Section,
    authoring: Option<Box<authoring::Studio>>,
    call: Option<String>,
    variable: Option<usize>,
    selection: Option<(usize, usize)>,
    revision: u64,
    // Replaced on every transition, including switching back to an earlier tab.
    // Never derive the plugin instance from a tool ID, argument or output.
    instance: String,
}

impl PartialEq for Panel {
    fn eq(&self, other: &Self) -> bool {
        self.instance == other.instance
    }
}
impl Eq for Panel {}

enum Choose {
    Section(Section),
    Call(usize),
    Variable(usize),
    Line(usize),
}

impl Panel {
    pub(super) fn available(shell: &Shell, cx: &Context<Shell>) -> bool {
        scope(shell).is_some()
            && Section::ALL
                .into_iter()
                .any(|section| section.available(shell, cx))
    }
    pub(super) fn open(shell: &Shell, cx: &Context<Shell>) -> Option<Self> {
        let (node, project, session) = scope(shell)?;
        let section = Section::ALL.into_iter().find(|s| s.available(shell, cx))?;
        Some(Self {
            owner: Rc::new(Owner {
                node: node.clone(),
                project: project.into(),
                session: session.map(str::to_owned),
            }),
            section,
            authoring: None,
            call: None,
            variable: None,
            selection: None,
            revision: shell.transcript.rows_revision,
            instance: Uuid::new_v4().simple().to_string(),
        })
    }
    pub(super) fn refresh(&mut self, revision: u64) {
        if self.revision != revision {
            self.revision = revision;
            self.variable = None;
            self.selection = None;
            self.instance = Uuid::new_v4().simple().to_string();
        }
    }
    fn current(&self, shell: &Shell) -> bool {
        self.revision == shell.transcript.rows_revision
            && scope(shell).is_some_and(|(node, project, session)| {
                node.same_connection(&self.owner.node)
                    && project == self.owner.project
                    && session == self.owner.session.as_deref()
            })
    }
    fn choose(&mut self, action: &Choose, extend: bool, calls: &Calls<'_>) {
        match *action {
            Choose::Section(section) => {
                self.section = section;
                self.call = None;
                self.variable = None;
                self.selection = None;
            }
            Choose::Call(index) => {
                let Some(block) = calls.tabs.get(index) else {
                    return;
                };
                self.call = Some(block.id.clone());
                self.variable = None;
                self.selection = None;
            }
            Choose::Variable(index) if index < calls.parameters.len() => {
                self.call = calls.active().map(|block| block.id.clone());
                self.variable = Some(index)
            }
            Choose::Line(index) if index < calls.lines.len() => {
                self.call = calls.active().map(|block| block.id.clone());
                self.selection = match self.selection {
                    Some((anchor, _)) if extend => Some((anchor, index)),
                    Some((a, b)) if a == index && b == index => None,
                    _ => Some((index, index)),
                };
            }
            _ => return,
        }
        self.instance = Uuid::new_v4().simple().to_string();
    }
    fn applies(&self, slot: UiSlot, calls: &Calls<'_>) -> bool {
        self.section.slots().contains(&slot)
            && match slot {
                TerminalToolbarActions | TerminalProfileProviders | TestExplorerProviders => true,
                TerminalTabActions | TerminalStatusItems | DebugToolbarActions => {
                    calls.active().is_some()
                }
                TerminalOutputActions => !calls.lines.is_empty(),
                TerminalSelectionActions => self
                    .selection
                    .is_some_and(|(a, b)| a.max(b) < calls.lines.len()),
                DebugVariableActions => self.variable.is_some_and(|i| i < calls.parameters.len()),
                TestResultActions | TestCoverageItems => calls
                    .active()
                    .is_some_and(|call| matches!(call.status, "completed" | "failed")),
                _ => false,
            }
    }
}

impl Shell {
    pub(in crate::shell) fn developer_slot(slot: UiSlot) -> bool {
        Section::ALL
            .into_iter()
            .any(|section| section.slots().contains(&slot))
    }
    fn active_developer_panel(&self) -> Option<&Panel> {
        let native = self.workbench_search.native.as_ref()?;
        let panel = native.tools.as_ref()?;
        (self.workbench_search.open && native.current(self) && panel.current(self)).then_some(panel)
    }
    pub(in crate::shell) fn developer_outlet_current(
        &self,
        slot: UiSlot,
        instance: Option<&str>,
    ) -> bool {
        !Self::developer_slot(slot)
            || self.active_developer_panel().is_some_and(|panel| {
                panel.authoring.is_none()
                    && instance == Some(panel.instance.as_str())
                    && self.has_plugin_slot(slot)
                    && panel.applies(slot, &Calls::new(self, panel))
            })
    }
}
