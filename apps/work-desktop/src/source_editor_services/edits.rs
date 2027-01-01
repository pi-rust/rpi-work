//! Host-owned review of inert editor proposals. Never open, save or fetch a file.
use super::*;
use crate::{data::Node, shell::document_preview::Format};
use std::{collections::BTreeMap, fmt::Write, time::Duration};
use work_core::components::editor::{Edit as ServiceEdit, Item, Kind};

#[path = "edits/plan.rs"]
mod plan;

const REVIEW_NOTICE: Duration = Duration::from_secs(5);

#[derive(PartialEq, Eq)]
struct Revision {
    input: Entity<InputState>,
    version: u64,
    sequence: u64,
    value: SharedString,
    base: String,
    crlf: bool,
    cursor: usize,
    selection_revision: u64,
    selection: Range<usize>,
}

struct Target {
    id: DocumentId,
    original: Revision,
    // A rename can affect only other tabs. Still bind the initiating editor.
    patch: Option<plan::Patch>,
}

struct Review {
    node: Node,
    scope: lookup::Scope,
    root: String,
    active: DocumentId,
    navigation: u64,
    archives: u64,
    targets: Vec<Target>,
    pages: Vec<String>,
}

fn utf16_range(input: &InputState, bytes: Range<usize>) -> Option<Range<usize>> {
    let text = input.text();
    text.try_slice(bytes.clone()).ok()?;
    let convert = |offset| {
        let units = text.offset_to_offset_utf16(offset);
        (text.offset_utf16_to_offset(units) == offset).then_some(units)
    };
    Some(convert(bytes.start)?..convert(bytes.end)?)
}

