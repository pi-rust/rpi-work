use super::*;

#[path = "browser/details.rs"]
mod details;
#[path = "browser/discovery.rs"]
pub(super) mod discovery;
#[path = "browser/history.rs"]
mod history;
#[path = "browser/offline.rs"]
mod offline;

// Bound GPUI element creation even for an index with many versions and tags.
const RELEASES_PER_PAGE: usize = 10;
const POLICIES: [UpdatePolicy; 3] = [
    UpdatePolicy::Manual,
    UpdatePolicy::CheckOnly,
    UpdatePolicy::Pinned,
];

fn row() -> Div {
    div().flex().flex_wrap().items_center().gap_2().min_w_0()
}

fn column() -> Div {
    div().flex().flex_col().min_w_0().gap_2()
}

impl State {
    fn includes(&self, prefs: &Preferences, id: &str) -> bool {
        (!self.favorites || prefs.is_favorite(id))
            && self
                .policy
                .is_none_or(|policy| prefs.update_policy(id) == policy)
    }

    pub(super) fn matches(&self, prefs: &Preferences, m: &Metadata, query: &str) -> bool {
        self.includes(prefs, &m.id)
            && self.tag.as_ref().is_none_or(|tag| m.tags.contains(tag))
            && matches_plugin_query(
                query,
                &[
                    &m.id,
                    canonical_plugin_id(&m.id),
                    &m.version.to_string(),
                    m.author.as_deref().unwrap_or_default(),
                    &m.tags.join(" "),
                ],
            )
    }
}

impl Shell {
    fn market_action(
        &self,
        id: impl Into<String>,
        label: &str,
        enabled: bool,
        cx: &Context<Self>,
        action: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        let id = id.into();
        self.catalog_text_action(SharedString::from(id.clone()), label, enabled)
            .debug_selector(move || id.clone())
            .when(enabled, |button| {
                button.on_click(cx.listener(move |shell, _, _, cx| action(shell, cx)))
            })
    }

    pub(in super::super) fn market_controls(&self, cx: &Context<Self>) -> Div {
        let open = self.resource_settings.plugins.market.open;
        let label = if open {
            self.tr("收起版本市场", "Close release browser")
        } else {
            self.tr("浏览版本与来源", "Browse releases and sources")
        };
        let controls = row().child(self.market_action(
            "market-toggle",
            label,
            self.market_ready(),
            cx,
            Self::toggle_market,
        ));
        if open {
            self.discovery_controls(controls, cx)
        } else {
            controls
        }
    }

