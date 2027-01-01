//! Short-lived, explicit discovery. Results are inert and separate from installable rows.
use super::*;
use uuid::Uuid;

#[path = "discovery/recommendations.rs"]
mod recommendations;
#[path = "discovery/schedule.rs"]
mod schedule;

#[derive(Default)]
pub(in super::super) struct Discovery {
    panel: Option<Uuid>,
    checks: Option<schedule::Checks>,
    #[cfg(all(test, feature = "ui-tests"))]
    clock_hour: Option<Duration>,
    project: Option<recommendations::Read>,
    _observer: Option<gpui::Subscription>,
}

impl Discovery {
    pub(in super::super) fn stop_checks(&mut self) {
        self.checks = None;
    }

    pub(in super::super) fn preferences_changed(&mut self, prefs: &Preferences) {
        if self.checks.as_ref().is_some_and(|c| !c.matches(prefs)) {
            self.stop_checks();
        }
    }

    fn close(&mut self) {
        self.stop_checks();
        self.project = None;
        self.panel = None;
    }

    pub(in super::super) fn observe(&mut self, cx: &mut Context<Shell>) {
        self._observer = Some(cx.observe_self(|shell, _| {
            let discovery = shell.discovery();
            if discovery.panel.is_none() {
                return;
            }
            if !shell.discovery_visible() {
                shell.resource_settings.plugins.market.discovery.close();
                return;
            }
            let stop = discovery.checks.as_ref().is_some_and(|c| !c.current(shell));
            let forget = discovery
                .project
                .as_ref()
                .is_some_and(|p| !p.scope.current(shell));
            let discovery = &mut shell.resource_settings.plugins.market.discovery;
            if stop {
                discovery.stop_checks();
            }
            if forget {
                discovery.project = None;
            }
        }));
    }
}

impl Shell {
    fn discovery(&self) -> &Discovery {
        &self.resource_settings.plugins.market.discovery
    }

    fn discovery_visible(&self) -> bool {
        self.resource_settings.plugins.market.open
            && self.market_settings_visible()
            && self.resource_tab == Some(ResourceTab::Plugins)
            && !self.resource_settings.downloads
    }

    pub(super) fn discovery_controls(&self, controls: Div, cx: &Context<Self>) -> Div {
        let panel = self.discovery().panel;
        let label = if panel.is_some() {
            self.tr("关闭计划与推荐", "Close checks and recommendations")
        } else {
            self.tr(
                "更新计划与项目推荐",
                "Update checks and project recommendations",
            )
        };
        controls.child(
            self.market_action("market-discovery", label, true, cx, move |shell, cx| {
                if !shell.discovery_visible() || shell.discovery().panel != panel {
                    return;
                }
                let state = &mut shell.resource_settings.plugins.market.discovery;
                if panel.is_some() {
                    state.close();
                } else {
                    state.panel = Some(Uuid::new_v4());
                }
                cx.notify();
            }),
        )
    }

    pub(super) fn discovery_panel(&self, query: &str, cx: &Context<Self>) -> Option<Div> {
        let panel = self.discovery().panel?;
        Some(
            column()
                .child(self.check_controls(panel, cx))
                .child(self.recommendation_controls(panel, query, cx)),
        )
    }
}

#[cfg(all(test, feature = "ui-tests"))]
#[path = "discovery/tests.rs"]
mod tests;