impl Shell {
    fn service_revision(
        &self,
        id: &DocumentId,
        scope: &lookup::Scope,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Revision> {
        let document = self.files.documents.get(id)?;
        if id.project != scope.project
            || !plugin_relative_path(&id.path)
            || document.scope.as_ref() != Some(scope)
            || !self
                .files
                .source_tabs
                .get(&id.project)?
                .paths
                .contains(&id.path)
            || (Format::for_path(&id.path).is_some() && !self.files.show_source.contains(id))
            || !self.source_writable(id, cx)
            || document.saving.is_some()
            || document.value.len() > PROJECT_TEXT_MAX_BYTES
            || document.value.contains('\0')
        {
            return None;
        }
        // The saved value is normalized for editing, but the node's baseline
        // digest covers the actual on-disk line endings.
        let base = if document.crlf {
            digest(&document.saved.replace("\r\n", "\n").replace('\n', "\r\n"))
        } else {
            digest(&document.saved)
        };
        if document.sha256 != base {
            return None;
        }
        document.input.update(cx, |input, cx| {
            if input.marked_text_range(window, cx).is_some() || input.value() != document.value {
                return None;
            }
            let selection = input.selected_text_range(false, window, cx)?.range;
            let cursor = input.cursor();
            if !document.value.is_char_boundary(cursor) {
                return None;
            }
            let bytes = input.text().offset_utf16_to_offset(selection.start)
                ..input.text().offset_utf16_to_offset(selection.end);
            if ![bytes.start, bytes.end].contains(&cursor)
                || (!bytes.is_empty()).then_some(&bytes) != document.selection.as_ref()
                || utf16_range(input, bytes)? != selection
            {
                return None;
            }
            Some(Revision {
                input: document.input.clone(),
                version: document.edit_revision,
                sequence: document.sequence,
                value: document.value.clone(),
                base,
                crlf: document.crlf,
                cursor,
                selection_revision: document.selection_revision,
                selection,
            })
        })
    }

    pub(super) fn review_service_edits(
        &mut self,
        plugin: &str,
        item: &Item,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.editor_item_current(plugin, item, cx) {
            return;
        }
        let Some(review) = Review::prepare(self, item, window, cx) else {
            self.reject_service_edits(cx);
            return;
        };
        review.prompt(self, plugin.to_owned(), item.clone(), 0, window, cx);
    }

    fn reject_service_edits(&mut self, cx: &mut Context<Self>) {
        self.clear_editor_offer(cx);
        self.show_workbench_notice(self.tr(
            "未应用修改。请确认所有目标源码标签页仍可编辑，再重新请求建议。",
            "No changes applied. Check that all source tabs are still editable and request a new suggestion.",
        ), REVIEW_NOTICE, cx);
    }
}

impl Review {
    fn prepare(
        shell: &Shell,
        item: &Item,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) -> Option<Self> {
        let node = shell.node.as_ref().filter(|node| node.is_local())?;
        let scope = shell.file_plugin_scope()?;
        let (document, active) = shell.plugin_editor()?;
        if let Some(span) = item.range {
            let bytes = span.start as usize..span.end as usize;
            document.value.get(bytes.clone())?;
            utf16_range(document.input.read(cx), bytes)?;
        }
        if !matches!(
            item.kind,
            Kind::Formatting
                | Kind::Completion
                | Kind::InlineCompletion
                | Kind::QuickFix
                | Kind::Rename
        ) || item.edits.is_empty()
            || item.path.is_some()
        {
            return None;
        }
        let mut groups = BTreeMap::<&str, Vec<&ServiceEdit>>::new();
        groups.entry(&active.path).or_default();
        for edit in &item.edits {
            let path = edit.path.as_deref().unwrap_or(&active.path);
            if item.kind != Kind::Rename && path != active.path {
                return None;
            }
            groups.entry(path).or_default().push(edit);
        }
        let mut targets = Vec::new();
        let mut preview = String::new();
        for (path, mut edits) in groups {
            let id = DocumentId {
                project: active.project.clone(),
                path: path.to_owned(),
            };
            let original = shell.service_revision(&id, scope, window, cx)?;
            let patch = if edits.is_empty() {
                None
            } else {
                writeln!(preview, "@@ {path:?} @@").ok()?;
                let patch =
                    plan::prepare(&original.value, original.crlf, &mut edits, &mut preview)?;
                let input = original.input.read(cx);
                for edit in edits {
                    utf16_range(input, edit.range.start as usize..edit.range.end as usize)?;
                }
                Some(patch)
            };
            targets.push(Target {
                id,
                original,
                patch,
            });
        }
        Some(Self {
            node: node.clone(),
            scope: scope.clone(),
            root: shell.snapshot.projects.get(shell.project?)?.path.clone(),
            active,
            navigation: shell.navigation_revision,
            archives: shell.desktop_plugins.archives.revision,
            targets,
            pages: plan::pages(&preview),
        })
    }

    fn same_owner(&self, shell: &Shell) -> bool {
        shell
            .node
            .as_ref()
            .is_some_and(|node| node.is_local() && self.node.same_connection(node))
            && shell.desktop_plugins.archives.revision == self.archives
            && shell.navigation_revision == self.navigation
            && shell.file_plugin_scope() == Some(&self.scope)
            && shell
                .project
                .and_then(|i| shell.snapshot.projects.get(i))
                .is_some_and(|p| p.path == self.root)
            && shell
                .plugin_editor()
                .is_some_and(|(_, id)| id == self.active)
    }

    fn current(&self, shell: &Shell, window: &mut Window, cx: &mut Context<Shell>) -> bool {
        self.same_owner(shell)
            && self.targets.iter().all(|target| {
                shell
                    .service_revision(&target.id, &self.scope, window, cx)
                    .as_ref()
                    == Some(&target.original)
            })
    }

