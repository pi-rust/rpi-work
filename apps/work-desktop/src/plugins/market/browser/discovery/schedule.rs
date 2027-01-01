use super::*;
use semver::Version;

// Offered intervals are measured from completion. No catch-up requests.
const HOURS: [u64; 3] = [1, 6, 24];
const HOUR: Duration = Duration::from_secs(3600);
fn interval(hours: u64, unit: Duration) -> Duration {
    unit * hours as u32
}

pub(super) struct Checks {
    id: Uuid,
    snapshot: Uuid,
    preferences: u64,
    registration: u64,
    hours: u64,
    pub(super) result: Option<Result<Vec<String>, ()>>,
    _cancel: watch::Sender<bool>,
    _task: Task<()>,
}

impl Checks {
    pub(super) fn matches(&self, prefs: &Preferences) -> bool {
        self.preferences == prefs.revision() && allowed(prefs)
    }

    pub(super) fn current(&self, shell: &Shell) -> bool {
        let state = &shell.resource_settings.plugins.market;
        let prefs = &shell.desktop_plugins.preferences;
        self.matches(prefs)
            && shell.discovery_visible()
            && state.source_confirmed()
            && self.registration == shell.desktop_plugins.archives.revision
            && state
                .snapshot
                .as_ref()
                .is_some_and(|s| s.request == self.snapshot && s.current(prefs))
    }
}

fn allowed(prefs: &Preferences) -> bool {
    !prefs.safe_mode()
        && matches!(
            prefs.market_source(),
            MarketSource::Official | MarketSource::Local(_)
        )
}

// A check can only suggest a version from the same explicitly selected source.
fn updates(list: &Listing, targets: &[(String, Version)]) -> Vec<String> {
    targets
        .iter()
        .filter_map(|(id, current)| {
            let newer = list
                .releases
                .iter()
                .filter(|r| {
                    canonical_plugin_id(&r.metadata().id) == canonical_plugin_id(id)
                        && r.can_review(HOST_VERSION)
                })
                .map(|r| &r.metadata().version)
                .filter(|v| v.cmp_precedence(current).is_gt())
                .max()?;
            Some(format!("{id} · {current} → {newer}"))
        })
        .collect()
}

impl Shell {
    fn check_targets(&self, source: &CatalogSource) -> Vec<(String, Version)> {
        let prefs = &self.desktop_plugins.preferences;
        self.desktop_plugins
            .archives
            .records()
            .iter()
            .filter_map(|record| {
                let m = &record.manifest;
                if prefs.update_policy(&m.id) != UpdatePolicy::CheckOnly
                    || !record.source.as_deref().is_some_and(|origin| {
                        origin == source.identity()
                            || (matches!(prefs.market_source(), MarketSource::Official)
                                && catalog::is_official_source(origin))
                    })
                {
                    return None;
                }
                Some((m.id.clone(), Version::parse(&m.version).ok()?))
            })
            .collect()
    }

    fn check_source(&self) -> Option<(&Snapshot, &CatalogSource)> {
        let state = &self.resource_settings.plugins.market;
        let prefs = &self.desktop_plugins.preferences;
        let snapshot = state.snapshot.as_ref()?;
        if !self.discovery_visible()
            || !state.source_confirmed()
            || !snapshot.current(prefs)
            || !allowed(prefs)
        {
            return None;
        }
        // Reuse the verified handle, including the pinned local directory descriptor.
        Some((snapshot, snapshot.listing()?.releases.first()?.source()))
    }

    fn start_checks(&mut self, panel: Uuid, request: Uuid, hours: u64, cx: &mut Context<Self>) {
        let Some((snapshot, source)) = self.check_source() else {
            return;
        };
        if self.discovery().panel != Some(panel)
            || self.discovery().checks.is_some()
            || !self.market_ready()
            || snapshot.request != request
            || !HOURS.contains(&hours)
        {
            return;
        }
        let targets = self.check_targets(source);
        if targets.is_empty() {
            return;
        }
        let source = source.clone();
        let channel = snapshot.channel;
        let id = Uuid::new_v4();
        let (cancel, cancelled) = watch::channel(false);
        let executor = cx.background_executor().clone();
        let hour = HOUR;
        #[cfg(all(test, feature = "ui-tests"))]
        let hour = self.discovery().clock_hour.unwrap_or(hour);
        let task = cx.spawn(async move |this, cx| {
            loop {
                executor.timer(interval(hours, hour)).await;
                let Ok(Some(network)) = this.update(cx, |shell, _| {
                    let checks = shell.discovery().checks.as_ref()?;
                    (checks.id == id && checks.current(shell))
                        .then(|| shell.download_network().clone())
                }) else {
                    break;
                };
                let source = source.clone();
                let stop = cancelled.clone();
                let result = executor
                    .spawn(async move {
                        // Closing the sender cancels the HTTP future, including retries.
                        download_preview(stop, async {
                            Ok(source.discover(channel, &network).await)
                        })
                    })
                    .await;
                if matches!(result, Ok(None)) {
                    break;
                }
                let summary = match result {
                    Ok(Some(Ok(list))) => Ok(updates(&list, &targets)),
                    _ => Err(()),
                };
                let keep = this.update(cx, |shell, cx| {
                    if !shell
                        .discovery()
                        .checks
                        .as_ref()
                        .is_some_and(|c| c.id == id && c.current(shell))
                    {
                        return false;
                    }
                    if let Some(checks) =
                        &mut shell.resource_settings.plugins.market.discovery.checks
                    {
                        checks.result = Some(summary);
                        cx.notify();
                    }
                    true
                });
                if !matches!(keep, Ok(true)) {
                    break;
                }
            }
        });
        self.resource_settings.plugins.market.discovery.checks = Some(Checks {
            id,
            snapshot: request,
            preferences: self.desktop_plugins.preferences.revision(),
            registration: self.desktop_plugins.archives.revision,
            hours,
            result: None,
            _cancel: cancel,
            _task: task,
        });
        cx.notify();
    }

