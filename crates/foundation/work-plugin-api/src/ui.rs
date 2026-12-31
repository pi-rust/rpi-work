use super::{Contribution, identifier, text};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

macro_rules! ui_slots {
    ($($variant:ident => $wire:literal $(, alias = $alias:literal)?;)*) => {
        /// Top-level desktop contribution slots in a schema v2 manifest.
        #[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
        pub enum UiSlot {
            $(#[serde(rename = $wire $(, alias = $alias)?)] $variant,)*
        }

        impl UiSlot {
            /// All supported slots, once per canonical name.
            pub const ALL: &'static [Self] = &[$(Self::$variant,)*];

            /// Canonical manifest name, including for slots read through a legacy alias.
            pub fn wire_name(self) -> &'static str {
                match self { $(Self::$variant => $wire,)* }
            }
        }
    };
}

ui_slots! {
    ConversationSubagentTree => "conversation.subagent.tree";
    ConversationPlanActions => "conversation.plan.actions";
    ConversationGoalStatus => "conversation.goal.status";
    ConversationTodoActions => "conversation.todo.actions";
    ConversationArtifactActions => "conversation.artifact.actions";
    ComposerAttachmentActions => "composer.attachment.actions";
    ComposerDraftStatus => "composer.draft.status";
    ComposerContextItems => "composer.context.items";
    ComposerQueueActions => "composer.queue.actions";
    EditorDiagnostics => "editor.diagnostics";
    EditorCodeActions => "editor.code.actions";
    EditorPreviewProviders => "editor.preview.providers";
    GitReviewSections => "git.review.sections";
    GitCommitActions => "git.commit.actions";
    WorkspaceTasksItems => "workspace.tasks.items";
    WorkspaceTasksActions => "workspace.tasks.actions";
    PluginDetailSections => "plugin.detail.sections";
    PluginDetailActions => "plugin.detail.actions";
    SessionRowDecorations => "session.row.decorations";
    SessionRowActions => "session.row.actions";
    SessionTabMenu => "session.tab.menu";
    SessionContextSections => "session.context.sections";
    SessionCreateActions => "session.create.actions";
    ComposerSelectionActions => "composer.selection.actions";
    ComposerContextMenu => "composer.context.menu";
    ComposerAbove => "composer.above";
    ConversationToolActions => "conversation.tool.actions";
    ConversationTurnSummary => "conversation.turn.summary";
    FloatingPanel => "workspace.floating.panel";
    SearchProviders => "workspace.search.providers";
    CenterTabs => "workspace.center.tabs";
    EditorTabs => "workspace.editor.tabs";
    BottomPanels => "workspace.bottom.panels";
    CommandPalette => "command.palette";
    CommandShortcuts => "command.shortcuts";
    ContextMenu => "context.menu";
    MessageRenderer => "conversation.message.renderer";
    ToolRenderer => "conversation.tool.renderer";
    InputActivity => "conversation.input.activity";
    HeaderActions => "conversation.header.actions";
    ConversationStatus => "conversation.statusbar";
    StatusItems => "statusbar.items";
    NotificationProvider => "notification.provider";
    HomeCards => "home.cards";
    ProjectCreateActions => "project.create.actions";
    ProjectTreeActions => "project.tree.actions";
    ProjectRowMenu => "project.row.menu";
    SidebarEntries => "sidebar.entries";
    SidebarRailActions => "sidebar.rail.actions";
    SidebarFooterActions => "sidebar.footer.actions";
    ConversationMessageActions => "conversation.message.actions";
    ConversationTurnAfter => "conversation.turn.after";
    ConversationToolResult => "conversation.tool.result";
    InspectorTabs => "inspector.tabs";
    SidebarTabs => "sidebar.tabs";
    BrowserMenu => "browser.menu";
    BrowserToolbar => "browser.toolbar", alias = "browser.toolbar.actions";
    ComposerActions => "composer.actions";
    ComposerCommands => "composer.commands";
    ComposerCompletions => "composer.completions";
    ComposerFooterItems => "composer.footer.items";
    SettingsMenuItems => "settings.menu.items";
    SettingsSections => "settings.sections";
    NestedComponents => "nested.components";
    SessionRowMenu => "session.row.menu";
    SessionTitleView => "session.title.view";
    InspectorMenu => "inspector.menu";
    ComposerControls => "composer.controls";
    MarkdownCodeBlock => "markdown.code.block";
    MarkdownCodeAfter => "markdown.code.after";
    FileTreeMenu => "file.tree.menu";
    FileTreeActions => "file.tree.actions";
    FileTreeDecorations => "file.tree.decorations";
    EditorToolbar => "editor.toolbar";
    EditorContextMenu => "editor.context.menu";
    EditorSelectionActions => "editor.selection.actions";
    EditorTabMenu => "editor.tab.menu";
    ConversationSelectionActions => "conversation.selection.actions";
    ConversationMessageHeader => "conversation.message.header";
    ConversationMessageFooter => "conversation.message.footer";
    ConversationMessageDecorations => "conversation.message.decorations";
    ConversationActivitySummary => "conversation.activity.summary";
    ConversationEmpty => "conversation.empty";
    GitToolbar => "git.toolbar";
    GitFileMenu => "git.file.menu";
    GitDiffActions => "git.diff.actions";
    AttachmentActions => "attachment.actions";
    ImageViewerActions => "image.viewer.actions";
    MarkdownPreviewActions => "markdown.preview.actions";
    MarkdownCodeActions => "markdown.code.actions";
}

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum UiScope {
    #[default]
    Device,
    Project,
    SessionMaybe,
    Session,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum UiIcon {
    Clock,
    ChartColumn,
    Workflow,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ToolProgressStyle {
    #[default]
    Ring,
    Bar,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum UiMetric {
    InputTokens,
    OutputTokens,
    ContextPercent,
    TtftMs,
    Tps,
    Tpm,
    ReasoningTokens,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum UiAction {
    RunCommand {
        target: String,
    },
    /// Deliver an explicit contextual action to a same-scope panel of this plugin.
    RunAction {
        target: String,
    },
    OpenPanel {
        target: String,
    },
    OpenSettings {
        target: String,
    },
    InsertDraft {
        text: String,
    },
    CopyText {
        text: String,
    },
    CopyMessage {},
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum UiField {
    Toggle {
        id: String,
        label: String,
        default: bool,
    },
    Choice {
        id: String,
        label: String,
        options: Vec<String>,
        default: String,
    },
}

/// Additional local display predicates, evaluated against the targeted item.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum UiVisibility {
    SessionRunning {},
    SessionPinned {},
    HasDraft {},
    HasSelection {},
    ToolFailed {},
    Model { id: String },
    FileExtension { extension: String },
}
impl UiVisibility {
    fn allowed(&self, slot: UiSlot, scope: UiScope) -> bool {
        use UiSlot as S;
        match self {
            Self::SessionRunning {} | Self::SessionPinned {} => {
                scope == UiScope::Session && slot.supports_live_items()
            }
            Self::HasDraft {} | Self::HasSelection {} => matches!(
                slot,
                S::ComposerDraftStatus
                    | S::ComposerContextItems
                    | S::ComposerActions
                    | S::ComposerFooterItems
                    | S::ComposerContextMenu
                    | S::ComposerAbove
                    | S::ComposerSelectionActions
            ),
            Self::ToolFailed {} => slot == S::ConversationToolActions,
            Self::Model { id } => {
                scope == UiScope::Session && slot.supports_live_items() && text(id, 128, false)
            }
            Self::FileExtension { extension } => {
                matches!(
                    slot,
                    S::EditorDiagnostics
                        | S::EditorCodeActions
                        | S::EditorPreviewProviders
                        | S::FileTreeMenu
                        | S::FileTreeActions
                        | S::FileTreeDecorations
                        | S::EditorToolbar
                        | S::EditorTabMenu
                        | S::EditorContextMenu
                        | S::EditorSelectionActions
                        | S::GitFileMenu
                        | S::GitDiffActions
                        | S::MarkdownPreviewActions
                ) && (1..=32).contains(&extension.len())
                    && extension
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            }
        }
    }
}

/// Visibility condition referencing a toggle on this plugin's settings page.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiCondition {
    pub section: String,
    pub field: String,
    pub equals: bool,
}

impl UiSlot {
    /// Whether an explicit user action can deliver slot context to a panel.
    pub fn is_contextual(self) -> bool {
        matches!(
            self,
            Self::ConversationSubagentTree
                | Self::ConversationPlanActions
                | Self::ConversationGoalStatus
                | Self::ConversationTodoActions
                | Self::ConversationArtifactActions
                | Self::ComposerAttachmentActions
                | Self::ComposerQueueActions
                | Self::EditorDiagnostics
                | Self::EditorCodeActions
                | Self::EditorPreviewProviders
                | Self::GitReviewSections
                | Self::GitCommitActions
                | Self::SessionRowActions
                | Self::SessionTabMenu
                | Self::SessionContextSections
                | Self::ComposerSelectionActions
                | Self::ComposerContextMenu
                | Self::ConversationToolActions
                | Self::ConversationTurnSummary
                | Self::SearchProviders
                | Self::FileTreeMenu
                | Self::FileTreeActions
                | Self::EditorToolbar
                | Self::EditorContextMenu
                | Self::EditorSelectionActions
                | Self::EditorTabMenu
                | Self::ConversationSelectionActions
                | Self::ConversationMessageHeader
                | Self::ConversationMessageFooter
                | Self::ConversationActivitySummary
                | Self::GitToolbar
                | Self::GitFileMenu
                | Self::GitDiffActions
                | Self::AttachmentActions
                | Self::ImageViewerActions
                | Self::MarkdownPreviewActions
                | Self::MarkdownCodeActions
        )
    }

    /// File tree and message decorations never deliver context to a panel.
    pub fn is_decoration(self) -> bool {
        matches!(
            self,
            Self::SessionRowDecorations
                | Self::FileTreeDecorations
                | Self::ConversationMessageDecorations
        )
    }

    /// Outlets with room for bounded, structured native content.
    pub fn supports_component(self) -> bool {
        matches!(
            self,
            Self::ConversationSubagentTree
                | Self::ConversationGoalStatus
                | Self::EditorDiagnostics
                | Self::GitReviewSections
                | Self::WorkspaceTasksItems
                | Self::PluginDetailSections
        )
    }

    /// Presentation updates can change these entries, never their actions or bindings.
    pub fn supports_live_items(self) -> bool {
        matches!(
            self,
            Self::ConversationSubagentTree
                | Self::ConversationPlanActions
                | Self::ConversationGoalStatus
                | Self::ConversationTodoActions
                | Self::ConversationArtifactActions
                | Self::ComposerAttachmentActions
                | Self::ComposerDraftStatus
                | Self::ComposerContextItems
                | Self::ComposerQueueActions
                | Self::EditorDiagnostics
                | Self::EditorCodeActions
                | Self::EditorPreviewProviders
                | Self::GitReviewSections
                | Self::GitCommitActions
                | Self::WorkspaceTasksItems
                | Self::WorkspaceTasksActions
                | Self::PluginDetailSections
                | Self::PluginDetailActions
                | Self::SessionRowDecorations
                | Self::SessionRowActions
                | Self::SessionTabMenu
                | Self::SessionContextSections
                | Self::SessionCreateActions
                | Self::ComposerSelectionActions
                | Self::ComposerContextMenu
                | Self::ComposerAbove
                | Self::ConversationToolActions
                | Self::ConversationTurnSummary
                | Self::SearchProviders
                | Self::ConversationStatus
                | Self::StatusItems
                | Self::ComposerFooterItems
                | Self::HeaderActions
                | Self::ComposerActions
        )
    }

    pub fn is_project_action(self) -> bool {
        matches!(
            self,
            Self::ProjectCreateActions | Self::ProjectTreeActions | Self::ProjectRowMenu
        )
    }

    /// Static contributions and live panel registrations use the same syntax.
    pub fn valid_completion(token: &str, description: Option<&str>) -> bool {
        if !text(token, 120, false) || description.is_some_and(|s| !text(s, 240, false)) {
            return false;
        }
        let word = |s: &str| {
            s.chars().any(char::is_alphanumeric)
                && s.chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | ':'))
        };
        if let Some(name) = token.strip_prefix(['@', '#']) {
            return word(name);
        }
        token.strip_prefix('/').is_some_and(|body| {
            let mut parts = body.split(' ');
            parts.next().is_some_and(work_node_api::api::is_slash_name) && parts.all(word)
        })
    }

    fn permits_scope(self, scope: UiScope) -> bool {
        match self {
            Self::EditorDiagnostics
            | Self::EditorCodeActions
            | Self::EditorPreviewProviders
            | Self::GitReviewSections
            | Self::GitCommitActions
            | Self::FileTreeMenu
            | Self::FileTreeActions
            | Self::FileTreeDecorations
            | Self::EditorToolbar
            | Self::EditorContextMenu
            | Self::EditorSelectionActions
            | Self::EditorTabMenu
            | Self::GitToolbar
            | Self::GitFileMenu
            | Self::GitDiffActions => scope == UiScope::Project,
            Self::SessionCreateActions => matches!(
                scope,
                UiScope::Device | UiScope::Project | UiScope::SessionMaybe
            ),
            Self::ComposerAttachmentActions
            | Self::ComposerDraftStatus
            | Self::ComposerContextItems
            | Self::ComposerContextMenu
            | Self::ComposerSelectionActions
            | Self::SearchProviders
            | Self::AttachmentActions
            | Self::ImageViewerActions
            | Self::MarkdownPreviewActions
            | Self::MarkdownCodeActions => matches!(scope, UiScope::Project | UiScope::Session),
            Self::ConversationSubagentTree
            | Self::ConversationPlanActions
            | Self::ConversationGoalStatus
            | Self::ConversationTodoActions
            | Self::ConversationArtifactActions
            | Self::ComposerQueueActions
            | Self::SessionRowDecorations
            | Self::SessionRowActions
            | Self::SessionTabMenu
            | Self::SessionContextSections
            | Self::ConversationToolActions
            | Self::ConversationTurnSummary
            | Self::MessageRenderer
            | Self::ToolRenderer
            | Self::ConversationStatus
            | Self::ContextMenu
            | Self::ConversationMessageActions
            | Self::ConversationTurnAfter
            | Self::ConversationToolResult
            | Self::ConversationSelectionActions
            | Self::ConversationMessageHeader
            | Self::ConversationMessageFooter
            | Self::ConversationMessageDecorations
            | Self::ConversationActivitySummary => scope == UiScope::Session,
            _ => true,
        }
    }

    fn requires_action(self) -> bool {
        (self.is_contextual()
            && !matches!(
                self,
                Self::ConversationSubagentTree
                    | Self::ConversationGoalStatus
                    | Self::EditorDiagnostics
                    | Self::GitReviewSections
                    | Self::ConversationActivitySummary
                    | Self::ConversationTurnSummary
                    | Self::SessionContextSections
            ))
            || matches!(
                self,
                Self::ComposerContextItems
                    | Self::WorkspaceTasksActions
                    | Self::PluginDetailActions
                    | Self::SessionCreateActions
                    | Self::CommandPalette
                    | Self::CommandShortcuts
                    | Self::ContextMenu
                    | Self::HeaderActions
                    | Self::NotificationProvider
                    | Self::SidebarEntries
                    | Self::SidebarRailActions
                    | Self::SidebarFooterActions
                    | Self::ConversationMessageActions
                    | Self::ComposerActions
                    | Self::SettingsMenuItems
            )
    }

    /// Desktop panel slots that can host a component bundle.
    pub fn is_panel(self) -> bool {
        Self::PANELS.contains(&self)
    }
    pub const PANELS: &'static [Self] = &[
        Self::InspectorTabs,
        Self::SidebarTabs,
        Self::CenterTabs,
        Self::EditorTabs,
        Self::BottomPanels,
        Self::FloatingPanel,
    ];
    pub const WORKSPACE: [Self; 4] = [
        Self::CenterTabs,
        Self::EditorTabs,
        Self::BottomPanels,
        Self::FloatingPanel,
    ];
}

