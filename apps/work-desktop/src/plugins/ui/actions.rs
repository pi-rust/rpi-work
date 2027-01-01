//! User-initiated actions. An invocation belongs to a single document and grant.
mod card;
mod editor;
mod locate;
use super::{Contribution, Shell, Surface, UiAction, UiSlot};
use crate::shell::project_files::plugin_relative_path;
pub(super) use editor::EditorOffer;
use gpui::{
    AnyElement, App, Context, RenderImage, SharedString, WeakEntity, Window, div, prelude::*, px,
};
use gpui_component::{
    Sizable,
    button::{Button, ButtonVariants},
    menu::{DropdownMenu, PopupMenu, PopupMenuItem},
};
use serde_json::{Value, json};
use std::{
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};
use work_plugin_api::TAKE_UI_ACTION;

pub(in crate::shell) const MAX_SELECTION_BYTES: usize = 16 * 1024;
pub(super) const ACTION_LIFETIME: Duration = Duration::from_secs(30);
const MAX_INLINE_WIDTH: f32 = 160.;
const MAX_INLINE_ITEMS: usize = 2;
const MORE_WIDTH: f32 = 24.;
const MAX_BADGE_WIDTH: f32 = 84.;

#[derive(Clone, serde::Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(in crate::shell) enum ActionTarget {
    Session {
        id: String,
    },
    Outlet {
        instance: Option<String>,
    },
    Form {
        #[serde(skip)]
        source: Option<Box<ActionTarget>>,
        fields: Value,
    },
    ToolSnapshot {
        path: String,
        text: String,
        truncated: bool,
    },
    Composer,
    DraftAttachment {
        #[serde(skip)]
        id: String,
        index: usize,
        name: String,
    },
    QueueItem {
        #[serde(skip)]
        id: String,
    },
    DraftSelection {
        text: String,
        start: usize,
        end: usize,
        revision: u64,
    },
    Tool {
        #[serde(rename = "callId")]
        call_id: String,
        name: String,
        status: String,
    },
    Turn {
        row: String,
        calls: usize,
        failed: usize,
        files: usize,
    },
    Search {
        id: String,
    },
    File {
        path: String,
        directory: bool,
    },
    Editor {
        path: String,
    },
    EditorSelection {
        path: String,
        text: String,
        #[serde(skip)]
        version: (gpui::EntityId, u64),
        start: usize,
        end: usize,
    },
    Git,
    Diff {
        path: String,
        staged: bool,
        hunk: Option<usize>,
    },
    Markdown {
        path: String,
    },
    Message {
        row: String,
        role: &'static str,
    },
    Selection {
        row: String,
        text: String,
    },
    Code {
        row: String,
        index: usize,
        language: String,
        text: String,
    },
    Activity {
        calls: usize,
        thoughts: usize,
        running: usize,
        failed: usize,
    },
    Attachment {
        name: String,
        mime: String,
        index: usize,
        #[serde(skip)]
        source: Option<crate::shell::message_attachments::PluginAttachment>,
    },
    Image {
        name: String,
        index: usize,
        width: u32,
        height: u32,
        #[serde(skip)]
        raster: Arc<RenderImage>,
    },
}

impl ActionTarget {
    pub(super) fn instance(&self) -> Option<&str> {
        match self {
            Self::Form { source, .. } => source.as_deref().and_then(Self::instance),
            Self::Outlet { instance } => instance.as_deref(),
            Self::Session { id }
            | Self::Tool { call_id: id, .. }
            | Self::ToolSnapshot { path: id, .. }
            | Self::File { path: id, .. }
            | Self::Editor { path: id }
            | Self::EditorSelection { path: id, .. }
            | Self::Diff { path: id, .. }
            | Self::Markdown { path: id }
            | Self::Message { row: id, .. }
            | Self::Turn { row: id, .. } => Some(id),
            _ => None,
        }
    }
    fn valid_for(&self, slot: UiSlot) -> bool {
        use UiSlot as S;
        match self {
            Self::Session { id } => {
                !id.is_empty()
                    && matches!(
                        slot,
                        S::SessionRowDecorations
                            | S::SessionRowActions
                            | S::SessionTabMenu
                            | S::SessionContextSections
                    )
            }
            Self::DraftAttachment { id, name, .. } => {
                slot == S::ComposerAttachmentActions
                    && !id.is_empty()
                    && !name.is_empty()
                    && name.len() <= 512
                    && !name.contains(['/', '\\'])
                    && !name.chars().any(char::is_control)
            }
            Self::QueueItem { id } => slot == S::ComposerQueueActions && !id.is_empty(),
            Self::Outlet { instance } => {
                slot.is_outlet()
                    && instance
                        .as_deref()
                        .is_none_or(super::presentation::valid_instance)
            }
            Self::Form { .. } => slot.supports_component(),
            Self::ToolSnapshot { path, text, .. } => {
                slot == S::ConversationToolSnapshotActions
                    && plugin_relative_path(path)
                    && !text.is_empty()
                    && text.len() <= MAX_SELECTION_BYTES
            }
            Self::Composer => slot == S::ComposerContextMenu,
            Self::DraftSelection {
                text, start, end, ..
            } => {
                slot == S::ComposerSelectionActions
                    && !text.is_empty()
                    && text.len() <= MAX_SELECTION_BYTES
                    && end.checked_sub(*start) == Some(text.len())
            }
            Self::Tool { call_id, name, .. } => {
                matches!(
                    slot,
                    S::ConversationToolActions
                        | S::ConversationSubagentTree
                        | S::ConversationPlanActions
                        | S::ConversationTodoActions
                ) && !call_id.is_empty()
                    && !name.is_empty()
                    && call_id.len() <= 512
                    && name.len() <= 256
            }
            Self::Turn { files, .. } => {
                slot == S::ConversationTurnSummary
                    || (*files > 0 && slot == S::ConversationArtifactActions)
            }
            Self::Search { id } => slot == S::SearchProviders && !id.is_empty(),
            Self::File { path, directory } => {
                plugin_relative_path(path)
                    && (matches!(
                        slot,
                        S::FileTreeMenu | S::FileTreeActions | S::FileTreeDecorations
                    ) || (slot == S::GitFileMenu && !directory))
            }
            Self::Editor { path } => {
                plugin_relative_path(path)
                    && matches!(
                        slot,
                        S::EditorToolbar
                            | S::EditorTabMenu
                            | S::EditorContextMenu
                            | S::EditorDiagnostics
                            | S::EditorCodeActions
                            | S::EditorPreviewProviders
                    )
            }
            Self::EditorSelection {
                path,
                text,
                start,
                end,
                ..
            } => {
                slot == S::EditorSelectionActions
                    && plugin_relative_path(path)
                    && !text.is_empty()
                    && text.len() <= MAX_SELECTION_BYTES
                    && end.checked_sub(*start) == Some(text.len())
            }
            Self::Markdown { path } => {
                slot == S::MarkdownPreviewActions && plugin_relative_path(path)
            }
            Self::Git => matches!(
                slot,
                S::GitToolbar | S::GitReviewSections | S::GitCommitActions
            ),
            Self::Diff { path, .. } => slot == S::GitDiffActions && plugin_relative_path(path),
            Self::Message { role: "goal", .. } => slot == S::ConversationGoalStatus,
            Self::Message {
                role: "assistant", ..
            } if slot == S::ConversationArtifactActions => true,
            Self::Message { .. } => matches!(
                slot,
                S::ConversationMessageHeader
                    | S::ConversationMessageFooter
                    | S::ConversationMessageDecorations
            ),
            Self::Selection { text, .. } => {
                slot == S::ConversationSelectionActions
                    && !text.is_empty()
                    && text.len() <= MAX_SELECTION_BYTES
            }
            Self::Code { text, .. } => {
                slot == S::MarkdownCodeActions && text.len() <= MAX_SELECTION_BYTES
            }
            Self::Activity { .. } => slot == S::ConversationActivitySummary,
            Self::Attachment { .. } => slot == S::AttachmentActions,
            Self::Image { .. } => slot == S::ImageViewerActions,
        }
    }
}

