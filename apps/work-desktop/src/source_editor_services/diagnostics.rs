//! Single-owner markers for the current editor offer. The input component
//! resets its diagnostics on edits. Clear them on other owner changes as well.
use super::*;
use gpui_component::highlighter::{Diagnostic, DiagnosticSeverity};
use work_core::components::editor::{Item, Kind};

pub(in crate::shell::project_files) struct Marks {
    reference: String,
    input: Entity<InputState>,
}

fn diagnostics(
    text: &gpui_component::input::Rope,
    label: &'static str,
    items: &[Item],
) -> Vec<Diagnostic> {
    let mut rows = items
        .iter()
        .filter_map(|item| {
            if item.kind != Kind::Diagnostic {
                return None;
            }
            let range = item.range?;
            if range.start >= range.end || range.end as usize > text.len() {
                return None;
            }
            let start = text.offset_to_position(range.start as usize);
            let end = text.offset_to_position(range.end as usize);
            if start.line != end.line
                || text.position_to_offset(&start) != range.start as usize
                || text.position_to_offset(&end) != range.end as usize
            {
                return None;
            }
            let severity = match item.style.as_deref() {
                Some("error") => DiagnosticSeverity::Error,
                Some("warning") => DiagnosticSeverity::Warning,
                _ => DiagnosticSeverity::Info,
            };
            // GPUI treats a hover message as Markdown. Keep all plugin text in
            // the host's plain-text suggestion list, never in that popover.
            Some(Diagnostic::new(start..end, label).with_severity(severity))
        })
        .collect::<Vec<_>>();
    // GPUI's diagnostic tree is ordered by end offset. Leave overlapping
    // alternatives in the review list instead of masking another marker.
    rows.sort_by_key(|r| (r.range.start, r.range.end));
    let mut last = None;
    rows.retain(|row| {
        if last.is_some_and(|end| end > row.range.start) {
            return false;
        }
        last = Some(row.range.end);
        true
    });
    rows
}

impl Shell {
    pub(super) fn can_mark(&self, doc: &Document, items: &[Item], cx: &gpui::App) -> bool {
        if self.files.service_marks.is_some() {
            return true;
        }
        let input = doc.input.read(cx);
        input.diagnostics().is_some_and(|set| set.is_empty())
            && items.iter().any(|item| {
                item.kind == Kind::Diagnostic
                    && item.range.is_some_and(|r| {
                        r.start < r.end
                            && doc
                                .value
                                .get(r.start as usize..r.end as usize)
                                .is_some_and(|s| !s.contains(['\n', '\r']))
                    })
            })
    }
    pub(super) fn toggle_marks(&mut self, cx: &mut Context<Self>) {
        if self.files.service_marks.is_some() {
            self.clear_marks(cx);
            return;
        }
        let Some((_, items)) = self.current_editor_offer(cx) else {
            return;
        };
        let Some(reference) = self.editor_offer_identity().map(str::to_owned) else {
            return;
        };
        let Some((doc, _)) = self.plugin_editor() else {
            return;
        };
        let input = doc.input.clone();
        let label = self.tr(
            "请在插件建议中查看诊断详情",
            "See plugin suggestions for details",
        );
        let installed = input.update(cx, |state, cx| {
            let rows = diagnostics(state.text(), label, items);
            let Some(set) = state.diagnostics_mut() else {
                return false;
            };
            if !set.is_empty() || rows.is_empty() {
                return false;
            }
            set.extend(rows);
            cx.notify();
            true
        });
        if installed {
            self.files.service_marks = Some(Marks { reference, input });
            cx.notify();
        }
    }
    pub(in crate::shell) fn sync_editor_marks(&mut self, cx: &mut Context<Self>) {
        if let Some(marks) = &self.files.service_marks
            && (self.editor_offer_identity() != Some(&marks.reference)
                || self.current_editor_offer(cx).is_none())
        {
            self.clear_marks(cx);
        }
    }
    fn clear_marks(&mut self, cx: &mut Context<Self>) {
        if let Some(marks) = self.files.service_marks.take() {
            marks.input.update(cx, |state, cx| {
                if let Some(set) = state.diagnostics_mut()
                    && !set.is_empty()
                {
                    set.clear();
                    cx.notify();
                }
            });
            cx.notify();
        }
    }
}

#[cfg(test)]
#[test]
fn diagnostics_map_utf8_without_rendering_plugin_markdown() {
    let label = "See suggestions";
    let offer=work_core::components::editor::Offer::parse(serde_json::json!({"reference":"fixture","items":[
      {"kind":"diagnostic","title":"![untrusted](file:///example)","range":{"start":4,"end":7},"style":"warning"},
      {"kind":"diagnostic","title":"empty","range":{"start":7,"end":7}},
      {"kind":"diagnostic","title":"first","range":{"start":0,"end":4},"style":"error"}
    ]})).unwrap();
    let rows = diagnostics(
        &gpui_component::input::Rope::from("🌱树"),
        label,
        &offer.items,
    );
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].severity, DiagnosticSeverity::Error);
    assert_eq!(rows[1].severity, DiagnosticSeverity::Warning);
    assert_eq!(rows[1].range, Position::new(0, 1)..Position::new(0, 2));
    assert!(rows.iter().all(|row| row.message.as_ref() == label));
}
