//! Snapshot-scoped publisher and collection views. Source text stays inert.
use super::*;

impl Shell {
    fn open_market_group(
        &mut self,
        request: uuid::Uuid,
        position: usize,
        group: Group,
        cx: &mut Context<Self>,
    ) {
        if !self.market_ready()
            || !self
                .market_selection(request, position)
                .is_some_and(|r| group.contains(r))
        {
            return;
        }
        let state = &mut self.resource_settings.plugins.market;
        state.group = Some(group);
        state.notes = None;
        state.page = 0;
        cx.notify();
    }

    pub(super) fn market_group_header(
        &self,
        group: &Group,
        listing: &Listing,
        cx: &Context<Self>,
    ) -> Div {
        let (kind, name) = match group {
            Group::Publisher(name, Publisher::OfficialRepository) => (
                self.tr("官方仓库发布账号", "Verified repository account"),
                name,
            ),
            Group::Publisher(name, Publisher::Unverified) => {
                (self.tr("未验证的发布者", "Unverified publisher"), name)
            }
            Group::Collection(name) => (self.tr("插件集合", "Plugin collection"), name),
            Group::Matrix(id) => (self.tr("兼容矩阵", "Compatibility matrix"), id),
        };
        let count = listing
            .releases
            .iter()
            .filter(|r| group.contains(r))
            .count();
        let label = self.tr(
            "当前来源的版本数（筛选前）",
            "Releases from this source before filters",
        );
        row()
            .child(self.text(
                format!("{kind} · {name} · {label} {count}"),
                13.,
                self.palette.text,
            ))
            .child(self.market_action(
                "market-group-close",
                self.tr("返回全部版本", "Back to all releases"),
                true,
                cx,
                |shell, cx| {
                    let state = &mut shell.resource_settings.plugins.market;
                    state.group = None;
                    state.page = 0;
                    cx.notify();
                },
            ))
    }

    pub(super) fn publisher_row(
        &self,
        snapshot: &Snapshot,
        position: usize,
        key: &str,
        release: &Release,
        cx: &Context<Self>,
    ) -> Div {
        let m = release.metadata();
        let request = snapshot.request;
        let mut header = row();
        if m.publisher == Publisher::OfficialRepository {
            header = header.child(
                div()
                    .id(SharedString::from(format!("market-official-badge/{key}")))
                    .debug_selector({
                        let key = key.to_owned();
                        move || format!("market-official-badge/{key}")
                    })
                    .child(self.text(
                        self.tr("官方仓库已核实", "Official repository verified"),
                        12.,
                        self.palette.info,
                    )),
            );
        }
        if let Some(name) = &m.author {
            let group = Group::Publisher(name.clone(), m.publisher);
            header = header.child(self.market_action(
                format!("market-publisher/{key}"),
                &format!("{} · {name}", self.tr("发布者主页", "Publisher page")),
                self.market_ready(),
                cx,
                move |shell, cx| shell.open_market_group(request, position, group.clone(), cx),
            ));
        } else {
            header = header.child(self.text(
                self.tr("未提供发布者", "Unknown publisher"),
                12.,
                self.palette.muted,
            ));
        }
        let scope = match m.publisher {
            Publisher::OfficialRepository => self.tr("仅核实发布账号和归档摘要，未核实真实身份或插件安全。", "Only the publishing account and archive digest are verified. Identity and safety are unverified."),
            Publisher::Unverified => self.tr("来源提供，发布者未经验证", "Source-provided, publisher unverified"),
        };
        header.child(self.text(scope, 12., self.palette.muted))
    }