#[derive(Clone)]
pub(super) struct ContextAction {
    pub(super) source: Surface,
    slot: UiSlot,
    revision: (u64, u64),
    connection: Option<crate::data::Node>,
    sequence: u64,
    browser: Option<(u64, u64, Option<String>)>,
    target: Rc<ActionTarget>,
}

impl super::workspace::PluginCommand {
    pub(in crate::shell) fn is_search_provider(&self) -> bool {
        self.slot == UiSlot::SearchProviders
    }

    pub(in crate::shell) fn same_search_result(&self, other: &Self) -> bool {
        self.surface == other.surface
            && self.slot == other.slot
            && self.revision == other.revision
            && self.title == other.title
            && self.detail == other.detail
            && self.category == other.category
            && match (&self.publisher, &other.publisher) {
                (None, None) => true,
                (Some(a), Some(b)) => a.ptr_eq(b),
                _ => false,
            }
            && match (
                self.context.as_ref().map(|action| action.target.as_ref()),
                other.context.as_ref().map(|action| action.target.as_ref()),
            ) {
                (None, None) => true,
                (Some(ActionTarget::Search { id: a }), Some(ActionTarget::Search { id: b })) => {
                    a == b
                }
                _ => false,
            }
    }
}

pub(super) struct Invocation {
    card: Option<Box<card::Lease>>,
    locating: bool,
    editor: Option<crate::shell::project_files::EditorStamp>,
    action: ContextAction,
    expires: Instant,
    payload: Option<Vec<u8>>,
    reference: Option<String>,
}

impl Shell {
    pub(in crate::shell) fn has_plugin_slot(&self, slot: UiSlot) -> bool {
        self.desktop_plugins.entries(slot).next().is_some()
    }

    pub(super) fn context_granted(&self, plugin: &str, capability: &str) -> bool {
        self.desktop_plugins
            .archives
            .records()
            .iter()
            .any(|record| {
                record.enabled
                    && record.manifest.id == plugin
                    && record.inspector_grants.contains(capability)
            })
    }

    pub(in crate::shell) fn plugin_search_entries(&self) -> Vec<super::workspace::PluginCommand> {
        let slot = UiSlot::SearchProviders;
        let mut entries = Vec::new();
        for entry in self.desktop_plugins.entries(slot) {
            let Contribution::Ui {
                scope,
                id,
                title,
                text,
                action,
                ..
            } = entry.view
            else {
                continue;
            };
            let Some(binding) = self.plugin_binding(*scope) else {
                continue;
            };
            if matches!(action, Some(UiAction::RunAction { .. }))
                && !self.context_granted(entry.plugin, TAKE_UI_ACTION)
            {
                continue;
            }
            if !self.display_condition(entry.view, &binding, None) {
                continue;
            }
            let key = entry.key();
            let live = self.live_presentation(&key, &binding);
            if live.is_some_and(|item| !item.visible) {
                continue;
            }
            let mut push = |result_id: &str,
                            label: &str,
                            detail: &str,
                            dynamic: bool,
                            category: Option<String>,
                            icon: Option<super::UiIcon>| {
                let surface = Surface {
                    key: key.clone(),
                    binding: binding.clone(),
                };
                let revision = (
                    self.desktop_plugins.archives.revision,
                    self.navigation_revision,
                );
                let target = ContextAction {
                    source: surface.clone(),
                    slot,
                    revision,
                    connection: self.node.clone(),
                    sequence: self.files.plugin_sequence(),
                    browser: None,
                    target: Rc::new(ActionTarget::Search {
                        id: result_id.to_owned(),
                    }),
                };
                entries.push(super::workspace::PluginCommand {
                    category,
                    icon,
                    title: label.to_owned(),
                    detail: if detail.is_empty() {
                        entry.plugin.to_owned()
                    } else {
                        format!("{} · {detail}", entry.plugin)
                    },
                    surface,
                    slot,
                    revision,
                    context: Some(target),
                    publisher: live.filter(|_| dynamic).map(|item| item.publisher.clone()),
                });
            };
            if let Some(items) = live.filter(|item| !item.results.is_empty()) {
                for hit in &items.results {
                    push(
                        &hit.id,
                        &hit.title,
                        &hit.detail,
                        true,
                        hit.category.clone(),
                        hit.icon,
                    );
                }
            } else {
                push(
                    id,
                    live.and_then(|item| item.label.as_ref()).unwrap_or(title),
                    text.as_deref().unwrap_or_default(),
                    live.is_some(),
                    None,
                    None,
                );
            }
        }
        entries
    }

