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
    ModelPickerHeader => "model.picker.header";
    ModelPickerFooter => "model.picker.footer";
    ModelParametersSections => "model.parameters.sections";
    ModelCostItems => "model.cost.items";
    ProviderRowActions => "provider.row.actions";
    ProviderStatusItems => "provider.status.items";
    ProviderHealthActions => "provider.health.actions";
    ProviderSetupProviders => "provider.setup.providers";
    AgentListActions => "agent.list.actions";
    AgentRowBadges => "agent.row.badges";
    AgentDetailsSections => "agent.details.sections";
    AgentTemplateProviders => "agent.template.providers";
    AgentRuntimeItems => "agent.runtime.items";
    AgentHistoryActions => "agent.history.actions";
    ToolRegistryActions => "tool.registry.actions";
    ToolRowBadges => "tool.row.badges";
    ToolPermissionSections => "tool.permission.sections";
    ToolTestActions => "tool.test.actions";
    ToolSchemaProviders => "tool.schema.providers";
    ContextSourceProviders => "context.source.providers";
    ContextItemActions => "context.item.actions";
    ContextMemorySections => "context.memory.sections";
    ContextBudgetItems => "context.budget.items";
    ContextCompressionActions => "context.compression.actions";
    ContextReferenceActions => "context.reference.actions";
    TerminalToolbarActions => "terminal.toolbar.actions";
    TerminalTabActions => "terminal.tab.actions";
    TerminalSelectionActions => "terminal.selection.actions";
    TerminalOutputActions => "terminal.output.actions";
    TerminalStatusItems => "terminal.status.items";
    TerminalProfileProviders => "terminal.profile.providers";
    DebugToolbarActions => "debug.toolbar.actions";
    DebugVariableActions => "debug.variable.actions";
    TestExplorerProviders => "test.explorer.providers";
    TestResultActions => "test.result.actions";
    TestCoverageItems => "test.coverage.items";
    MarketCategoryProviders => "market.category.providers";
    MarketPluginActions => "market.plugin.actions";
    MarketDetailsSections => "market.details.sections";
    MarketReviewItems => "market.review.items";
    MarketInstallProviders => "market.install.providers";
    WorkspaceProfileActions => "workspace.profile.actions";
    WorkspaceCommandProviders => "workspace.command.providers";
    ComposerSendMenu => "composer.send.menu";
    ComposerPreflightSections => "composer.preflight.sections";
    ComposerPasteActions => "composer.paste.actions";
    ComposerVoiceActions => "composer.voice.actions";
    ComposerDraftActions => "composer.draft.actions";
    ComposerContextProviders => "composer.context.providers";
    ComposerTokenBudget => "composer.token.budget";
    ComposerDropHandlers => "composer.drop.handlers";
    ConversationAgentHeader => "conversation.agent.header";
    ConversationAgentActions => "conversation.agent.actions";
    ConversationToolArguments => "conversation.tool.arguments";
    ConversationToolError => "conversation.tool.error";
    ConversationToolRunning => "conversation.tool.running";
    ConversationTurnHeader => "conversation.turn.header";
    ConversationTurnChanges => "conversation.turn.changes";
    ConversationCheckpointActions => "conversation.checkpoint.actions";
    ConversationHandoffActions => "conversation.handoff.actions";
    ConversationQuestionActions => "conversation.question.actions";
    ConversationBtwActions => "conversation.btw.actions";
    ConversationResponseRating => "conversation.response.rating";
    FileTreeProviders => "file.tree.providers";
    FileTreeFilters => "file.tree.filters";
    FileTreeDropActions => "file.tree.drop.actions";
    FilePreviewActions => "file.preview.actions";
    FileCreateProviders => "file.create.providers";
    EditorStatusbar => "editor.statusbar";
    EditorBreadcrumbActions => "editor.breadcrumb.actions";
    EditorFindActions => "editor.find.actions";
    EditorFormatProviders => "editor.format.providers";
    EditorCompletionProviders => "editor.completion.providers";
    EditorDefinitionProviders => "editor.definition.providers";
    EditorReferencesProviders => "editor.references.providers";
    NodeConnectionSections => "node.connection.sections";
    NodeHealthSections => "node.health.sections";
    NodeMonitorItems => "node.monitor.items";
    NodeResourceActions => "node.resource.actions";
    CollaborationMemberActions => "collaboration.member.actions";
    CollaborationActivityItems => "collaboration.activity.items";
    CollaborationSessionActions => "collaboration.session.actions";
    CollaborationPresenceItems => "collaboration.presence.items";
    TrayMenu => "tray.menu";
    TrayStatusItems => "tray.status.items";
    NotificationActions => "notification.actions";
    WorkspaceStartupItems => "workspace.startup.items";
    WorkspaceShutdownReview => "workspace.shutdown.review";
    WorkspaceRecoveryActions => "workspace.recovery.actions";
    WorkspaceShortcutGroups => "workspace.shortcut.groups";
    WorkspaceRecentItems => "workspace.recent.items";
    WorkspaceGlobalStatus => "workspace.global.status";
    SettingsSearchProviders => "settings.search.providers";
    ProjectGroupMenu => "project.group.menu";
    ProjectGroupDecorations => "project.group.decorations";
    NodeRowActions => "node.row.actions";
    NodeStatusItems => "node.status.items";
    SessionSavedRowActions => "session.saved.row.actions";
    SessionPreviewActions => "session.preview.actions";
    FileSearchResultActions => "file.search.result.actions";
    ConversationToolFileActions => "conversation.tool.file.actions";
    ConversationToolSnapshotActions => "conversation.tool.snapshot.actions";
    ComposerFeedbackActions => "composer.feedback.actions";
    ComposerAgentActions => "composer.agent.actions";
    DocumentTableActions => "document.table.actions";
    MarkdownDiagramActions => "markdown.diagram.actions";
    SessionTabDecorations => "session.tab.decorations";
    SessionHistoryActions => "session.history.actions";
    SessionHistoryDecorations => "session.history.decorations";
    SessionForkActions => "session.fork.actions";
    SessionFilterProviders => "session.filter.providers";
    SessionCapabilitiesSections => "session.capabilities.sections";
    SessionResultActions => "session.result.actions";
    SessionArchiveActions => "session.archive.actions";
    SessionExportProviders => "session.export.providers";
    SessionImportProviders => "session.import.providers";
    ConversationSearchActions => "conversation.search.actions";
    ConversationSearchProviders => "conversation.search.providers";
    ConversationBookmarks => "conversation.bookmarks";
    ConversationAnnotations => "conversation.annotations";
    ConversationReferences => "conversation.references";
    ConversationCitations => "conversation.citations";
    ConversationTranslation => "conversation.translation";
    ConversationCompactionAfter => "conversation.compaction.after";
    ConversationErrorActions => "conversation.error.actions";
    ConversationStreamingStatus => "conversation.streaming.status";
    ResourceCardActions => "resource.card.actions";
    ResourceCardDecorations => "resource.card.decorations";
    ResourceDetailSections => "resource.detail.sections";
    ResourceInstallReview => "resource.install.review";
    ResourceUpdateActions => "resource.update.actions";
    ResourceConfigurationActions => "resource.configuration.actions";
    SkillPreviewActions => "skill.preview.actions";
    SkillTestActions => "skill.test.actions";
    McpServerActions => "mcp.server.actions";
    McpServerStatus => "mcp.server.status";
    McpToolActions => "mcp.tool.actions";
    ExtensionDetailSections => "extension.detail.sections";
    ProviderCardActions => "provider.card.actions";
    ProviderCardDecorations => "provider.card.decorations";
    ProviderDetailSections => "provider.detail.sections", alias = "provider.details.sections";
    ProviderUsageProviders => "provider.usage.providers";
    ModelRowActions => "model.row.actions";
    ModelRowDecorations => "model.row.decorations", alias = "model.row.badges";
    ModelPickerSections => "model.picker.sections";
    ModelRoutingProviders => "model.routing.providers";
    ModelBenchmarkActions => "model.benchmark.actions";
    ComposerModelActions => "composer.model.actions";
    BrowserTabMenu => "browser.tab.menu";
    BrowserTabDecorations => "browser.tab.decorations";
    BrowserContextMenu => "browser.context.menu";
    BrowserSelectionActions => "browser.selection.actions";
    BrowserPageActions => "browser.page.actions";
    BrowserAddressActions => "browser.address.actions";
    BrowserDownloadActions => "browser.download.actions";
    BrowserBookmarksProviders => "browser.bookmarks.providers";
    BrowserHistoryActions => "browser.history.actions";
    BrowserProfileActions => "browser.profile.actions";
    BrowserInspectorSections => "browser.inspector.sections";
    BrowserScreenshotActions => "browser.screenshot.actions";
    EditorGutter => "editor.gutter";
    EditorInlineDecorations => "editor.inline.decorations";
    EditorHover => "editor.hover";
    EditorCodelens => "editor.codelens";
    EditorOutlineProviders => "editor.outline.providers";
    FileSearchActions => "file.search.actions";
    FileHistoryActions => "file.history.actions";
    FileHistoryDecorations => "file.history.decorations";
    GitHistoryActions => "git.history.actions";
    GitBranchActions => "git.branch.actions";
    GitConflictActions => "git.conflict.actions";
    GitWorktreeActions => "git.worktree.actions";
    ReviewCommentActions => "review.comment.actions";
    ReviewCommentProviders => "review.comment.providers";
    ReviewSummarySections => "review.summary.sections";
    WorkspaceTitlebarActions => "workspace.titlebar.actions";
    WorkspaceWindow => "workspace.window";
    WorkspaceModal => "workspace.modal";
    WorkspaceDrawer => "workspace.drawer";
    WorkspaceSplitActions => "workspace.split.actions";
    WorkspaceLayoutPresets => "workspace.layout.presets";
    WorkspaceDashboardCards => "workspace.dashboard.cards";
    WorkspaceWelcomeSections => "workspace.welcome.sections";
    WorkspaceQuickpickProviders => "workspace.quickpick.providers";
    WorkspaceSearchResultActions => "workspace.search.result.actions";
    WorkspaceActivitybarItems => "workspace.activitybar.items";
    WorkspaceNotificationItems => "workspace.notification.items";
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
    /// Deliver an explicitly clicked, content-free action to this plugin's bound project script.
    RunWorker {},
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
    And { rules: Vec<UiVisibility> },
    Or { rules: Vec<UiVisibility> },
    Not { rule: Box<UiVisibility> },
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
        const MAX_NODES: usize = 32;
        let mut remaining = MAX_NODES;
        self.check(slot, scope, 0, &mut remaining)
    }
    fn check(&self, slot: UiSlot, scope: UiScope, depth: usize, remaining: &mut usize) -> bool {
        const MAX_DEPTH: usize = 4;
        const MAX_TERMS: usize = 8;
        if depth > MAX_DEPTH || *remaining == 0 {
            return false;
        }
        *remaining -= 1;
        use UiSlot as S;
        match self {
            Self::And { rules } | Self::Or { rules } => {
                (1..=MAX_TERMS).contains(&rules.len())
                    && rules
                        .iter()
                        .all(|r| r.check(slot, scope, depth + 1, remaining))
            }
            Self::Not { rule } => rule.check(slot, scope, depth + 1, remaining),
            Self::SessionRunning {} | Self::SessionPinned {} => {
                scope == UiScope::Session && slot.supports_live_items()
            }
            Self::HasDraft {} | Self::HasSelection {} => matches!(
                slot,
                S::ComposerSendMenu
                    | S::ComposerPreflightSections
                    | S::ComposerPasteActions
                    | S::ComposerVoiceActions
                    | S::ComposerDraftActions
                    | S::ComposerContextProviders
                    | S::ComposerTokenBudget
                    | S::ComposerDropHandlers
                    | S::ComposerDraftStatus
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
                    S::EditorStatusbar
                        | S::EditorBreadcrumbActions
                        | S::EditorFindActions
                        | S::EditorFormatProviders
                        | S::EditorCompletionProviders
                        | S::EditorDefinitionProviders
                        | S::EditorReferencesProviders
                        | S::EditorGutter
                        | S::EditorCodelens
                        | S::EditorHover
                        | S::EditorInlineDecorations
                        | S::EditorOutlineProviders
                        | S::FileSearchActions
                        | S::GitConflictActions
                        | S::ReviewCommentActions
                        | S::ReviewCommentProviders
                        | S::EditorDiagnostics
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
    /// Workbench extension points with an optional host-selected instance.
    pub fn is_outlet(self) -> bool {
        matches!(
            self,
            Self::ModelPickerHeader
                | Self::ModelPickerFooter
                | Self::ModelParametersSections
                | Self::ModelCostItems
                | Self::ProviderRowActions
                | Self::ProviderStatusItems
                | Self::ProviderHealthActions
                | Self::ProviderSetupProviders
                | Self::AgentListActions
                | Self::AgentRowBadges
                | Self::AgentDetailsSections
                | Self::AgentTemplateProviders
                | Self::AgentRuntimeItems
                | Self::AgentHistoryActions
                | Self::ToolRegistryActions
                | Self::ToolRowBadges
                | Self::ToolPermissionSections
                | Self::ToolTestActions
                | Self::ToolSchemaProviders
                | Self::ContextSourceProviders
                | Self::ContextItemActions
                | Self::ContextMemorySections
                | Self::ContextBudgetItems
                | Self::ContextCompressionActions
                | Self::ContextReferenceActions
                | Self::TerminalToolbarActions
                | Self::TerminalTabActions
                | Self::TerminalSelectionActions
                | Self::TerminalOutputActions
                | Self::TerminalStatusItems
                | Self::TerminalProfileProviders
                | Self::DebugToolbarActions
                | Self::DebugVariableActions
                | Self::TestExplorerProviders
                | Self::TestResultActions
                | Self::TestCoverageItems
                | Self::MarketCategoryProviders
                | Self::MarketPluginActions
                | Self::MarketDetailsSections
                | Self::MarketReviewItems
                | Self::MarketInstallProviders
                | Self::WorkspaceProfileActions
                | Self::WorkspaceCommandProviders
                | Self::ComposerSendMenu
                | Self::ComposerPreflightSections
                | Self::ComposerPasteActions
                | Self::ComposerVoiceActions
                | Self::ComposerDraftActions
                | Self::ComposerContextProviders
                | Self::ComposerTokenBudget
                | Self::ComposerDropHandlers
                | Self::ConversationAgentHeader
                | Self::ConversationAgentActions
                | Self::ConversationToolArguments
                | Self::ConversationToolError
                | Self::ConversationToolRunning
                | Self::ConversationTurnHeader
                | Self::ConversationTurnChanges
                | Self::ConversationCheckpointActions
                | Self::ConversationHandoffActions
                | Self::ConversationQuestionActions
                | Self::ConversationBtwActions
                | Self::ConversationResponseRating
                | Self::FileTreeProviders
                | Self::FileTreeFilters
                | Self::FileTreeDropActions
                | Self::FilePreviewActions
                | Self::FileCreateProviders
                | Self::EditorStatusbar
                | Self::EditorBreadcrumbActions
                | Self::EditorFindActions
                | Self::EditorFormatProviders
                | Self::EditorCompletionProviders
                | Self::EditorDefinitionProviders
                | Self::EditorReferencesProviders
                | Self::NodeConnectionSections
                | Self::NodeHealthSections
                | Self::NodeMonitorItems
                | Self::NodeResourceActions
                | Self::CollaborationMemberActions
                | Self::CollaborationActivityItems
                | Self::CollaborationSessionActions
                | Self::CollaborationPresenceItems
                | Self::TrayMenu
                | Self::TrayStatusItems
                | Self::NotificationActions
                | Self::WorkspaceStartupItems
                | Self::WorkspaceShutdownReview
                | Self::WorkspaceRecoveryActions
                | Self::WorkspaceShortcutGroups
                | Self::WorkspaceRecentItems
                | Self::WorkspaceGlobalStatus
                | Self::SettingsSearchProviders
                | Self::ProjectGroupMenu
                | Self::ProjectGroupDecorations
                | Self::NodeRowActions
                | Self::NodeStatusItems
                | Self::SessionSavedRowActions
                | Self::SessionPreviewActions
                | Self::FileSearchResultActions
                | Self::ConversationToolFileActions
                | Self::ConversationToolSnapshotActions
                | Self::ComposerFeedbackActions
                | Self::ComposerAgentActions
                | Self::DocumentTableActions
                | Self::MarkdownDiagramActions
                | Self::SessionTabDecorations
                | Self::SessionHistoryActions
                | Self::SessionHistoryDecorations
                | Self::SessionForkActions
                | Self::SessionFilterProviders
                | Self::SessionCapabilitiesSections
                | Self::SessionResultActions
                | Self::SessionArchiveActions
                | Self::SessionExportProviders
                | Self::SessionImportProviders
                | Self::ConversationSearchActions
                | Self::ConversationSearchProviders
                | Self::ConversationBookmarks
                | Self::ConversationAnnotations
                | Self::ConversationReferences
                | Self::ConversationCitations
                | Self::ConversationTranslation
                | Self::ConversationCompactionAfter
                | Self::ConversationErrorActions
                | Self::ConversationStreamingStatus
                | Self::ResourceCardActions
                | Self::ResourceCardDecorations
                | Self::ResourceDetailSections
                | Self::ResourceInstallReview
                | Self::ResourceUpdateActions
                | Self::ResourceConfigurationActions
                | Self::SkillPreviewActions
                | Self::SkillTestActions
                | Self::McpServerActions
                | Self::McpServerStatus
                | Self::McpToolActions
                | Self::ExtensionDetailSections
                | Self::ProviderCardActions
                | Self::ProviderCardDecorations
                | Self::ProviderDetailSections
                | Self::ProviderUsageProviders
                | Self::ModelRowActions
                | Self::ModelRowDecorations
                | Self::ModelPickerSections
                | Self::ModelRoutingProviders
                | Self::ModelBenchmarkActions
                | Self::ComposerModelActions
                | Self::BrowserTabMenu
                | Self::BrowserTabDecorations
                | Self::BrowserContextMenu
                | Self::BrowserSelectionActions
                | Self::BrowserPageActions
                | Self::BrowserAddressActions
                | Self::BrowserDownloadActions
                | Self::BrowserBookmarksProviders
                | Self::BrowserHistoryActions
                | Self::BrowserProfileActions
                | Self::BrowserInspectorSections
                | Self::BrowserScreenshotActions
                | Self::EditorGutter
                | Self::EditorInlineDecorations
                | Self::EditorHover
                | Self::EditorCodelens
                | Self::EditorOutlineProviders
                | Self::FileSearchActions
                | Self::FileHistoryActions
                | Self::FileHistoryDecorations
                | Self::GitHistoryActions
                | Self::GitBranchActions
                | Self::GitConflictActions
                | Self::GitWorktreeActions
                | Self::ReviewCommentActions
                | Self::ReviewCommentProviders
                | Self::ReviewSummarySections
                | Self::WorkspaceTitlebarActions
                | Self::WorkspaceWindow
                | Self::WorkspaceModal
                | Self::WorkspaceDrawer
                | Self::WorkspaceSplitActions
                | Self::WorkspaceLayoutPresets
                | Self::WorkspaceDashboardCards
                | Self::WorkspaceWelcomeSections
                | Self::WorkspaceQuickpickProviders
                | Self::WorkspaceSearchResultActions
                | Self::WorkspaceActivitybarItems
                | Self::WorkspaceNotificationItems
        )
    }
    /// Page operations require a selected browser tab and an origin-bound inspector.
    pub fn browser_bound(self) -> bool {
        matches!(
            self,
            Self::BrowserMenu
                | Self::BrowserToolbar
                | Self::BrowserTabMenu
                | Self::BrowserTabDecorations
                | Self::BrowserContextMenu
                | Self::BrowserSelectionActions
                | Self::BrowserPageActions
                | Self::BrowserAddressActions
                | Self::BrowserDownloadActions
                | Self::BrowserBookmarksProviders
                | Self::BrowserHistoryActions
                | Self::BrowserProfileActions
                | Self::BrowserInspectorSections
                | Self::BrowserScreenshotActions
        )
    }
    /// Whether an explicit user action can deliver slot context to a panel.
    pub fn is_contextual(self) -> bool {
        (self.is_outlet() && !self.browser_bound())
            || matches!(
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
            Self::MessageRenderer
                | Self::ModelPickerHeader
                | Self::ModelPickerFooter
                | Self::ModelParametersSections
                | Self::ModelCostItems
                | Self::ProviderStatusItems
                | Self::ProviderSetupProviders
                | Self::AgentDetailsSections
                | Self::AgentTemplateProviders
                | Self::AgentRuntimeItems
                | Self::ToolPermissionSections
                | Self::ToolSchemaProviders
                | Self::ContextSourceProviders
                | Self::ContextMemorySections
                | Self::ContextBudgetItems
                | Self::TerminalStatusItems
                | Self::TerminalProfileProviders
                | Self::TestExplorerProviders
                | Self::TestCoverageItems
                | Self::MarketCategoryProviders
                | Self::MarketDetailsSections
                | Self::MarketReviewItems
                | Self::MarketInstallProviders
                | Self::WorkspaceCommandProviders
                | Self::ComposerPreflightSections
                | Self::ComposerContextProviders
                | Self::ComposerTokenBudget
                | Self::ConversationAgentHeader
                | Self::ConversationToolArguments
                | Self::ConversationToolError
                | Self::ConversationToolRunning
                | Self::ConversationTurnHeader
                | Self::ConversationTurnChanges
                | Self::FileTreeProviders
                | Self::FileTreeFilters
                | Self::FileCreateProviders
                | Self::EditorStatusbar
                | Self::EditorFormatProviders
                | Self::EditorCompletionProviders
                | Self::EditorDefinitionProviders
                | Self::EditorReferencesProviders
                | Self::NodeConnectionSections
                | Self::NodeHealthSections
                | Self::NodeMonitorItems
                | Self::CollaborationActivityItems
                | Self::CollaborationPresenceItems
                | Self::WorkspaceStartupItems
                | Self::WorkspaceShutdownReview
                | Self::WorkspaceShortcutGroups
                | Self::WorkspaceRecentItems
                | Self::WorkspaceGlobalStatus
                | Self::SettingsSearchProviders
                | Self::NodeStatusItems
                | Self::SessionCapabilitiesSections
                | Self::ConversationBookmarks
                | Self::ConversationAnnotations
                | Self::ConversationReferences
                | Self::ConversationCitations
                | Self::ConversationTranslation
                | Self::ConversationCompactionAfter
                | Self::ResourceDetailSections
                | Self::ResourceInstallReview
                | Self::ExtensionDetailSections
                | Self::ProviderDetailSections
                | Self::ProviderUsageProviders
                | Self::ModelPickerSections
                | Self::ModelRoutingProviders
                | Self::BrowserInspectorSections
                | Self::EditorOutlineProviders
                | Self::ReviewCommentProviders
                | Self::ReviewSummarySections
                | Self::WorkspaceWindow
                | Self::WorkspaceModal
                | Self::WorkspaceDrawer
                | Self::WorkspaceDashboardCards
                | Self::WorkspaceWelcomeSections
                | Self::WorkspaceNotificationItems
        ) || matches!(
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
        self.is_outlet()
            || matches!(
                self,
                Self::FileTreeMenu
                    | Self::FileTreeActions
                    | Self::FileTreeDecorations
                    | Self::EditorToolbar
                    | Self::EditorTabMenu
                    | Self::EditorContextMenu
                    | Self::EditorSelectionActions
                    | Self::GitFileMenu
                    | Self::GitDiffActions
                    | Self::MarkdownPreviewActions
                    | Self::ConversationMessageHeader
                    | Self::ConversationMessageFooter
                    | Self::ConversationMessageDecorations
                    | Self::SessionRowMenu
            )
            || matches!(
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
        // # paths are plain draft text. @ paths remain exclusive to the
        // native file picker. No drive, scheme, whitespace or traversal.
        if let Some(path) = token.strip_prefix('#').filter(|s| s.contains('/')) {
            return path
                .split('/')
                .all(|part| word(part) && !part.contains(':'));
        }
        if let Some(name) = token.strip_prefix(['@', '#']) {
            return word(name);
        }
        token.strip_prefix('/').is_some_and(|body| {
            let mut parts = body.split(' ');
            parts.next().is_some_and(work_node_api::api::is_slash_name) && parts.all(word)
        })
    }

    /// File, history and review outlets follow the active project document generation.
    pub fn file_outlet(self) -> bool {
        matches!(
            self,
            Self::FileTreeProviders
                | Self::FileTreeFilters
                | Self::FileTreeDropActions
                | Self::FilePreviewActions
                | Self::FileCreateProviders
                | Self::EditorStatusbar
                | Self::EditorBreadcrumbActions
                | Self::EditorFindActions
                | Self::EditorFormatProviders
                | Self::EditorCompletionProviders
                | Self::EditorDefinitionProviders
                | Self::EditorReferencesProviders
                | Self::FileSearchResultActions
                | Self::ConversationToolFileActions
                | Self::ConversationToolSnapshotActions
                | Self::EditorGutter
                | Self::EditorInlineDecorations
                | Self::EditorHover
                | Self::EditorCodelens
                | Self::EditorOutlineProviders
                | Self::FileSearchActions
                | Self::FileHistoryActions
                | Self::FileHistoryDecorations
                | Self::GitHistoryActions
                | Self::GitBranchActions
                | Self::GitConflictActions
                | Self::GitWorktreeActions
                | Self::ReviewCommentActions
                | Self::ReviewCommentProviders
                | Self::ReviewSummarySections
        )
    }

    fn permits_scope(self, scope: UiScope) -> bool {
        match self {
            Self::ModelPickerHeader
            | Self::ModelPickerFooter
            | Self::ModelParametersSections
            | Self::ModelCostItems
            | Self::ProviderRowActions
            | Self::ProviderStatusItems
            | Self::ProviderHealthActions
            | Self::ProviderSetupProviders
            | Self::AgentListActions
            | Self::AgentRowBadges
            | Self::AgentDetailsSections
            | Self::AgentTemplateProviders
            | Self::AgentRuntimeItems
            | Self::MarketCategoryProviders
            | Self::MarketPluginActions
            | Self::MarketDetailsSections
            | Self::MarketReviewItems
            | Self::MarketInstallProviders
            | Self::WorkspaceProfileActions
            | Self::WorkspaceCommandProviders => scope == UiScope::Device,
            Self::AgentHistoryActions
            | Self::ToolRegistryActions
            | Self::ToolRowBadges
            | Self::ToolPermissionSections
            | Self::ToolTestActions
            | Self::ToolSchemaProviders
            | Self::ContextSourceProviders
            | Self::ContextItemActions
            | Self::ContextMemorySections
            | Self::ContextBudgetItems
            | Self::ContextCompressionActions
            | Self::ContextReferenceActions => scope == UiScope::Session,
            Self::TerminalToolbarActions
            | Self::TerminalTabActions
            | Self::TerminalSelectionActions
            | Self::TerminalOutputActions
            | Self::TerminalStatusItems
            | Self::TerminalProfileProviders
            | Self::DebugToolbarActions
            | Self::DebugVariableActions
            | Self::TestExplorerProviders
            | Self::TestResultActions
            | Self::TestCoverageItems => scope == UiScope::Project,
            Self::ComposerSendMenu
            | Self::ComposerPreflightSections
            | Self::ComposerPasteActions
            | Self::ComposerVoiceActions
            | Self::ComposerDraftActions
            | Self::ComposerContextProviders
            | Self::ComposerTokenBudget
            | Self::ComposerDropHandlers => matches!(scope, UiScope::Project | UiScope::Session),
            Self::ConversationAgentHeader
            | Self::ConversationAgentActions
            | Self::ConversationToolArguments
            | Self::ConversationToolError
            | Self::ConversationToolRunning
            | Self::ConversationTurnHeader
            | Self::ConversationTurnChanges
            | Self::ConversationCheckpointActions
            | Self::ConversationHandoffActions
            | Self::ConversationQuestionActions
            | Self::ConversationBtwActions
            | Self::ConversationResponseRating => scope == UiScope::Session,
            Self::NodeConnectionSections
            | Self::NodeHealthSections
            | Self::NodeMonitorItems
            | Self::NodeResourceActions
            | Self::CollaborationMemberActions
            | Self::CollaborationActivityItems
            | Self::CollaborationSessionActions
            | Self::CollaborationPresenceItems
            | Self::TrayMenu
            | Self::TrayStatusItems
            | Self::NotificationActions
            | Self::WorkspaceStartupItems
            | Self::WorkspaceShutdownReview
            | Self::WorkspaceRecoveryActions
            | Self::WorkspaceShortcutGroups
            | Self::WorkspaceRecentItems
            | Self::WorkspaceGlobalStatus
            | Self::SettingsSearchProviders => scope == UiScope::Device,
            Self::ProjectGroupMenu
            | Self::ProjectGroupDecorations
            | Self::NodeRowActions
            | Self::NodeStatusItems => scope == UiScope::Device,
            Self::SessionSavedRowActions | Self::SessionPreviewActions => {
                matches!(scope, UiScope::Device | UiScope::Project)
            }
            Self::ComposerFeedbackActions
            | Self::ComposerAgentActions
            | Self::DocumentTableActions => matches!(scope, UiScope::Project | UiScope::Session),
            Self::MarkdownDiagramActions => scope == UiScope::Session,
            Self::SessionRowDecorations => matches!(scope, UiScope::Session | UiScope::Device),
            Self::ConversationSearchActions
            | Self::ConversationSearchProviders
            | Self::ConversationBookmarks
            | Self::ConversationAnnotations
            | Self::ConversationReferences
            | Self::ConversationCitations
            | Self::ConversationTranslation
            | Self::ConversationCompactionAfter
            | Self::ConversationErrorActions
            | Self::ConversationStreamingStatus => scope == UiScope::Session,
            slot if slot.file_outlet() => scope == UiScope::Project,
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
        if self.is_outlet() {
            return self.wire_name().ends_with(".actions") || self.wire_name().ends_with(".menu");
        }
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

        if matches!(self, Self::RunWorker { .. }) {
            return slot.is_outlet()
                && !slot.browser_bound()
                && slot != UiSlot::ConversationToolSnapshotActions;
        }
        if slot.is_outlet() && slot.browser_bound() {
            return matches!(self, Self::OpenPanel { .. });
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
            Self::RunAction { .. } | Self::RunWorker {} => false,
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

    if matches!(action, Some(UiAction::RunWorker {}))
        && !matches!(scope, UiScope::Session | UiScope::Project)
    {
        return false;
    }
    if component.as_ref().is_some_and(|view| {
        !view.valid_for(*slot)
            || (view.requires_submit()
                && (!matches!(action, Some(UiAction::RunAction { .. }))
                    || slot.browser_bound()
                    || *slot == UiSlot::WorkspaceWindow))
    }) {
        return false;
    }
    if matches!(action, Some(UiAction::RunAction { .. }))
        && !slot.is_contextual()
        && !component
            .as_deref()
            .is_some_and(crate::UiComponent::requires_submit)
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
    // A role-scoped native card receives no template input or action target.
    // Preserve the original text renderer contract for existing manifests.
    if *slot == UiSlot::MessageRenderer && component.is_some() {
        if tool.is_none() || body.is_some() || action.is_some() || metric.is_some() {
            return false;
        }
    } else if matches!(slot, UiSlot::MessageRenderer | UiSlot::ToolRenderer)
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
            Some(UiAction::RunAction { .. })
                if component
                    .as_deref()
                    .is_some_and(crate::UiComponent::requires_submit) =>
            {
                false
            }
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
            if source.is_outlet() && source.browser_bound() {
                return *slot == UiSlot::InspectorTabs && scope.permits_target(*target_scope);
            }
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