    fn market_sources(&self, cx: &Context<Self>) -> Div {
        let state = &self.resource_settings.plugins.market;
        let prefs = &self.desktop_plugins.preferences;
        let revision = prefs.revision();
        let ready = self.market_ready();
        let source = prefs.market_source();
        let official = self.tr("官方仓库", "Official repository");
        let origin = match source {
            MarketSource::Official => CatalogSource::official()
                .ok()
                .map(|s| format!("{official} · {}", s.identity())),
            MarketSource::Local(path) => Some(format!(
                "{} · {}",
                self.tr("本地目录", "Local directory"),
                path.display()
            )),
            MarketSource::Https(url) => public_index(url),
        };
        let preview = prefs.preview();
        let channel = if preview {
            self.tr("含预览版 · 切回稳定版", "Previews on · Stable only")
        } else {
            self.tr("仅稳定版 · 启用预览版", "Stable only · Include previews")
        };
        let loading = state.snapshot.as_ref().is_some_and(|s| s.read.is_some());
        let load = if loading {
            self.tr("加载中…", "Loading…")
        } else {
            self.tr("加载版本", "Load releases")
        };
        let selected = source.clone();
        let mut controls = column().child(
            row()
                .child(self.market_action(
                    "market-official",
                    official,
                    ready && !matches!(source, MarketSource::Official),
                    cx,
                    move |shell, cx| {
                        shell.change_market(
                            revision,
                            MarketChange::Source(MarketSource::Official),
                            cx,
                        )
                    },
                ))
                .child(self.market_action(
                    "market-paste",
                    self.tr("粘贴 HTTPS 地址", "Paste HTTPS URL"),
                    ready,
                    cx,
                    |shell, cx| {
                        let state = &mut shell.resource_settings.plugins.market;
                        state.discovery.stop_checks();
                        state.candidate = cx
                            .read_from_clipboard()
                            .and_then(|item| item.text())
                            .and_then(|text| public_index(&text));
                        state.invalid_source = state.candidate.is_none();
                        cx.notify();
                    },
                ))
                .child(self.market_action(
                    "market-local",
                    self.tr("选择目录", "Choose directory"),
                    ready,
                    cx,
                    Self::pick_market_directory,
                ))
                .child(
                    self.market_action("market-preview", channel, ready, cx, move |shell, cx| {
                        shell.change_market(revision, MarketChange::Preview(!preview), cx)
                    })
                    .when(preview, |button| button.bg(self.palette.selected_bg)),
                )
                .child(self.market_action(
                    "market-load",
                    load,
                    ready && !loading && state.source_confirmed() && origin.is_some(),
                    cx,
                    move |shell, cx| shell.load_market(&selected, preview, cx),
                )),
        );
        if let Some(origin) = origin.as_ref() {
            controls = controls.child(self.text(
                format!("{} · {origin}", self.tr("当前来源", "Current source")),
                12.,
                self.palette.muted,
            ));
        }
        if state.invalid_source || origin.is_none() {
            controls = controls.child(self.text(self.tr("请选择有效目录或粘贴公开 HTTPS 地址，不能包含凭据、查询参数或片段。", "Choose a valid directory or paste a public HTTPS URL without credentials, query or fragment."), 12., self.palette.danger));
        }
        if state.invalid_source {
            controls = controls.child(row().child(self.market_action(
                "market-dismiss",
                self.tr("保留当前来源", "Keep current source"),
                ready,
                cx,
                |shell, cx| {
                    shell.resource_settings.plugins.market.invalid_source = false;
                    cx.notify();
                },
            )));
        }
        if let Some(url) = state.candidate.clone() {
            controls = controls
                .child(self.text(
                    self.tr(
                        "确认后将保存此公开索引地址。请勿使用含密钥的路径。",
                        "Confirmation saves this public index URL. Avoid paths containing secrets.",
                    ),
                    12.,
                    self.palette.text,
                ))
                .child(self.text(url.clone(), 13., self.palette.info))
                .child(
                    row()
                        .child(self.market_action(
                            "market-confirm",
                            self.tr("确认来源", "Confirm source"),
                            ready,
                            cx,
                            move |shell, cx| {
                                if shell.resource_settings.plugins.market.candidate.as_ref()
                                    == Some(&url)
                                {
                                    shell.change_market(
                                        revision,
                                        MarketChange::Source(MarketSource::Https(url.clone())),
                                        cx,
                                    );
                                }
                            },
                        ))
                        .child(self.market_action(
                            "market-cancel",
                            self.tr("取消", "Cancel"),
                            ready,
                            cx,
                            |shell, cx| {
                                shell.resource_settings.plugins.market.candidate = None;
                                cx.notify();
                            },
                        )),
                );
        }
        controls
    }