    pub(super) fn context_actions(
        &self,
        slot: UiSlot,
        target: ActionTarget,
    ) -> Vec<(String, ContextAction, bool)> {
        if !self.has_plugin_slot(slot) || !target.valid_for(slot) {
            return Vec::new();
        }
        let target = Rc::new(target);
        self.desktop_plugins
            .entries(slot)
            .filter_map(|entry| {
                let Contribution::Ui {
                    scope,
                    title,
                    action,
                    metric,
                    ..
                } = entry.view
                else {
                    return None;
                };
                if matches!(action, Some(UiAction::RunAction { .. }))
                    && !self.context_granted(entry.plugin, TAKE_UI_ACTION)
                {
                    return None;
                }
                if let ActionTarget::Tool { name, .. } = &*target
                    && let Contribution::Ui {
                        tool: Some(filter), ..
                    } = entry.view
                    && filter != name
                    && filter != name.strip_prefix("functions.").unwrap_or(name)
                {
                    return None;
                }
                let binding = match &*target {
                    ActionTarget::Session { id } => self.session_row_plugin_binding(*scope, id)?,
                    _ => self.plugin_binding(*scope)?,
                };
                let source = Surface {
                    key: entry.key(),
                    binding,
                };
                if !self.display_condition(entry.view, &source.binding, Some(&target)) {
                    return None;
                }
                let display = self.live_item_for(&source.key, &source.binding,target.instance());
                if display.is_some_and(|item| !item.visible) {
                    return None;
                }
                let title = display
                    .and_then(|item| item.label.as_ref())
                    .unwrap_or(title);
                // Never attach the active conversation's metrics to a different row.
                let metric = metric
                    .filter(|_| self.plugin_binding(*scope).as_ref() == Some(&source.binding))
                    .and_then(|m| self.plugin_metric(m));
                let label =
                    metric.map_or_else(|| title.clone(), |value| format!("{title} · {value}"));
                Some((
                    label,
                    ContextAction {
                        source,
                        slot,
                        browser:slot.browser_bound().then(||self.browser_snapshot()).flatten(),
                        target: target.clone(),
                        revision: (
                            self.desktop_plugins.archives.revision,
                            self.navigation_revision,
                        ),
                        sequence: if Self::developer_slot(slot) || matches!(slot, UiSlot::ConversationMessageHeader | UiSlot::ConversationMessageFooter) {
                            self.transcript.rows_revision
                        } else { self.files.plugin_sequence() },
                        connection: self.node.clone(),
                    },
                    action.is_some() && !matches!(entry.view,Contribution::Ui{component:Some(view),..} if view.requires_submit()) && (!matches!(action,Some(UiAction::RunWorker{})) || self.worker_action_available(entry.plugin)),
                ))
            })
            .collect()
    }

    pub(in crate::shell) fn plugin_session_group(
        &self,
        slot: UiSlot,
        session_id: &str,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        if !self.has_plugin_slot(slot) || !self.local_session_plugins_available() {
            return None;
        }
        self.plugin_context_group(
            slot,
            ActionTarget::Session {
                id: session_id.to_owned(),
            },
            cx,
        )
    }

    pub(in crate::shell) fn plugin_session_menu(
        &self,
        menu: PopupMenu,
        session_id: &str,
        owner: WeakEntity<Self>,
    ) -> PopupMenu {
        self.plugin_context_menu(
            menu,
            UiSlot::SessionTabMenu,
            ActionTarget::Session {
                id: session_id.to_owned(),
            },
            owner,
        )
    }

    pub(in crate::shell) fn plugin_context_group(
        &self,
        slot: UiSlot,
        target: ActionTarget,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let mut items = self.context_actions(slot, target);
        if items.is_empty() {
            return None;
        }
        let compact = slot.is_decoration()
            || matches!(
                slot,
                UiSlot::ConversationActivitySummary
                    | UiSlot::FileTreeActions
                    | UiSlot::SessionRowActions
            );
        let limit = if compact {
            MAX_BADGE_WIDTH
        } else {
            MAX_INLINE_WIDTH
        };
        let capacity = if compact { 1 } else { MAX_INLINE_ITEMS };
        let overflow = (items.len() > capacity).then(|| items.split_off(capacity));
        let width = (limit - if overflow.is_some() { MORE_WIDTH } else { 0. }) / items.len() as f32;
        let owner = cx.weak_entity();
        let row = div()
            .id(SharedString::from(format!("context-{}", slot.wire_name())))
            .min_w_0()
            .max_w(px(limit))
            .flex()
            .items_center()
            .gap_1()
            .overflow_x_scroll();
        Some(
            row.children(items.into_iter().map(|(label, action, clickable)| {
                let text = self
                    .text(label.clone(), 12., self.palette.muted)
                    .min_w_0()
                    .truncate()
                    .line_clamp(1);
                let key = &action.source.key;
                let hint = format!("{} · {label}", key.plugin);
                let id = SharedString::from(format!(
                    "plugin-action/{}/{}/{}",
                    slot.wire_name(),
                    key.plugin,
                    key.contribution
                ));
                let icon = self
                    .live_item_for(key, &action.source.binding, action.target.instance())
                    .and_then(|item| item.icon);
                let item = if clickable {
                    self.button(id.clone(), "")
                        .px_1()
                        .tab_index(0)
                        .on_click(cx.listener(move |shell, _, window, cx| {
                            cx.stop_propagation();
                            shell.run_context_action(action.clone(), window, cx);
                        }))
                } else {
                    div().id(id.clone())
                };
                self.navigation_tooltip(
                    item.debug_selector(|| id.to_string())
                        .max_w(px(width))
                        .min_w_0()
                        .when_some(icon, |row, icon| {
                            row.flex().items_center().child(crate::icons::icon(
                                super::action_icon_path(icon),
                                12.,
                                self.palette.muted,
                            ))
                        })
                        .child(text),
                    hint,
                )
            }))
            .when_some(overflow, |row, more| {
                row.child(
                    Button::new("plugin-context-more")
                        .ghost()
                        .xsmall()
                        .compact()
                        .label("⋯")
                        .tooltip(self.tr("更多插件操作", "More plugin actions"))
                        .dropdown_menu(move |mut menu, _, _| {
                            for (title, action, clickable) in &more {
                                let owner = owner.clone();
                                let action = action.clone();
                                menu = menu.item(
                                    PopupMenuItem::new(format!(
                                        "{} · {title}",
                                        action.source.key.plugin
                                    ))
                                    .disabled(!clickable)
                                    .on_click(
                                        move |_, window, cx| {
                                            let owner = owner.clone();
                                            let action = action.clone();
                                            window.defer(cx, move |window, cx| {
                                                let _ = owner.update(cx, |shell, cx| {
                                                    shell.run_context_action(action, window, cx)
                                                });
                                            });
                                        },
                                    ),
                                );
                            }
                            menu
                        }),
                )
            })
            .into_any_element(),
        )
    }

    pub(in crate::shell) fn plugin_context_menu(
        &self,
        mut menu: PopupMenu,
        slot: UiSlot,
        target: ActionTarget,
        owner: WeakEntity<Self>,
    ) -> PopupMenu {
        let actions = self.context_actions(slot, target);
        if !actions.is_empty() && !menu.is_empty() {
            menu = menu.separator();
        }
        for (title, action, _) in actions {
            let owner = owner.clone();
            let label = format!("{} · {title}", action.source.key.plugin);
            menu = menu.item(PopupMenuItem::new(label).on_click(move |_, window, cx| {
                let action = action.clone();
                let owner = owner.clone();
                window.defer(cx, move |window, cx| {
                    let _ =
                        owner.update(cx, |shell, cx| shell.run_context_action(action, window, cx));
                });
            }));
        }
        menu
    }

