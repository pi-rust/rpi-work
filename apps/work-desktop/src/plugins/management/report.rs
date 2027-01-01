//! A numeric projection, never a serialized debugger, plugin record or event.
use super::super::{Arc, Context, Debugger, Div, Metrics, Shell, Totals};
use gpui::{div, prelude::*};
use serde_json::{Value, json};
use std::time::Duration;

const NOTICE: Duration = Duration::from_secs(5);
fn summary(totals: &Totals) -> Value {
    json!({"calls":totals.calls,"errors":totals.errors,"totalUs":totals.total_us,"peakUs":totals.peak_us})
}
impl Shell {
    fn diagnostics_for(&self, request: &Arc<()>) -> Option<&Debugger> {
        let debugger = self.resource_settings.plugins.debugger.as_ref()?;
        let registry = &self.desktop_plugins.archives;
        (self.settings.open
            && self.automation_section() == Some("settings-plugin-management")
            && !self.resource_settings.plugins.layout_open
            && !self.desktop_plugins.preferences.safe_mode()
            && Arc::ptr_eq(&debugger.request, request)
            && debugger
                .local
                .as_ref()
                .is_some_and(|scope| scope.current(self))
            && registry
                .records()
                .iter()
                .any(|record| record.enabled && debugger.current(record, registry.revision)))
        .then_some(debugger)
    }
    fn diagnostic_counts(&self, request: &Arc<()>) -> Option<Vec<u8>> {
        let debugger = self.diagnostics_for(request)?;
        let page = &self.resource_settings.plugins;
        let device = match &debugger.metrics {
            Metrics::Ready(totals) => Some(summary(totals)),
            _ => None,
        };
        let project = page
            .project_metrics
            .scope
            .as_ref()
            .filter(|scope| scope.current(self))
            .and_then(|_| page.project_metrics.totals.get(&debugger.plugin))
            .map(summary);
        let panel = page
            .permission_trace
            .as_ref()
            .filter(|trace| trace.matches(self, &debugger.plugin))
            .map(|trace| {
                let mut totals = Totals::default();
                for entry in &trace.entries {
                    totals.record(entry.elapsed, !entry.ok);
                }
                summary(&totals)
            });
        serde_json::to_vec_pretty(&json!({"schemaVersion":1,"panel":panel,"device":device,"project":project,"eventCount":debugger.events.count})).ok()
    }
    pub(in super::super) fn diagnostic_export_button(
        &self,
        debugger: &Debugger,
        cx: &Context<Self>,
    ) -> Div {
        let request = debugger.request.clone();
        let enabled = self.diagnostics_for(&request).is_some();
        let button = self
            .catalog_text_action(
                "debug-export-counts",
                self.tr("导出诊断计数和耗时…", "Export counts and timings…"),
                enabled,
            )
            .debug_selector(|| "export-debug-counts".into())
            .when(enabled, |button| {
                button.on_click(cx.listener(move |shell, _, _, cx| {
                    if shell.diagnostics_for(&request).is_none() {
                        return;
                    }
                    let request = request.clone();
                    let picker = cx.prompt_for_new_path(
                        std::path::Path::new("."),
                        Some("plugin-diagnostics.json"),
                    );
                    let background = cx.background_executor().clone();
                    cx.spawn(async move |this, cx| {
                        let success = match picker.await {
                            Ok(Ok(Some(path))) => {
                                let Ok(Some(bytes)) =
                                    this.update(cx, |shell, _| shell.diagnostic_counts(&request))
                                else {
                                    return;
                                };
                                background
                                    .spawn(async move {
                                        super::super::super::migration::save_new_json(&path, &bytes)
                                            .is_ok()
                                    })
                                    .await
                            }
                            Ok(Ok(None)) => return,
                            _ => false,
                        };
                        let _ = this.update(cx, |shell, cx| {
                            if shell.diagnostics_for(&request).is_none() {
                                return;
                            }
                            let text = if success {
                                shell.tr("已导出诊断统计。", "Diagnostic totals exported.")
                            } else {
                                shell.tr(
                                    "导出失败，请选择新的文件名。",
                                    "Export failed. Choose a new filename.",
                                )
                            };
                            shell.show_workbench_notice(text, NOTICE, cx);
                        });
                    })
                    .detach();
                }))
            });
        div().flex().child(button)
    }
}
