//! Optional foreground counters. No process identifiers, arguments or paths cross the web boundary.
use super::Shell;
use gpui::{Div, div, prelude::*};
use std::time::{Duration, Instant};
use work_host::plugins::background::ChildUsage;

const MIB: f64 = 1024. * 1024.;
const PERIOD: Duration = Duration::from_secs(2);
#[derive(Default)]
pub(super) struct Monitor {
    at: Option<Instant>,
    last: Option<ChildUsage>,
    pub(super) tree: Option<super::runtime::Totals>,
    alert_gib: u64,
    percent: Option<f64>,
}
impl Monitor {
    fn cycle_alert(&mut self) {
        self.alert_gib = match self.alert_gib {
            0 => 2,
            2 => 4,
            4 => 8,
            _ => 0,
        };
    }
    fn high_memory(&self) -> bool {
        self.alert_gib > 0
            && self
                .tree
                .as_ref()
                .is_some_and(|tree| tree.rss >= self.alert_gib * 1024 * 1024 * 1024)
    }
    pub(super) fn due(&self, now: Instant) -> bool {
        self.at
            .is_none_or(|a| now.saturating_duration_since(a) >= PERIOD)
    }
    pub(super) fn update(&mut self, now: Instant, sample: Option<ChildUsage>) {
        self.percent = (|| {
            let elapsed = now.checked_duration_since(self.at?)?.as_secs_f64();
            let cpu = sample?.cpu_us.checked_sub(self.last?.cpu_us)?;
            if elapsed == 0. {
                return None;
            }
            Some(cpu as f64 / elapsed / 10_000.)
        })();
        self.last = sample;
        self.at = Some(now);
    }
}
impl Shell {
    pub(super) fn workspace_usage(&self, cx: &super::Context<Self>) -> Option<Div> {
        let app = self.plugin_ui.provider.running.as_ref()?;
        let monitor = app.monitor.as_ref()?;
        let staged = app.service.staged_bytes as f64 / MIB;
        let label = self.tr("主服务进程", "Main service process");
        let files = self.tr("运行包文件", "Runtime files");
        let row = div().flex().flex_col().gap_1();
        let Some(usage) = monitor.last else {
            let message = if monitor.at.is_some() {
                self.tr("当前无法采样", "Sampling unavailable")
            } else {
                self.tr("等待采样", "Waiting for sample")
            };
            return Some(row.child(self.text(
                format!("{label} · {message} · {files} {staged:.1} MiB"),
                12.,
                self.palette.muted,
            )));
        };
        let load = monitor
            .percent
            .map_or_else(|| "…".to_string(), |p| format!("{p:.1}%"));
        let rss = usage.resident_bytes as f64 / MIB;
        let total = usage.cpu_us as f64 / 1_000_000.;
        let disk = self.tr("累计磁盘读 / 写", "Disk read / written");
        let io = usage.disk_io.map_or_else(
            || self.tr("不可用", "Unavailable").to_owned(),
            |(r, w)| format!("{:.1} / {:.1} MiB", r as f64 / MIB, w as f64 / MIB),
        );
        let tree = monitor.tree.as_ref().map_or_else(
            || {
                self.tr("进程树暂时无法采样", "Process tree unavailable")
                    .to_string()
            },
            |t| {
                format!(
                    "{} {} · CPU {:.1} s · RSS {:.1} MiB · {disk} {:.1} / {:.1} MiB",
                    self.tr("存活进程", "Live processes"),
                    t.processes,
                    t.cpu_us as f64 / 1_000_000.,
                    t.rss as f64 / MIB,
                    t.read as f64 / MIB,
                    t.written as f64 / MIB
                )
            },
        );
        let level = if monitor.alert_gib == 0 {
            self.tr("关", "Off").to_owned()
        } else {
            format!("{} GiB", monitor.alert_gib)
        };
        let alert = format!("{} · {level}", self.tr("内存提醒", "Memory alert"));
        let control = div()
            .flex()
            .items_center()
            .gap_1()
            .child(
                self.button("workspace-memory-alert", &alert)
                    .on_click(cx.listener(|s, _, _, cx| {
                        if let Some(m) = s
                            .plugin_ui
                            .provider
                            .running
                            .as_mut()
                            .and_then(|a| a.monitor.as_mut())
                        {
                            m.cycle_alert();
                            cx.notify();
                        }
                    })),
            )
            .when(monitor.high_memory(), |row| {
                row.child(self.text(
                    self.tr(
                        "进程树内存已达到提醒值",
                        "Process tree reached the alert threshold",
                    ),
                    12.,
                    self.palette.danger,
                ))
            });
        Some(
            row.child(self.text(
                format!("{label} · CPU {load} ({total:.1} s) · RSS {rss:.1} MiB"),
                12.,
                self.palette.muted,
            ))
            .child(self.text(
                format!("{disk} {io} · {files} {staged:.1} MiB"),
                12.,
                self.palette.muted,
            ))
            .child(self.text(tree, 12., self.palette.muted))
            .child(control),
        )
    }
}
#[cfg(test)]
impl Shell {
    pub(in crate::shell) fn verify_service_usage(
        revision: u64,
        record: &work_host::plugins::Record,
        root: &std::path::Path,
    ) {
        use super::runtime::{ProjectRoot, Service, Spec};
        use work_plugin_api::{Contribution, LAUNCH_WORKSPACE, UiSlot, WORKSPACE_TERMINAL};
        let bundle = record.inspector_bundle().unwrap().unwrap();
        let spec = record
            .manifest
            .contributions
            .iter()
            .find_map(|contribution| match contribution {
                Contribution::Ui {
                    id,
                    slot: UiSlot::InspectorTabs,
                    ..
                } => Spec::parse(bundle.html(id)?),
                _ => None,
            })
            .unwrap();
        let dir = tempfile::tempdir_in(root).unwrap();
        let approved = std::sync::Arc::new(ProjectRoot::capture(dir.path()).unwrap());
        let id = &record.manifest.id;
        let admit = |cap| {
            work_host::plugins::Store::admit_inspector_call(revision, id, &record.sha256, cap).ok()
        };
        let mut service = Service::start(&spec, id, approved, || {
            let terminal = if record.inspector_grants.contains(WORKSPACE_TERMINAL) {
                Some(admit(WORKSPACE_TERMINAL)?)
            } else {
                None
            };
            Some((admit(LAUNCH_WORKSPACE)?, terminal))
        })
        .expect("approved local service");
        let first = service.usage().unwrap();
        assert!(first.cpu_us > 0 && first.resident_bytes > 0 && first.disk_io.is_some());
        assert!(service.staged_bytes > 0);
        let tree = (0..5)
            .find_map(|_| service.tree_usage())
            .expect("live service process tree");
        assert!(tree.processes >= 1 && tree.rss > 0);
        println!(
            "Verified owned service tree with {} live processes",
            tree.processes
        );
        let address = std::net::SocketAddr::from(([127, 0, 0, 1], service.port));
        std::net::TcpStream::connect_timeout(&address, Duration::from_secs(2)).unwrap();
        let next = service.usage().unwrap();
        assert!(next.cpu_us >= first.cpu_us);
        println!(
            "Verified live service CPU, RSS, disk I/O and {} runtime bytes",
            service.staged_bytes
        );
        drop(service);
        assert!(std::net::TcpStream::connect_timeout(&address, Duration::from_secs(1)).is_err());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn alert_is_opt_in_and_never_reuses_an_unavailable_tree() {
        let mut monitor = Monitor {
            tree: Some(super::super::runtime::Totals {
                rss: 2 * 1024 * 1024 * 1024,
                ..Default::default()
            }),
            ..Default::default()
        };
        assert!(!monitor.high_memory());
        monitor.cycle_alert();
        assert!(monitor.high_memory());
        monitor.tree = None;
        assert!(!monitor.high_memory());
        for next in [4, 8, 0] {
            monitor.cycle_alert();
            assert_eq!(monitor.alert_gib, next);
        }
    }
    #[test]
    fn cpu_is_per_core_without_reusing_failed_or_decreasing_counters() {
        let mut m = Monitor::default();
        let t = Instant::now();
        let sample = |cpu_us| {
            Some(ChildUsage {
                cpu_us,
                resident_bytes: 100,
                disk_io: None,
            })
        };
        assert!(m.due(t));
        m.update(t, sample(2));
        assert!(m.percent.is_none());
        assert!(!m.due(t + PERIOD / 2));
        assert!(m.due(t + PERIOD));
        m.update(t + PERIOD, sample(3_000_002));
        assert_eq!(m.percent, Some(150.));
        m.update(t + PERIOD * 2, sample(1));
        assert!(m.percent.is_none());
        m.update(t + PERIOD * 3, None);
        assert!(m.last.is_none());
        m.update(t + PERIOD * 4, sample(4));
        assert!(m.percent.is_none());
    }
}