    // Some source surfaces close as a result of an accepted gesture. Check
    // those here, before closing. Durable bindings are checked again on claim.
    pub(super) fn plugin_origin_current(&self, slot: UiSlot, key: Option<&str>) -> bool {
        self.model_outlet_current(slot, key)
            && self.agent_tool_outlet_current(slot, key)
            && self.developer_outlet_current(slot, key)
            && self.context_outlet_current(slot, key)
            && self.market_outlet_current(slot, key)
            && self.collaboration_outlet_current(slot, key)
    }

    fn current_context_action(&self, action: &ContextAction) -> Option<&UiAction> {
        if action.revision
            != (
                self.desktop_plugins.archives.revision,
                self.navigation_revision,
            )
        {
            return None;
        }
        if !self.collaboration_outlet_current(action.slot, action.target.instance())
            || !self.context_outlet_current(action.slot, action.target.instance())
            || !self.market_outlet_current(action.slot, action.target.instance())
            || (Self::developer_slot(action.slot)
                && action.sequence != self.transcript.rows_revision)
        {
            return None;
        }
        if action.slot.browser_bound()
            && (action.browser.is_none() || self.browser_snapshot() != action.browser)
        {
            return None;
        }
        match (&action.connection, &self.node) {
            (Some(original), Some(node)) if original.same_connection(node) => {}
            (None, None) if action.slot.is_outlet() => {}
            _ => return None,
        }
        match action.target.as_ref() {
            ActionTarget::QueueItem { id } if !self.plugin_queue_item_current(id) => return None,
            ActionTarget::DraftAttachment { id, index, name }
                if !self.plugin_draft_attachment_current(id, *index, name) =>
            {
                return None;
            }
            _ => {}
        }
        let entry = if let ActionTarget::Session { id } = action.target.as_ref() {
            if self
                .session_row_plugin_binding(action.source.binding.scope, id)
                .as_ref()
                != Some(&action.source.binding)
            {
                return None;
            }
            self.desktop_plugins
                .entry(&action.source.key, action.slot)?
        } else {
            self.plugin_surface(&action.source, action.slot)?
        };
        if !self.display_condition(entry.view, &action.source.binding, Some(&action.target)) {
            return None;
        }
        if self
            .live_item_for(
                &action.source.key,
                &action.source.binding,
                action.target.instance(),
            )
            .is_some_and(|item| !item.visible)
        {
            return None;
        }
        let Contribution::Ui {
            action: Some(callback),
            ..
        } = entry.view
        else {
            return None;
        };
        // Static device navigation does not read a node or deliver a payload.
        let device_navigation = action.slot.is_outlet()
            && action.source.binding.scope == work_plugin_api::UiScope::Device
            && matches!(
                callback,
                UiAction::OpenPanel { .. } | UiAction::OpenSettings { .. }
            );
        if !device_navigation
            && !self
                .node
                .as_ref()
                .is_some_and(|n| n.is_local() || self.remote_online())
        {
            return None;
        }
        let is_form = matches!(entry.view,Contribution::Ui{component:Some(view),..} if view.requires_submit());
        if is_form != matches!(action.target.as_ref(), ActionTarget::Form { .. }) {
            return None;
        }
        if matches!(callback, UiAction::RunAction { .. })
            && !self.context_granted(entry.plugin, TAKE_UI_ACTION)
        {
            return None;
        }
        Some(callback)
    }