    fn risk_label(&self, risk: Risk) -> &'static str {
        match risk {
            Risk::High => self.tr("高风险", "High risk"),
            Risk::Elevated => self.tr("风险较高", "Elevated risk"),
            Risk::Standard => self.tr("常规审核", "Standard review"),
            Risk::Unknown => self.tr("风险未知", "Unknown risk"),
        }
    }

    pub(in crate::shell) fn market_archive_risk(&self, risk: Risk) -> Stateful<Div> {
        let label = self.tr(
            "已校验归档的权限和资源风险",
            "Checked archive permissions and resources",
        );
        let color = if risk == Risk::High {
            self.palette.danger
        } else {
            self.palette.text
        };
        div()
            .id("market-archive-risk")
            .debug_selector(|| "market-archive-risk".to_owned())
            .child(self.text(format!("{label} · {}", self.risk_label(risk)), 12., color))
    }

    pub(super) fn market_safety(&self, release: &Release, key: &str, checked: Option<Risk>) -> Div {
        let mut facts = row();
        let marker = |name: &'static str, label: String, danger: bool| {
            let id = format!("market-{name}/{key}");
            div()
                .id(SharedString::from(id.clone()))
                .debug_selector(move || id.clone())
                .child(self.text(
                    label,
                    12.,
                    if danger {
                        self.palette.danger
                    } else {
                        self.palette.muted
                    },
                ))
        };
        if release.withdrawn() {
            facts = facts.child(marker(
                "withdrawn",
                self.tr(
                    "来源已撤回此版本，无法下载或预览。",
                    "Withdrawn by source. Download and review blocked.",
                )
                .to_owned(),
                true,
            ));
        }
        if let Some(text) = release.advisory() {
            facts = facts.child(marker(
                "advisory",
                format!(
                    "{} · {text}",
                    self.tr("来源安全公告", "Source security advisory")
                ),
                true,
            ));
        }
        let risk = release.declared_risk();
        facts = facts.child(marker(
            "risk",
            format!(
                "{} · {}",
                self.tr("来源声明初评", "Based on source claims"),
                self.risk_label(risk)
            ),
            risk == Risk::High,
        ));
        if let Some(actual) = checked {
            facts = facts.child(self.market_archive_risk(actual));
        }
        let status = release.compatibility(HOST_VERSION);
        let label = match status {
            Compatibility::Unknown => self.tr(
                "兼容性未知，预览时校验归档",
                "Compatibility unknown until archive review",
            ),
            Compatibility::Matches => self.tr("符合来源声明", "Matches declared requirements"),
            Compatibility::Incompatible => self.tr(
                "不符合来源声明，无法预览",
                "Incompatible with declared requirements. Review blocked",
            ),
        };
        let mut constraints = vec![label.to_owned()];
        if let Some(work) = release.work_requirement() {
            constraints.push(format!("WorkrPi {work}"));
        }
        if !release.platforms().is_empty() {
            constraints.push(release.platforms().join(", "));
        }
        if status != Compatibility::Unknown {
            constraints.push(format!(
                "{} {HOST_VERSION} · {}-{}",
                self.tr("当前", "Current"),
                std::env::consts::OS,
                std::env::consts::ARCH
            ));
        }
        facts.child(marker(
            "compatibility",
            constraints.join(" · "),
            status == Compatibility::Incompatible,
        ))
    }

    pub(super) fn matrix_row(&self, position: usize, release: &Release) -> Stateful<Div> {
        let m = release.metadata();
        let unknown = self.tr("未声明", "Unspecified");
        let channel = if m.preview {
            self.tr("预览版", "Preview")
        } else {
            self.tr("稳定版", "Stable")
        };
        let status = if release.withdrawn() {
            self.tr("已撤回", "Withdrawn")
        } else {
            match release.compatibility(HOST_VERSION) {
                Compatibility::Unknown => self.tr("未知", "Unknown"),
                Compatibility::Matches => self.tr("符合来源声明", "Matches declared requirements"),
                Compatibility::Incompatible => self.tr("不兼容", "Incompatible"),
            }
        };
        let targets = if release.platforms().is_empty() {
            unknown.to_owned()
        } else {
            release.platforms().join(", ")
        };
        let id = format!("market-matrix-row/{position}");
        row()
            .id(SharedString::from(id.clone()))
            .debug_selector(move || id.clone())
            .child(self.text(
                format!("v{} · {channel}", m.version),
                13.,
                self.palette.text,
            ))
            .child(self.text(
                format!(
                    "WorkrPi {} · {targets}",
                    release.work_requirement().unwrap_or(unknown)
                ),
                12.,
                self.palette.muted,
            ))
            .child(self.text(
                status,
                12.,
                if release.can_review(HOST_VERSION) {
                    self.palette.info
                } else {
                    self.palette.danger
                },
            ))
    }

    pub(super) fn release_actions(
        &self,
        snapshot: &Snapshot,
        position: usize,
        release: &Release,
        key: &str,
        cx: &Context<Self>,
    ) -> Div {
        let request = snapshot.request;
        let ready = self.market_ready() && self.resource_settings.plugins.market.source_confirmed();
        let mut actions =
            row().children(release.collections().iter().enumerate().map(|(i, name)| {
                let group = Group::Collection(name.clone());
                self.market_action(
                    format!("market-collection/{key}/{i}"),
                    &format!("{} · {name}", self.tr("集合", "Collection")),
                    ready,
                    cx,
                    move |shell, cx| shell.open_market_group(request, position, group.clone(), cx),
                )
            }));
        let plugin = release.metadata().id.clone();
        actions = actions.child(self.market_action(
            format!("market-matrix/{key}"),
            self.tr("兼容矩阵", "Compatibility matrix"),
            ready,
            cx,
            move |shell, cx| {
                shell.open_market_group(request, position, Group::Matrix(plugin.clone()), cx)
            },
        ));
        let copy = if self.resource_settings.plugins.market.copied == Some(position) {
            self.tr(
                "已复制反馈模板，发送前请脱敏",
                "Feedback copied. Redact before sharing",
            )
        } else {
            self.tr(
                "复制反馈模板（插件 ID、版本）",
                "Copy feedback template (plugin ID and version)",
            )
        };
        actions = actions.child(self.market_action(
            format!("market-feedback/{key}"),
            copy,
            ready,
            cx,
            move |shell, cx| {
                if shell.market_ready()
                    && let Some(current) = shell.market_selection(request, position)
                {
                    let m = current.metadata();
                    let prompts = shell.tr(
                        "复现步骤\n\n预期结果\n\n实际结果",
                        "Steps to reproduce\n\nExpected result\n\nActual result",
                    );
                    cx.write_to_clipboard(ClipboardItem::new_string(format!(
                        "{} v{}\n\n{prompts}\n",
                        m.id, m.version
                    )));
                    shell.resource_settings.plugins.market.copied = Some(position);
                    cx.notify();
                }
            },
        ));
        if release.issue_page().is_some() {
            actions = actions.child(self.market_action(
                format!("market-issues/{key}"),
                self.tr("在 GitHub 打开反馈页", "Open issue form on GitHub"),
                ready,
                cx,
                move |shell, cx| {
                    if shell.market_ready()
                        && let Some(url) = shell
                            .market_selection(request, position)
                            .and_then(Release::issue_page)
                    {
                        cx.open_url(&url);
                    }
                },
            ));
        }
        if !release.metadata().preview && release.can_review(HOST_VERSION) {
            actions = actions.child(self.market_action(
                format!("market-offline/{key}"),
                self.tr("下载离线安装包", "Download offline package"),
                ready,
                cx,
                move |shell, cx| shell.export_market_release(request, position, cx),
            ));
        }
        actions
    }
}