    fn prompt(
        self,
        shell: &Shell,
        plugin: String,
        item: Item,
        page: usize,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) {
        let last = page + 1 == self.pages.len();
        let action = if last {
            shell.tr("应用到缓冲区", "Apply to Buffers")
        } else {
            shell.tr("下一页", "Next Page")
        };
        let files = self
            .targets
            .iter()
            .filter(|target| target.patch.is_some())
            .count();
        let title = format!(
            "{} ({}/{})",
            shell.tr("审核未保存的修改", "Review Unsaved Edits"),
            page + 1,
            self.pages.len()
        );
        let detail = format!(
            "{plugin} · {} {files} · {} {}\n{}\n{}",
            shell.tr("文件数", "Files"),
            shell.tr("修改数", "Edits"),
            item.edits.len(),
            shell.tr(
                "仅更新编辑器，可在各文件中撤销。",
                "Buffers only. Undo separately in each file."
            ),
            self.pages[page]
        );
        let answer = window.prompt(
            PromptLevel::Warning,
            &title,
            Some(&detail),
            &[
                PromptButton::cancel(shell.tr("取消", "Cancel")),
                PromptButton::ok(action),
            ],
            cx,
        );
        let generation = shell.editor_offer_identity().map(str::to_owned);
        let expected = shell
            .desktop_plugins
            .archives
            .records()
            .iter()
            .find(|record| record.manifest.id == plugin)
            .map(|r| r.sha256.clone());
        let executor = cx.background_executor().clone();
        cx.spawn_in(window, async move |this, cx| {
            let approved = answer.await == Ok(1);
            // Initial bridge admission ended before the user reviewed these changes.
            // Hold the read guard from a fresh disk check through final application.
            let guard = if approved && last {
                let Some(digest) = expected else {
                    return;
                };
                let id = plugin.clone();
                let revision = self.archives;
                Some(
                    executor
                        .spawn(async move {
                            work_host::plugins::Store::admit_inspector_call(
                                revision,
                                &id,
                                &digest,
                                work_plugin_api::OFFER_EDITOR_SERVICES,
                            )
                        })
                        .await,
                )
            } else {
                None
            };
            let _ = this.update_in(cx, move |shell, window, cx| {
                if generation.is_none()
                    || shell.editor_offer_identity() != generation.as_deref()
                    || !shell.editor_item_current(&plugin, &item, cx)
                    || !self.same_owner(shell)
                {
                    return;
                }
                if !approved {
                    shell.clear_editor_offer(cx);
                } else if !last && self.current(shell, window, cx) {
                    self.prompt(shell, plugin, item, page + 1, window, cx);
                } else if last
                    && guard.as_ref().is_some_and(Result::is_ok)
                    && self.apply(shell, window, cx)
                {
                    shell.clear_editor_offer(cx);
                } else {
                    shell.reject_service_edits(cx);
                }
            });
        })
        .detach();
    }

    // No yield between the all-target preflight and these edits. InputState
    // silently ignores replacements on a disabled widget, so verify readback
    // and reverse earlier splices before GPUI dispatches any change events.
    fn apply(&self, shell: &Shell, window: &mut Window, cx: &mut Context<Shell>) -> bool {
        if !self.current(shell, window, cx) {
            return false;
        }
        for (index, target) in self.targets.iter().enumerate() {
            if !target.splice(false, window, cx) {
                for previous in self.targets[..index].iter().rev() {
                    previous.splice(true, window, cx);
                }
                return false;
            }
        }
        true
    }
}

impl Target {
    fn splice(&self, revert: bool, window: &mut Window, cx: &mut Context<Shell>) -> bool {
        let Some(patch) = &self.patch else {
            return true;
        };
        let (range, replacement, expected) = if revert {
            (
                patch.replacement.clone(),
                &self.original.value[patch.bytes.clone()],
                self.original.value.as_ref(),
            )
        } else {
            (
                patch.bytes.clone(),
                &patch.after[patch.replacement.clone()],
                patch.after.as_str(),
            )
        };
        self.original.input.update(cx, |input, cx| {
            let Some(units) = utf16_range(input, range) else {
                return false;
            };
            input.replace_text_in_range(Some(units), replacement, window, cx);
            input.value().as_ref() == expected
        })
    }
}

#[cfg(test)]
#[path = "edits/tests.rs"]
mod tests;