    pub(super) fn run_context_action(
        &mut self,
        mut action: ContextAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.plugin_origin_current(action.slot, action.target.instance()) {
            return;
        }
        let Some(callback) = self.current_context_action(&action) else {
            return;
        };
        if action.slot == UiSlot::WorkspaceSearchResultActions
            && action
                .target
                .instance()
                .and_then(|r| self.plugin_search_target(r, cx))
                .is_none()
        {
            return;
        }
        let target = match callback {
            UiAction::RunWorker {} => {
                self.dispatch_worker_action(
                    &action.source.key.plugin,
                    &action.source.key.contribution,
                    action.slot,
                    action.target.instance(),
                    cx,
                );
                return;
            }
            UiAction::RunAction { target } => Some(target.clone()),
            UiAction::OpenSettings { .. } | UiAction::OpenPanel { .. } => None,
            _ => return,
        };
        if let ActionTarget::Session { id } = action.target.as_ref() {
            if !self.local_session_plugins_available()
                || (action.slot == UiSlot::SessionTabMenu && !self.session_tabs.contains(id))
            {
                return;
            }
            let Some(index) = self
                .snapshot
                .sessions
                .iter()
                .position(|s| s.id == *id && s.visible())
            else {
                return;
            };
            if action.slot == UiSlot::SessionContextSections {
                self.close_session_context(window, cx);
            }
            if self.session != Some(index) {
                self.select_session(index, cx);
            }
            action.revision.1 = self.navigation_revision;
            if self.plugin_surface(&action.source, action.slot).is_none()
                || self.current_context_action(&action).is_none()
            {
                return;
            }
        }
        if matches!(&*action.target, ActionTarget::DraftSelection { .. })
            && !action
                .target
                .matches_snapshot(self.plugin_draft_selection())
        {
            return;
        }
        if matches!(&*action.target, ActionTarget::EditorSelection { .. })
            && !action
                .target
                .matches_snapshot(self.editor_plugin_selection(cx))
        {
            return;
        }
        if matches!(&*action.target, ActionTarget::Diff { .. })
            && !action.target.matches_snapshot(self.git_plugin_diff())
        {
            return;
        }
        if action.slot.is_outlet()
            && action.source.binding.scope == work_plugin_api::UiScope::Project
            && action.slot.file_outlet()
            && action.sequence != self.files.plugin_sequence()
        {
            return;
        }
        if matches!(
            &*action.target,
            ActionTarget::File { .. }
                | ActionTarget::Editor { .. }
                | ActionTarget::EditorSelection { .. }
                | ActionTarget::Diff { .. }
                | ActionTarget::Markdown { .. }
        ) && action.sequence != self.files.plugin_sequence()
        {
            return;
        }
        if action.slot.is_outlet() {
            if action.slot == UiSlot::AgentHistoryActions {
                self.close_session_context(window, cx);
            }
            if matches!(
                action.slot,
                UiSlot::CollaborationMemberActions
                    | UiSlot::CollaborationSessionActions
                    | UiSlot::CollaborationActivityItems
            ) && target.is_none()
            {
                self.close_node_share(window, cx);
            }
            if matches!(
                action.slot,
                UiSlot::SessionForkActions | UiSlot::SessionExportProviders
            ) {
                self.dismiss_session_menu(window);
            }
            if action.slot == UiSlot::SessionFilterProviders {
                self.close_session_filter_menu();
            }
            if action.slot == UiSlot::SessionSavedRowActions {
                self.dismiss_saved_conversations(window, cx);
            }
            if action.slot == UiSlot::ComposerAgentActions
                || action.slot == UiSlot::ComposerModelActions
                || action.slot == UiSlot::ModelPickerHeader
                || action.slot == UiSlot::ModelPickerFooter
                || action.slot == UiSlot::ModelPickerSections
                || action.slot == UiSlot::ModelRoutingProviders
            {
                self.composer.config.close_menu();
            }
            if action.slot == UiSlot::WorkspaceSearchResultActions
                && target.is_some()
                && !action
                    .target
                    .instance()
                    .is_some_and(|r| self.retain_plugin_search_target(r, cx))
            {
                return;
            }
            if self.workbench_search.open {
                self.close_workbench_search(window, cx);
            }
            if matches!(
                action.slot,
                UiSlot::SessionArchiveActions
                    | UiSlot::SessionImportProviders
                    | UiSlot::SessionCapabilitiesSections
            ) {
                self.close_session_management();
            }
            if self.settings_plugin_open()
                && target.is_some()
                && !self.exit_plugin_settings(window, cx)
            {
                return;
            }
        }
        if action.slot == UiSlot::ImageViewerActions {
            self.close_image_viewer(window, cx);
        }
        let Some(target) = target else {
            self.invoke_plugin(
                action.source,
                action.slot,
                action.revision,
                None,
                window,
                cx,
            );
            return;
        };
        let Some(panel) = self.resolve_panel_target(action.source.key.plugin.clone(), target)
        else {
            return;
        };
        if panel.binding != action.source.binding {
            return;
        }
        let Some(slot) = UiSlot::PANELS
            .iter()
            .copied()
            .find(|slot| self.plugin_surface(&panel, *slot).is_some())
        else {
            return;
        };
        // Drop the history snapshot at the click boundary. The panel never
        // receives the original block, URL or project attachment location.
        let payload =
            if let ActionTarget::Attachment { source, .. } = Rc::make_mut(&mut action.target) {
                let source = source.take();
                if self.context_granted(
                    &action.source.key.plugin,
                    work_plugin_api::READ_UI_ATTACHMENT,
                ) {
                    source.and_then(|s| s.bytes())
                } else {
                    None
                }
            } else {
                None
            };
        let editor = self.editor_gesture(&action, cx);
        // Never deliver a new gesture to an old port, even for the same tab.
        *self.plugin_ui.document_mut(slot) = None;
        self.show_plugin_panel(panel, window, cx);
        self.sync_plugin_panel(slot, true, self.plugin_panel_visible(slot, window), cx);
        if let Some(doc) = self.plugin_ui.document_mut(slot) {
            // Release unclaimed content even when the panel stays open. An
            // old timer only owns the exact request that scheduled it.
            let request = doc.request.clone();
            let timer = cx.background_executor().timer(ACTION_LIFETIME);
            cx.spawn(async move |this, cx| {
                timer.await;
                let _ = this.update(cx, |shell, cx| {
                    if let Some(document) = shell.plugin_ui.document_for_mut(&request)
                        && document.invocation.take().is_some_and(|v| v.card.is_some())
                    {
                        shell.repaint_transcript(cx);
                        cx.notify();
                    }
                });
            })
            .detach();
            doc.invocation = Some(Invocation {
                card: None,
                locating: false,
                editor,
                action,
                expires: Instant::now() + ACTION_LIFETIME,
                payload,
                reference: None,
            });
        }
    }

    fn invocation_current(&self, token: &Arc<()>, invocation: &Invocation, cx: &App) -> bool {
        if Instant::now() >= invocation.expires {
            return false;
        }
        let action = &invocation.action;
        let Some(UiAction::RunAction { target }) = self.current_context_action(action) else {
            return false;
        };
        let Some(doc) = self.plugin_ui.document_for(token) else {
            return false;
        };
        if doc.surface.key.plugin != action.source.key.plugin
            || doc.surface.key.contribution != *target
            || doc.surface.binding != action.source.binding
            || self.plugin_ui.surface(doc.slot) != Some(&doc.surface)
            || self.plugin_surface(&doc.surface, doc.slot).is_none()
        {
            return false;
        }
        match &*action.target {
            ActionTarget::DraftSelection { .. } => action
                .target
                .matches_snapshot(self.plugin_draft_selection()),
            ActionTarget::EditorSelection { .. } => action
                .target
                .matches_snapshot(self.editor_plugin_selection(cx)),
            ActionTarget::Diff { .. } if doc.slot != UiSlot::EditorTabs => {
                action.target.matches_snapshot(self.git_plugin_diff())
            }
            _ => true,
        }
    }

    pub(super) fn take_search_result(
        &mut self,
        token: &Arc<()>,
        reference: &str,
        cx: &App,
    ) -> Option<Value> {
        let pending = self.plugin_ui.document_for(token)?.invocation.as_ref()?;
        if pending.locating
            || pending.action.slot != UiSlot::WorkspaceSearchResultActions
            || pending.reference.as_deref() != Some(reference)
            || !self.context_granted(
                &pending.action.source.key.plugin,
                work_plugin_api::TAKE_SEARCH_RESULT,
            )
        {
            return None;
        }
        let invocation = self.plugin_ui.document_for_mut(token)?.invocation.take()?;
        if !self.invocation_current(token, &invocation, cx) {
            return None;
        }
        self.plugin_search_target(reference, cx)
    }