impl UiScope {
    fn permits_target(self, target: Self) -> bool {
        match target {
            Self::Device => true,
            Self::Project | Self::SessionMaybe => self != Self::Device,
            Self::Session => self == Self::Session,
        }
    }
}

impl UiAction {
    fn valid_in(&self, slot: UiSlot) -> bool {
        if slot.is_panel() || slot == UiSlot::SettingsSections {
            return false;
        }

        if slot.is_contextual()
            || slot.is_decoration()
            || matches!(
                slot,
                UiSlot::ComposerDraftStatus
                    | UiSlot::ComposerContextItems
                    | UiSlot::WorkspaceTasksItems
                    | UiSlot::WorkspaceTasksActions
                    | UiSlot::PluginDetailSections
                    | UiSlot::PluginDetailActions
                    | UiSlot::SessionCreateActions
                    | UiSlot::ComposerAbove
                    | UiSlot::ConversationEmpty
                    | UiSlot::SidebarRailActions
                    | UiSlot::SettingsMenuItems
            )
        {
            return matches!(self, Self::OpenPanel { .. } | Self::OpenSettings { .. })
                || (slot.is_contextual() && matches!(self, Self::RunAction { .. }));
        }
        match self {
            Self::RunAction { .. } => false,
            Self::RunCommand { .. } => slot == UiSlot::ComposerCommands,
            Self::OpenPanel { .. } | Self::OpenSettings { .. } => true,
            Self::InsertDraft { text: body } | Self::CopyText { text: body } => {
                text(body, 4096, true)
            }
            Self::CopyMessage {} => matches!(
                slot,
                UiSlot::ContextMenu | UiSlot::ConversationMessageActions
            ),
        }
    }