    pub(super) fn check_controls(&self, panel: Uuid, cx: &Context<Self>) -> Div {
        let mut body = column().child(self.text(self.tr("仅在此面板打开时检查同来源的“仅检查”插件。不会安装或授权。", "While open, check plugins set to “Check only” from this source. No installation or permission changes."), 12., self.palette.muted));
        if let Some(checks) = self.discovery().checks.as_ref().filter(|c| c.current(self)) {
            let id = checks.id;
            let status = match &checks.result {
                None => self.tr("等待首次检查", "Waiting for first check"),
                Some(Err(())) => {
                    self.tr("检查失败，下次重试", "Check failed. Retrying next interval")
                }
                Some(Ok(found)) if found.is_empty() => {
                    self.tr("本次未发现更新", "No updates found in this check")
                }
                Some(Ok(_)) => self.tr(
                    "发现更新，重新加载版本后可审阅",
                    "Updates found. Reload releases to review",
                ),
            };
            let interval = self.tr("间隔（小时）", "Interval (hours)");
            body = body.child(
                row()
                    .child(self.text(
                        format!("{interval} {} · {status}", checks.hours),
                        13.,
                        self.palette.text,
                    ))
                    .child(self.market_action(
                        "market-check-stop",
                        self.tr("停止计划", "Stop checks"),
                        true,
                        cx,
                        move |shell, cx| {
                            let discovery = &mut shell.resource_settings.plugins.market.discovery;
                            if discovery.checks.as_ref().is_some_and(|c| c.id == id) {
                                discovery.stop_checks();
                                cx.notify();
                            }
                        },
                    )),
            );
            if let Some(Ok(found)) = &checks.result {
                body = body.children(
                    found
                        .iter()
                        .map(|s| self.text(s.clone(), 12., self.palette.info)),
                );
            }
            return body;
        }
        let Some((snapshot, _)) = self
            .check_source()
            .filter(|(_, source)| !self.check_targets(source).is_empty())
        else {
            return body.child(self.text(self.tr("计划已关闭。请在正常模式加载官方或本地版本，并为同来源已安装插件选择“仅检查”。", "Checks off. In normal mode, load official or local releases and select Check only for an installed plugin from that source."), 12., self.palette.muted));
        };
        let request = snapshot.request;
        let registration = self.desktop_plugins.archives.revision;
        let preferences = self.desktop_plugins.preferences.revision();
        body.child(
            row()
                .child(self.text(
                    self.tr(
                        "开启定时检查（间隔小时）",
                        "Start checks (interval in hours)",
                    ),
                    13.,
                    self.palette.text,
                ))
                .children(HOURS.map(|hours| {
                    self.market_action(
                        format!("market-check-{hours}"),
                        &hours.to_string(),
                        self.market_ready(),
                        cx,
                        move |shell, cx| {
                            if registration == shell.desktop_plugins.archives.revision
                                && preferences == shell.desktop_plugins.preferences.revision()
                            {
                                shell.start_checks(panel, request, hours, cx);
                            }
                        },
                    )
                })),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn production_intervals_are_full_hours() {
        assert_eq!(
            HOURS.map(|h| interval(h, HOUR).as_secs()),
            [3600, 21600, 86400]
        );
    }

    #[test]
    fn scheduling_excludes_custom_https_and_safe_mode_even_with_a_valid_source() {
        assert!(allowed(&Preferences::default()));
        for market in [
            json!({"source":{"https":"https://example.invalid/plugins"}}),
            json!({"safe_mode":true}),
        ] {
            assert!(!allowed(
                &serde_json::from_value(json!({"market":market})).unwrap()
            ));
        }
    }
}