    pub(super) fn take_ui_action(&mut self, token: &Arc<()>, cx: &App) -> Option<Value> {
        let pending = &mut self.plugin_ui.document_for_mut(token)?.invocation;
        if pending.as_ref()?.reference.is_some() {
            return None;
        }
        let mut invocation = pending.take()?;
        if !self.invocation_current(token, &invocation, cx) {
            return None;
        }
        let action = &invocation.action;
        let mut result = json!({"action":action.source.key.contribution,"slot":action.slot,"context":action.target.as_ref()});
        if let Some(lease) = self.message_lease(action) {
            let reference = uuid::Uuid::new_v4().to_string();
            result["cardReference"] = json!(reference);
            invocation.reference = Some(reference);
            invocation.card = Some(Box::new(lease));
            self.plugin_ui.document_for_mut(token)?.invocation = Some(invocation);
            return Some(result);
        }
        if invocation.editor.is_some() {
            if self.editor_gesture(action, cx).as_ref() != invocation.editor.as_ref() {
                return None;
            }
            let reference = uuid::Uuid::new_v4().to_string();
            result["editorReference"] = json!(reference);
            invocation.reference = Some(reference);
            self.plugin_ui.document_for_mut(token)?.invocation = Some(invocation);
            return Some(result);
        }
        if action.slot == UiSlot::WorkspaceSearchResultActions {
            let reference = action.target.instance()?;
            self.plugin_search_target(reference, cx)?;
            if self.context_granted(
                &action.source.key.plugin,
                work_plugin_api::TAKE_SEARCH_RESULT,
            ) || self.context_granted(
                &action.source.key.plugin,
                work_plugin_api::LOCATE_SEARCH_RESULT,
            ) {
                invocation.reference = Some(reference.to_string());
                self.plugin_ui.document_for_mut(token)?.invocation = Some(invocation);
            }
            return Some(result);
        }
        if self.context_granted(
            &action.source.key.plugin,
            work_plugin_api::READ_UI_ATTACHMENT,
        ) && let Some(bytes) = invocation.bytes()
        {
            let reference = work_host::http::random_secret().ok()?;
            result["context"]["reference"] = json!(reference);
            result["context"]["size"] = json!(bytes.len());
            invocation.reference = Some(reference);
            self.plugin_ui.document_for_mut(token)?.invocation = Some(invocation);
        }
        Some(result)
    }
}

impl Invocation {
    fn bytes(&self) -> Option<&[u8]> {
        match self.action.target.as_ref() {
            ActionTarget::Image { raster, .. } => raster.as_bytes(0),
            _ => self.payload.as_deref(),
        }
    }
}