    fn target_slots(&self) -> Option<(&str, &'static [UiSlot])> {
        match self {
            Self::RunCommand { target } => Some((target, &[UiSlot::InspectorTabs])),
            Self::OpenPanel { target } | Self::RunAction { target } => {
                Some((target, UiSlot::PANELS))
            }
            Self::OpenSettings { target } => Some((target, &[UiSlot::SettingsSections])),
            _ => None,
        }
    }
}

pub(super) fn valid_contribution(contribution: &Contribution) -> bool {
    let Contribution::Ui {
        slot,
        title,
        scope,
        text: body,
        metric,
        tool,
        icon,
        action,
        fields,
        tool_progress_style,
        show_if,
        component,
        ..
    } = contribution
    else {
        return false;
    };

    if component
        .as_ref()
        .is_some_and(|view| !view.valid_for(*slot))
    {
        return false;
    }
    if show_if
        .as_ref()
        .is_some_and(|rule| !rule.allowed(*slot, *scope))
    {
        return false;
    }
    if *slot == UiSlot::CommandShortcuts
        && !title
            .strip_prefix("mod-shift-")
            .is_some_and(|key| key.len() == 1 && key.as_bytes()[0].is_ascii_lowercase())
    {
        return false;
    }
    if *slot == UiSlot::MessageRenderer
        && tool
            .as_deref()
            .is_some_and(|role| !matches!(role, "user" | "assistant"))
    {
        return false;
    }
    if matches!(slot, UiSlot::MessageRenderer | UiSlot::ToolRenderer)
        && (body.is_none()
            || !matches!(action, None | Some(UiAction::OpenPanel { .. }))
            || metric.is_some())
    {
        return false;
    }
    if *slot == UiSlot::ComposerCommands {
        return title.strip_prefix('/').is_some_and(|name| {
            identifier(name.split(' ').next().unwrap_or_default(), 24, false)
                && name == name.to_ascii_lowercase()
        }) && UiSlot::valid_completion(title, body.as_deref())
            && matches!(
                action,
                Some(
                    UiAction::OpenPanel { .. }
                        | UiAction::OpenSettings { .. }
                        | UiAction::RunCommand { .. }
                )
            )
            && metric.is_none()
            && tool.is_none()
            && fields.is_empty()
            && tool_progress_style.is_none();
    }
    if *slot == UiSlot::ComposerCompletions {
        return UiSlot::valid_completion(title, body.as_deref())
            && action.is_none()
            && metric.is_none()
            && icon.is_none()
            && tool.is_none()
            && fields.is_empty()
            && tool_progress_style.is_none();
    }
    if *slot == UiSlot::BrowserMenu && !matches!(action, Some(UiAction::OpenPanel { .. })) {
        return false;
    }
    if *slot == UiSlot::BrowserToolbar
        && (icon.is_none() || !matches!(action, Some(UiAction::OpenPanel { .. })))
    {
        return false;
    }
    if slot.is_project_action()
        && (*scope != UiScope::Project
            || !matches!(action, Some(UiAction::OpenPanel { .. }))
            || body.is_some())
    {
        return false;
    }
    if !text(title, 120, false)
        || body.as_deref().is_some_and(|body| !text(body, 2048, true))
        || !slot.permits_scope(*scope)
        || (metric.is_some() && *scope != UiScope::Session)
        || (*slot == UiSlot::SidebarRailActions && icon.is_none())
        || (icon.is_some()
            && (!matches!(
                slot,
                UiSlot::SidebarRailActions
                    | UiSlot::ComposerActions
                    | UiSlot::ComposerFooterItems
                    | UiSlot::BrowserToolbar
            ) || action.is_none()
                || body.is_some()
                || metric.is_some()))
        || (tool_progress_style.is_some()
            && (*slot != UiSlot::NestedComponents
                || *scope != UiScope::Session
                || body.is_some()
                || metric.is_some()
                || action.is_some()))
        || match tool {
            Some(tool) => {
                !matches!(
                    slot,
                    UiSlot::ConversationSubagentTree
                        | UiSlot::ConversationPlanActions
                        | UiSlot::ConversationTodoActions
                        | UiSlot::ConversationToolActions
                        | UiSlot::ToolRenderer
                        | UiSlot::MessageRenderer
                        | UiSlot::ConversationToolResult
                        | UiSlot::MarkdownCodeBlock
                        | UiSlot::MarkdownCodeAfter
                ) || !valid_tool_name(tool)
            }
            None => matches!(slot, UiSlot::ToolRenderer | UiSlot::ConversationToolResult),
        }
        || match action {
            Some(action) => !action.valid_in(*slot),
            None => slot.requires_action(),
        }
    {
        return false;
    }

    fields.is_empty() || (*slot == UiSlot::SettingsSections && valid_fields(fields))
}