    fn market_policy_label(&self, policy: UpdatePolicy) -> &'static str {
        match policy {
            UpdatePolicy::Manual => self.tr("手动", "Manual"),
            UpdatePolicy::CheckOnly => self.tr("仅检查", "Check only"),
            UpdatePolicy::Pinned => self.tr("固定版本", "Pin installed"),
        }
    }

    fn market_policy(&self, key: &str, id: &str, cx: &Context<Self>) -> Div {
        let prefs = &self.desktop_plugins.preferences;
        let revision = prefs.revision();
        let current = prefs.update_policy(id);
        let favorite = prefs.is_favorite(id);
        let ready = self.market_ready();
        let label = if favorite {
            self.tr("取消收藏", "Unfavorite")
        } else {
            self.tr("收藏", "Favorite")
        };
        let plugin = id.to_owned();
        row()
            .child(self.market_action(
                format!("market-favorite/{key}"),
                label,
                ready,
                cx,
                move |shell, cx| {
                    shell.change_market(
                        revision,
                        MarketChange::Favorite(plugin.clone(), !favorite),
                        cx,
                    )
                },
            ))
            .child(self.text(
                self.tr("更新策略", "Update policy"),
                12.,
                self.palette.muted,
            ))
            .children(POLICIES.into_iter().map(|policy| {
                let label = self.market_policy_label(policy);
                let plugin = id.to_owned();
                let selected = current == policy;
                self.market_action(
                    format!("market-policy/{key}/{policy:?}"),
                    label,
                    ready && !selected,
                    cx,
                    move |shell, cx| {
                        shell.change_market(
                            revision,
                            MarketChange::Policy(plugin.clone(), policy),
                            cx,
                        )
                    },
                )
                .when(selected, |b| {
                    b.opacity(1.)
                        .bg(self.palette.selected_bg)
                        .border_color(self.palette.info)
                })
            }))
    }

    fn market_rows<'a>(&self, listing: &'a Listing, query: &str) -> Vec<(usize, &'a Release)> {
        let state = &self.resource_settings.plugins.market;
        listing
            .releases
            .iter()
            .enumerate()
            .filter(|(_, release)| {
                state
                    .group
                    .as_ref()
                    .is_none_or(|group| group.contains(release))
                    && state.matches(&self.desktop_plugins.preferences, release.metadata(), query)
            })
            .collect()
    }

    pub(super) fn market_release_current(&self, key: &str) -> bool {
        let state = &self.resource_settings.plugins.market;
        if matches!(state.group, Some(Group::Matrix(_))) {
            return false;
        }
        let Some(snapshot) = state
            .snapshot
            .as_ref()
            .filter(|s| s.current(&self.desktop_plugins.preferences))
        else {
            return false;
        };
        let Some(listing) = snapshot.listing() else {
            return false;
        };
        // The settings close path clears the query. Keep only the immutable release binding.
        if !self.settings_plugin_open() {
            return (0..listing.releases.len()).any(|i| snapshot.action_key(i) == key);
        }
        let query = self.resource_search.buffer.text.trim().to_lowercase();
        let rows = self.market_rows(listing, &query);
        let index = state
            .page
            .min(rows.len().div_ceil(RELEASES_PER_PAGE).saturating_sub(1));
        rows.into_iter()
            .skip(index * RELEASES_PER_PAGE)
            .take(RELEASES_PER_PAGE)
            .any(|(i, _)| snapshot.action_key(i) == key)
    }

    fn market_card(
        &self,
        snapshot: &Snapshot,
        position: usize,
        release: &Release,
        cx: &Context<Self>,
    ) -> Div {
        let m = release.metadata();
        let request = snapshot.request;
        let channel = if m.preview { "/preview" } else { "" };
        let key = format!("{}/{}{channel}", m.id, m.version);
        let installed = self
            .installed_catalog_plugin(&m.id)
            .map(|r| r.manifest.version.as_str());
        let kind = if m.preview {
            self.tr("预览版", "Preview")
        } else {
            self.tr("稳定版", "Stable")
        };
        let download = release.can_review(HOST_VERSION).then(|| {
            self.market_action(
                format!("market-download/{key}"),
                self.tr("下载并预览", "Download and review"),
                self.market_ready() && self.resource_settings.plugins.market.source_confirmed(),
                cx,
                move |shell, cx| shell.preview_market_release(request, position, cx),
            )
            .into_any_element()
        });
        let mut card = self
            .catalog_card(
                &m.id,
                &m.version.to_string(),
                Some(kind),
                installed,
                download,
            )
            .child(self.publisher_row(snapshot, position, &key, release, cx))
            .child(
                self.market_safety(
                    release,
                    &key,
                    snapshot
                        .checked
                        .as_ref()
                        .filter(|(i, _)| *i == position)
                        .and_then(|(_, risk)| risk.get().copied()),
                ),
            )
            .child(self.market_policy(&key, &m.id, cx));
        let mut tags = row().children(m.tags.iter().enumerate().map(|(i, label)| {
            let tag = label.clone();
            self.market_action(
                format!("market-tag/{key}/{i}"),
                &format!("#{label}"),
                self.market_ready(),
                cx,
                move |shell, cx| {
                    if !shell.market_ready() || shell.market_selection(request, position).is_none()
                    {
                        return;
                    }
                    let state = &mut shell.resource_settings.plugins.market;
                    state.tag = Some(tag.clone());
                    state.page = 0;
                    cx.notify();
                },
            )
        }));
        if let Some(notes) = &m.release_notes {
            let open = self.resource_settings.plugins.market.notes == Some(position);
            let label = if open {
                self.tr("收起日志", "Hide notes")
            } else {
                self.tr("更新日志", "Release notes")
            };
            tags = tags.child(self.market_action(
                format!("market-notes/{key}"),
                label,
                self.market_ready(),
                cx,
                move |shell, cx| {
                    if !shell.market_ready() || shell.market_selection(request, position).is_none()
                    {
                        return;
                    }
                    shell.resource_settings.plugins.market.notes = (!open).then_some(position);
                    cx.notify();
                },
            ));
            card = card.child(tags).when(open, |c| {
                c.child(self.text(notes.clone(), 13., self.palette.text))
            });
        } else {
            card = card.child(tags.child(self.text(
                self.tr("未提供更新日志", "No release notes"),
                12.,
                self.palette.muted,
            )));
        }
        card = card.child(self.release_actions(snapshot, position, release, &key, cx));
        if self.has_plugin_slot(UiSlot::MarketPluginActions)
            && self.market_ready()
            && self.resource_settings.plugins.market.source_confirmed()
            && let Some(actions) = self.market_plugin_section(
                UiSlot::MarketPluginActions,
                Some(&snapshot.action_key(position)),
                self.tr("第三方插件操作", "Third-party plugin actions"),
                cx,
            )
        {
            // Scope repeated button IDs to this row in GPUI only.
            card = card.child(actions.id(SharedString::from(snapshot.key(position))));
        }
        card
    }

    pub(in super::super) fn market_browser(&self, cx: &mut Context<Self>) -> Div {
        let page = &self.resource_settings.plugins;
        let state = &page.market;
        let prefs = &self.desktop_plugins.preferences;
        let query = self.resource_search.buffer.text.trim().to_lowercase();
        let tab = if state.installed {
            self.tr("返回版本列表", "Show releases")
        } else {
            self.tr("已安装插件策略", "Installed policies")
        };
        let favorite = if state.favorites {
            self.tr("显示全部", "Show all")
        } else {
            self.tr("只看收藏", "Favorites only")
        };
        let filters = row()
            .child(
                self.market_action("market-installed", tab, true, cx, |shell, cx| {
                    let state = &mut shell.resource_settings.plugins.market;
                    state.installed = !state.installed;
                    state.page = 0;
                    cx.notify();
                }),
            )
            .child(
                self.market_action("market-favorites", favorite, true, cx, |shell, cx| {
                    let state = &mut shell.resource_settings.plugins.market;
                    state.favorites = !state.favorites;
                    state.page = 0;
                    cx.notify();
                })
                .when(state.favorites, |button| {
                    button.bg(self.palette.selected_bg)
                }),
            )
            .child(self.text(
                self.tr("筛选策略", "Filter policy"),
                12.,
                self.palette.muted,
            ))
            .children(POLICIES.into_iter().map(|policy| {
                let selected = state.policy == Some(policy);
                self.market_action(
                    format!("market-filter/{policy:?}"),
                    self.market_policy_label(policy),
                    true,
                    cx,
                    move |shell, cx| {
                        let state = &mut shell.resource_settings.plugins.market;
                        state.policy = (!selected).then_some(policy);
                        state.page = 0;
                        cx.notify();
                    },
                )
                .when(selected, |button| {
                    button
                        .bg(self.palette.selected_bg)
                        .border_color(self.palette.info)
                })
            }))
            .when_some(
                state.tag.as_ref().filter(|_| !state.installed),
                |bar, tag| {
                    bar.child(self.market_action(
                        "market-clear-tag",
                        &format!("#{tag} ×"),
                        true,
                        cx,
                        |shell, cx| {
                            let state = &mut shell.resource_settings.plugins.market;
                            state.tag = None;
                            state.page = 0;
                            cx.notify();
                        },
                    ))
                },
            );
        let mut body = column()
            .child(self.market_sources(cx))
            .children(self.discovery_panel(&query, cx))
            .children(self.offline_status());
        if !state.installed && state.source_confirmed() && self.market_ready() {
            body = body
                .children(self.market_plugin_section(
                    UiSlot::MarketInstallProviders,
                    None,
                    self.tr(
                        "第三方安装助手 · 安装仍需在 WorkrPi 中确认",
                        "Third-party installation helpers · Confirm installation in WorkrPi",
                    ),
                    cx,
                ))
                .children(self.market_plugin_section(
                    UiSlot::MarketCategoryProviders,
                    None,
                    self.tr("第三方插件分类", "Third-party plugin categories"),
                    cx,
                ));
        }
        let mut body = body.child(filters)
            .child(self.text(self.tr("策略按插件保存。仅检查和固定版本均跳过批量更新，所有安装都需确认。", "Policies apply per plugin. Check only and Pin installed skip batch updates. Installation requires confirmation."), 12., self.palette.muted))
            .when_some(self.plugin_preference_error().filter(|_| state.write_revision == Some(prefs.revision())), |b, message| b.child(self.text(message.to_owned(), 13., self.palette.danger)))
            .when_some(page.download.as_ref().filter(|job| !job.batch()), |b, job| b.child(self.plugin_download_controls(job, cx)));
        let empty = || {
            self.text(
                self.tr("没有匹配的插件。", "No matching plugins."),
                13.,
                self.palette.muted,
            )
        };
        if state.installed {
            if !self.desktop_plugins.archives.records().is_empty() {
                body = body.child(self.history_controls(cx));
            }
            let mut installed = self
                .desktop_plugins
                .archives
                .records()
                .iter()
                .filter(|r| {
                    state.includes(prefs, &r.manifest.id)
                        && Self::matches_installed_plugin(r, &query)
                })
                .peekable();
            if installed.peek().is_none() {
                return body.child(empty());
            }
            return body.children(installed.map(|r| {
                let m = &r.manifest;
                self.catalog_card(&m.name, &m.version, Some(&m.id), None, None)
                    .child(self.market_policy(&m.id, &m.id, cx))
                    .children(self.history_actions(r, cx))
            }));
        }
        let Some(snapshot) = state.snapshot.as_ref().filter(|s| s.current(prefs)) else {
            return body.child(self.text(self.tr("点击“加载版本”读取所选来源。可按插件、版本、发布者或标签搜索。", "Load releases from the selected source to search by plugin, version, publisher or tag."), 13., self.palette.muted));
        };
        let Some(result) = &snapshot.result else {
            return body;
        };
        let listing = match result {
            Ok(listing) => listing,
            Err(error) => {
                let message = match error {
                    Error::InvalidSource => self.tr("来源无效或目录已移除。请重新选择，或手动切回官方仓库。", "Source invalid or directory missing. Choose again or switch to the official repository."),
                    Error::Unavailable => self.tr("无法读取来源，请检查目录或网络后重试。", "Source unavailable. Check the directory or network and retry."),
                    Error::InvalidIndex | Error::InvalidArchive => self.tr("插件索引未通过验证。", "Plugin index failed validation."),
                };
                return body.child(self.text(message, 13., self.palette.danger));
            }
        };
        if listing.partial {
            body = body.child(self.text(
                self.tr(
                    "仅列出近期发布，可能有更早版本。",
                    "Recent releases only. Older versions may exist.",
                ),
                12.,
                self.palette.warning,
            ));
        }
        if let Some(group) = &state.group {
            body = body.child(self.market_group_header(group, listing, cx));
        }
        let entries = self.market_rows(listing, &query);
        if entries.is_empty() {
            return body.child(empty());
        }
        let count = entries.len().div_ceil(RELEASES_PER_PAGE);
        let index = state.page.min(count - 1);
        if count > 1 {
            body = body.child(
                row()
                    .child(self.market_action(
                        "market-prev",
                        self.tr("上一页", "Previous"),
                        index > 0,
                        cx,
                        move |shell, cx| {
                            shell.resource_settings.plugins.market.page = index.saturating_sub(1);
                            cx.notify();
                        },
                    ))
                    .child(self.text(format!("{} / {count}", index + 1), 12., self.palette.muted))
                    .child(self.market_action(
                        "market-next",
                        self.tr("下一页", "Next"),
                        index + 1 < count,
                        cx,
                        move |shell, cx| {
                            shell.resource_settings.plugins.market.page = index + 1;
                            cx.notify();
                        },
                    )),
            );
        }
        if matches!(state.group, Some(Group::Matrix(_))) {
            return body
                .child(self.text(
                    format!(
                        "{} {HOST_VERSION} · {}-{}",
                        self.tr("当前", "Current"),
                        std::env::consts::OS,
                        std::env::consts::ARCH
                    ),
                    12.,
                    self.palette.muted,
                ))
                .children(
                    entries
                        .into_iter()
                        .skip(index * RELEASES_PER_PAGE)
                        .take(RELEASES_PER_PAGE)
                        .map(|(position, release)| self.matrix_row(position, release)),
                );
        }
        body.children(
            entries
                .into_iter()
                .skip(index * RELEASES_PER_PAGE)
                .take(RELEASES_PER_PAGE)
                .map(|(position, release)| self.market_card(snapshot, position, release, cx)),
        )
    }
}