impl ActionTarget {
    fn matches_snapshot(&self, other: Option<Self>) -> bool {
        match (self, other) {
            (
                Self::DraftSelection {
                    text,
                    start,
                    end,
                    revision,
                },
                Some(Self::DraftSelection {
                    text: t,
                    start: s,
                    end: e,
                    revision: r,
                }),
            ) => *text == t && *start == s && *end == e && *revision == r,
            (
                Self::EditorSelection {
                    path,
                    start,
                    end,
                    text,
                    version,
                },
                Some(Self::EditorSelection {
                    path: p,
                    start: s,
                    end: e,
                    text: t,
                    version: v,
                }),
            ) => *version == v && *path == p && *start == s && *end == e && *text == t,
            (
                Self::Diff { path, staged, hunk },
                Some(Self::Diff {
                    path: p,
                    staged: s,
                    hunk: h,
                }),
            ) => *path == p && *staged == s && *hunk == h,
            _ => false,
        }
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AttachmentRead {
    reference: String,
    offset: usize,
}

impl Shell {
    pub(super) fn read_ui_attachment(
        &self,
        token: &Arc<()>,
        request: &AttachmentRead,
        cx: &App,
    ) -> Option<Value> {
        use base64::Engine as _;
        const CHUNK: usize = 24 * 1024;
        let invocation = self.plugin_ui.document_for(token)?.invocation.as_ref()?;
        if invocation.reference.as_ref() != Some(&request.reference)
            || !self.invocation_current(token, invocation, cx)
            || !self.context_granted(
                &invocation.action.source.key.plugin,
                work_plugin_api::READ_UI_ATTACHMENT,
            )
        {
            return None;
        }
        let bytes = invocation.bytes()?;
        let slice = bytes.get(request.offset..)?;
        let chunk = &slice[..slice.len().min(CHUNK)];
        Some(
            json!({"base64":base64::engine::general_purpose::STANDARD.encode(chunk),"next":request.offset+chunk.len(),"done":chunk.len()==slice.len()}),
        )
    }
}

#[cfg(all(test, feature = "ui-tests"))]
mod tests {
    use super::*;
    use crate::shell::{desktop_plugins::Store, workbench::Workbench};
    use work_plugin_api::READ_UI_ATTACHMENT;

    fn fixture(grants: &[&str]) -> Store {
        Store(serde_json::from_value(json!({"revision":1,"records":[{
            "manifest":{"schemaVersion":2,"id":"action-kit","name":"Test","version":"1.0.0","engines":{"work":"*"},"contributions":[
                {"type":"ui","id":"panel","title":"Tools","slot":"workspace.bottom.panels","scope":"project"},
                {"type":"ui","id":"compare","title":"Compare","slot":"file.tree.menu","scope":"project","action":{"type":"runAction","target":"panel"}},
                {"type":"ui","id":"image","title":"Image","slot":"image.viewer.actions","scope":"project","action":{"type":"runAction","target":"panel"}},
                {"type":"ui","id":"badge","title":"Badge","slot":"nested.components"}],
                "slots":{"contributions":[
                    {"id":"a","target":{"owner":"workrpi.host","slot":"sidebar-footer"},"component":"badge"},
                    {"id":"b","target":{"owner":"workrpi.host","slot":"sidebar-footer"},"operation":"replace","component":"badge"},
                    {"id":"future","target":{"owner":"workrpi.host","slot":"future-only"},"component":"badge"},
                    {"id":"wrong","target":{"owner":"workrpi.host","slot":"home-cards"},"key":"unexpected","component":"badge"}]}
            },"enabled":true,"sha256":"a".repeat(64),"inspector_grants":grants
        }]})).unwrap())
    }

    #[gpui::test]
    fn slot_diagnostics_do_not_mount_or_invalidate_chat_for_sidebar_only_placements(
        cx: &mut gpui::TestAppContext,
    ) {
        let cx = super::super::plugin_tabs_fixture(cx, false, false);
        cx.update(|window, cx| {
            let view = Workbench::from_window(window, cx)
                .unwrap()
                .read(cx)
                .active();
            view.update(cx, |shell, _| {
                shell.desktop_plugins.set_archives(fixture(&[]));
                let info = shell.desktop_plugin_slots(Some("action-kit")).unwrap();
                assert_eq!(info["slots"].as_array().unwrap().len(), 277);
                assert_eq!(info["hostSlots"].as_array().unwrap().len(), 10);
                assert_eq!(info["contributions"][1]["state"], "grantRequired");
                assert_eq!(info["placements"][0]["state"], "replaced");
                assert_eq!(info["placements"][1]["state"], "eligible");
                assert_eq!(info["placements"][2]["state"], "unknownSlot");
                assert_eq!(info["placements"][3]["state"], "keyMismatch");
                assert!(!shell.desktop_plugins.has_transcript_outlets());
                assert!(shell.desktop_plugins.nested.0.borrow().roots.is_empty());
                assert!(shell.desktop_plugin_slots(Some("missing")).is_err());
            });
        });
    }

    #[gpui::test]
    fn actions_require_a_fresh_document_connection_and_explicit_grant(
        cx: &mut gpui::TestAppContext,
    ) {
        let root = tempfile::tempdir().unwrap();
        let cx = super::super::plugin_tabs_fixture(cx, false, false);
        cx.update(|window, cx| {
            let view = Workbench::from_window(window, cx)
                .unwrap()
                .read(cx)
                .active();
            view.update(cx, |shell, cx| {
                shell.node = Some(crate::data::Node::share_test_node(root.path()));
                let slot = UiSlot::FileTreeMenu;
                let file = ActionTarget::File {
                    path: "src/main.rs".into(),
                    directory: false,
                };
                shell.desktop_plugins.set_archives(fixture(&[]));
                assert!(shell.context_actions(slot, file.clone()).is_empty());
                shell
                    .desktop_plugins
                    .set_archives(fixture(&[TAKE_UI_ACTION]));
                assert!(
                    shell
                        .context_actions(
                            slot,
                            ActionTarget::File {
                                path: "../secret".into(),
                                directory: false
                            }
                        )
                        .is_empty()
                );
                let open = |shell: &mut Shell, window: &mut Window, cx: &mut Context<Shell>| {
                    let action = shell.context_actions(slot, file.clone()).pop().unwrap().1;
                    shell.run_context_action(action, window, cx);
                    shell
                        .plugin_ui
                        .document(UiSlot::BottomPanels)
                        .unwrap()
                        .request
                        .clone()
                };
                let first = open(shell, window, cx);
                let second = open(shell, window, cx);
                assert!(!Arc::ptr_eq(&first, &second));
                assert!(shell.take_ui_action(&first, cx).is_none());
                let expected = json!({"slot":"file.tree.menu","action":"compare",
                    "context":{"kind":"file","directory":false,"path":"src/main.rs"}});
                assert_eq!(shell.take_ui_action(&second, cx).unwrap(), expected);
                assert!(shell.take_ui_action(&second, cx).is_none());
                let expired = open(shell, window, cx);
                shell
                    .plugin_ui
                    .document_for_mut(&expired)
                    .unwrap()
                    .invocation
                    .as_mut()
                    .unwrap()
                    .expires = Instant::now();
                assert!(shell.take_ui_action(&expired, cx).is_none());
                let suspended = open(shell, window, cx);
                shell
                    .plugin_ui
                    .document_for_mut(&suspended)
                    .unwrap()
                    .sync_mount(false);
                assert!(shell.take_ui_action(&suspended, cx).is_none());
                let old = open(shell, window, cx);
                shell.navigation_revision += 1;
                assert!(shell.take_ui_action(&old, cx).is_none());
                let revoked = open(shell, window, cx);
                shell.desktop_plugins.set_archives(fixture(&[]));
                assert!(shell.take_ui_action(&revoked, cx).is_none());
                shell
                    .desktop_plugins
                    .set_archives(fixture(&[TAKE_UI_ACTION]));
                let stale = open(shell, window, cx);
                shell.node = Some(crate::data::Node::column_test_node());
                assert!(shell.take_ui_action(&stale, cx).is_none());
            });
        });
    }

    #[gpui::test]
    fn clicking_image_action_opens_the_target_dock_and_closes_the_viewer(
        cx: &mut gpui::TestAppContext,
    ) {
        use crate::shell::message_attachments::image_viewer::ImageEntry;
        let root = tempfile::tempdir().unwrap();
        let cx = super::super::plugin_tabs_fixture(cx, false, false);
        let view = cx.update(|window, cx| {
            let view = Workbench::from_window(window, cx)
                .unwrap()
                .read(cx)
                .active();
            view.update(cx, |shell, cx| {
                shell.node = Some(crate::data::Node::share_test_node(root.path()));
                shell
                    .desktop_plugins
                    .set_archives(fixture(&[TAKE_UI_ACTION]));
                let image = Arc::new(RenderImage::new([image::Frame::new(
                    image::RgbaImage::new(128, 100),
                )]));
                shell.open_image_viewer(
                    Arc::from([ImageEntry::new("test.png".into(), || None)]),
                    0,
                    image,
                    window,
                    cx,
                );
            });
            view
        });
        cx.run_until_parked();
        let button = cx
            .debug_bounds("plugin-action/image.viewer.actions/action-kit/image")
            .unwrap();
        assert!(button.size.width > px(0.));
        cx.simulate_click(button.center(), Default::default());
        cx.run_until_parked();
        cx.update(|_, cx| {
            let shell = view.read(cx);
            assert!(!shell.attachment_panel.image_viewer_open());
            assert!(shell.plugin_ui.dock_open(UiSlot::BottomPanels));
        });
    }

    #[gpui::test]
    fn image_data_is_separately_granted_and_limited_to_the_initiating_panel(
        cx: &mut gpui::TestAppContext,
    ) {
        let root = tempfile::tempdir().unwrap();
        let cx = super::super::plugin_tabs_fixture(cx, false, false);
        cx.update(|window, cx| {
            let view = Workbench::from_window(window, cx)
                .unwrap()
                .read(cx)
                .active();
            view.update(cx, |shell, cx| {
                shell.node = Some(crate::data::Node::share_test_node(root.path()));
                let open = |shell: &mut Shell, window: &mut Window, cx: &mut Context<Shell>| {
                    let raster = Arc::new(RenderImage::new([image::Frame::new(
                        image::RgbaImage::new(128, 100),
                    )]));
                    let action = shell
                        .context_actions(
                            UiSlot::ImageViewerActions,
                            ActionTarget::Image {
                                name: "a.png".into(),
                                index: 0,
                                width: 128,
                                height: 100,
                                raster,
                            },
                        )
                        .pop()
                        .unwrap()
                        .1;
                    shell.run_context_action(action, window, cx);
                    shell
                        .plugin_ui
                        .document(UiSlot::BottomPanels)
                        .unwrap()
                        .request
                        .clone()
                };
                shell
                    .desktop_plugins
                    .set_archives(fixture(&[TAKE_UI_ACTION]));
                let first = open(shell, window, cx);
                let metadata = shell.take_ui_action(&first, cx).unwrap();
                assert!(metadata["context"].get("reference").is_none());
                assert!(metadata["context"].get("raster").is_none());
                shell
                    .desktop_plugins
                    .set_archives(fixture(&[TAKE_UI_ACTION, READ_UI_ATTACHMENT]));
                let token = open(shell, window, cx);
                let info = shell.take_ui_action(&token, cx).unwrap();
                let mut read = AttachmentRead {
                    reference: info["context"]["reference"].as_str().unwrap().into(),
                    offset: 0,
                };
                assert!(shell.take_ui_action(&token, cx).is_none());
                assert!(shell.read_ui_attachment(&first, &read, cx).is_none());
                let chunk = shell.read_ui_attachment(&token, &read, cx).unwrap();
                assert_eq!(chunk["next"], 24576);
                assert_eq!(chunk["done"], false);
                read.offset = 51201;
                assert!(shell.read_ui_attachment(&token, &read, cx).is_none());
                read.offset = 51200;
                assert_eq!(
                    shell.read_ui_attachment(&token, &read, cx).unwrap()["done"],
                    true
                );
                shell
                    .desktop_plugins
                    .set_archives(fixture(&[TAKE_UI_ACTION]));
                assert!(shell.read_ui_attachment(&token, &read, cx).is_none());
            });
        });
    }
}

#[cfg(all(test, feature = "ui-tests"))]
#[gpui::test]
fn quick_tools_bind_row_filters_and_draft_revision(cx: &mut gpui::TestAppContext) {
    use crate::shell::{desktop_plugins::Store, workbench::Workbench};
    let root = tempfile::tempdir().unwrap();
    let cx = super::plugin_tabs_fixture(cx, false, false);
    let mut manifest: Value = serde_json::from_str(include_str!(
        "../../../../../examples/work-plugin-quick-tools/plugin.json"
    ))
    .unwrap();
    // The sample targets the next release. Only this in-memory fixture runs in a development host.
    manifest["engines"]["work"] = json!(super::super::HOST_VERSION);
    let store=Store(serde_json::from_value(json!({"revision":1,"records":[{"manifest":manifest,"enabled":true,"sha256":"b".repeat(64),"inspector_grants":[TAKE_UI_ACTION]}]})).unwrap());
    cx.update(|window, cx| {
        let view = Workbench::from_window(window, cx)
            .unwrap()
            .read(cx)
            .active();
        view.update(cx, |shell, cx| {
            shell.node = Some(crate::data::Node::share_test_node(root.path()));
            shell.desktop_plugins.set_archives(store);
            shell.snapshot.sessions[1].pinned = true;
            let target = |index: usize| ActionTarget::Session {
                id: shell.snapshot.sessions[index].id.clone(),
            };
            assert!(
                shell
                    .context_actions(UiSlot::SessionRowDecorations, target(0))
                    .is_empty()
            );
            let row = shell.context_actions(UiSlot::SessionRowDecorations, target(1));
            assert_eq!(row.len(), 1);
            assert_eq!(
                row[0].1.source.binding.session.as_deref(),
                Some("architecture")
            );
            let stale = shell
                .context_actions(UiSlot::SessionRowActions, target(1))
                .remove(0)
                .1;
            shell.snapshot.sessions[1].archived = true;
            assert!(shell.current_context_action(&stale).is_none());
            let key = shell.draft_key();
            let input = &mut shell.drafts.edit(key).input;
            input.replace(None, "测试🌱");
            input.select_all();
            let target = shell.plugin_draft_selection().unwrap();
            let action = shell
                .context_actions(UiSlot::ComposerSelectionActions, target)
                .remove(0)
                .1;
            shell.run_context_action(action.clone(), window, cx);
            let token = shell
                .plugin_ui
                .document(UiSlot::FloatingPanel)
                .unwrap()
                .request
                .clone();
            let result = shell.take_ui_action(&token, cx).unwrap();
            assert_eq!(result["context"]["text"], "测试🌱");
            assert_eq!(result["context"]["end"], 10);
            shell.run_context_action(action, window, cx);
            let token = shell
                .plugin_ui
                .document(UiSlot::FloatingPanel)
                .unwrap()
                .request
                .clone();
            shell.drafts.edit(key).input.replace(None, "Changed");
            assert!(shell.take_ui_action(&token, cx).is_none());
        });
    });
}

#[cfg(all(test, feature = "ui-tests"))]
#[gpui::test]
fn search_result_is_claimable_only_once_by_the_clicked_panel(cx: &mut gpui::TestAppContext) {
    use crate::shell::{desktop_plugins::Store, workbench::Workbench};
    let dir = tempfile::tempdir().unwrap();
    let cx = super::plugin_tabs_fixture(cx, false, false);
    let view=cx.update(|window,cx|{
        window.activate_window();
        let view=Workbench::from_window(window,cx).unwrap().read(cx).active();
        view.update(cx,|shell,cx|{
            shell.node=Some(crate::data::Node::share_test_node(dir.path()));
            shell.desktop_plugins.set_archives(Store(serde_json::from_value(json!({"revision":2,"records":[{"enabled":true,"inspector_grants":[TAKE_UI_ACTION,work_plugin_api::TAKE_SEARCH_RESULT],"sha256":"a".repeat(64),"manifest":{"schemaVersion":2,"version":"1.0.0","id":"lookup","name":"Lookup","engines":{"work":"*"},"contributions":[
                {"type":"ui","slot":"workspace.bottom.panels","scope":"project","id":"details","title":"Details"},
                {"type":"ui","slot":"workspace.search.result.actions","scope":"project","id":"inspect","title":"Inspect","action":{"type":"runAction","target":"details"}},
                {"type":"ui","slot":"workspace.search.providers","scope":"project","id":"candidate","title":"unique-demo-target","action":{"type":"openPanel","target":"details"}}
            ]}}]})).unwrap()));
            shell.open_workbench_search(window,cx);
            shell.search.set_value("unique-demo-target");
            cx.notify();
        });view
    });
    cx.run_until_parked();
    let target = cx
        .debug_bounds("plugin-action/workspace.search.result.actions/lookup/inspect")
        .unwrap();
    cx.simulate_click(target.center(), Default::default());
    cx.run_until_parked();
    cx.update(|_, cx| {
        view.update(cx, |shell, cx| {
            assert!(!shell.workbench_search.open);
            let token = shell
                .plugin_ui
                .document(UiSlot::BottomPanels)
                .unwrap()
                .request
                .clone();
            let value = shell.take_ui_action(&token, cx).unwrap();
            assert!(!value.to_string().contains("unique-demo-target"));
            assert!(shell.take_ui_action(&token, cx).is_none());
            let reference = value["context"]["instance"].as_str().unwrap();
            assert!(
                shell
                    .take_search_result(&Arc::new(()), reference, cx)
                    .is_none()
            );
            assert!(shell.take_search_result(&token, "wrong", cx).is_none());
            assert_eq!(
                shell.take_search_result(&token, reference, cx),
                Some(json!({"kind":"plugin"}))
            );
            assert!(shell.take_search_result(&token, reference, cx).is_none());
        })
    });
}