pub(super) fn valid_tool_name(tool: &str) -> bool {
    (1..=64).contains(&tool.len())
        && tool
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
        && tool.bytes().any(|byte| byte.is_ascii_alphanumeric())
}

fn valid_fields(fields: &[UiField]) -> bool {
    let mut ids = BTreeSet::new();
    fields.len() <= 8
        && fields.iter().all(|field| {
            let (id, label) = match field {
                UiField::Toggle { id, label, .. } => (id, label),
                UiField::Choice {
                    id,
                    label,
                    options,
                    default,
                } => {
                    let mut choices = BTreeSet::new();
                    if options.len() > 8
                        || !options
                            .iter()
                            .all(|option| text(option, 120, false) && choices.insert(option))
                        || !choices.contains(default)
                    {
                        return false;
                    }
                    (id, label)
                }
            };
            identifier(id, 64, false) && ids.insert(id) && text(label, 120, false)
        })
}

impl Contribution {
    /// A plugin owns one namespace for its command and all its subcommands.
    #[must_use]
    pub fn command_root(&self) -> Option<&str> {
        match self {
            Self::PromptTemplate { command, .. } => Some(command),
            Self::Ui {
                slot: UiSlot::ComposerCommands,
                title,
                ..
            } => title.strip_prefix('/')?.split(' ').next(),
            _ => None,
        }
    }
}

pub(super) fn validate_targets(contributions: &[Contribution]) -> Result<(), String> {
    let mut names = BTreeSet::new();
    for item in contributions {
        if let Contribution::Ui {
            slot: UiSlot::ComposerCommands,
            title,
            ..
        } = item
        {
            let root = item.command_root();
            if !names.insert(title) || contributions.iter().any(|other| {
                matches!(other,Contribution::PromptTemplate{command,..} if Some(command.as_str()) == root)
            }) {
                return Err(format!("Duplicate slash command {title}"));
            }
        }
    }
    let targets: BTreeMap<_, _> = contributions
        .iter()
        .filter_map(|contribution| match contribution {
            Contribution::Ui {
                id, slot, scope, ..
            } => Some((id.as_str(), (*slot, *scope))),
            _ => None,
        })
        .collect();

    for contribution in contributions {
        if let Contribution::Ui {
            scope,
            component: Some(component),
            ..
        } = contribution
            && let crate::UiComponent::Buttons { items } = component.as_ref()
        {
            for button in items {
                if !targets
                    .get(button.target.as_str())
                    .is_some_and(|(slot, target_scope)| {
                        scope == target_scope
                            && (*slot == UiSlot::InspectorTabs || UiSlot::WORKSPACE.contains(slot))
                    })
                {
                    return Err("Invalid component button panel".into());
                }
            }
        }
        if let Contribution::Ui {
            id,
            slot,
            when: Some(condition),
            ..
        } = contribution
        {
            let valid = *slot != UiSlot::SettingsSections && contributions.iter().any(|item| {
                matches!(item, Contribution::Ui { id, slot: UiSlot::SettingsSections, fields, .. }
                    if *id == condition.section && fields.iter().any(|field| matches!(field,
                        UiField::Toggle { id, .. } if *id == condition.field)))
            });
            if !valid {
                return Err(format!("Invalid toggle condition for contribution {id}"));
            }
        }
        let Contribution::Ui {
            id,
            scope,
            slot: source,
            action: Some(action),
            ..
        } = contribution
        else {
            continue;
        };
        let Some((target, expected_slots)) = action.target_slots() else {
            continue;
        };
        if !targets.get(target).is_some_and(|(slot, target_scope)| {
            if source.is_project_action() || matches!(action, UiAction::RunAction { .. }) {
                return scope == target_scope
                    && (*slot == UiSlot::InspectorTabs || UiSlot::WORKSPACE.contains(slot));
            }
            expected_slots.contains(slot)
                && (*slot != UiSlot::SidebarTabs
                    || matches!(
                        source,
                        UiSlot::SidebarRailActions | UiSlot::ComposerCommands
                    ))
                && scope.permits_target(*target_scope)
        }) {
            return Err(format!(
                "Invalid action target {target:?} for contribution {id}"
            ));
        }
    }
    Ok(())
}
