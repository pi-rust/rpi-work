//! Provider cards and a model search independent of settings navigation search.

use gpui::{
    ClipboardItem, Context, Div, ElementId, FontWeight, SharedString, Window, div, point,
    prelude::*, px,
};
use work_core::api::{
    CredentialLocation, ProviderAction, ProviderApi, ProviderDefaults, ProviderEntry,
    ProviderModel, StoredCredential,
};

use super::{CredentialChange, Panel, Shell, quick_setup};
use crate::shell::editor::SearchInput;

const PREVIEW_MODELS: usize = 4;
const MODEL_PAGE: usize = 8;

fn matches_model(model: &ProviderModel, query: &str) -> bool {
    model.id.to_lowercase().contains(query) || model.name.to_lowercase().contains(query)
}

fn model_labels(model: &ProviderModel) -> (&str, Option<&str>) {
    let name = model.name.trim();
    if name.is_empty() || name == model.id {
        (&model.id, None)
    } else {
        (name, (!model.id.is_empty()).then_some(model.id.as_str()))
    }
}

fn model_capabilities(model: &ProviderModel, locale: crate::shell::settings::Locale) -> String {
    let mut details = Vec::new();
    if let Some(context) = model.context_window {
        details.push(format!(
            "{} {}",
            locale.text("上下文", "Context"),
            work_viewmodel::observability::metrics::grouped(Some(context as f64))
        ));
    }
    if let Some(output) = model.max_tokens {
        details.push(format!(
            "{} {}",
            locale.text("最大输出", "Max output"),
            work_viewmodel::observability::metrics::grouped(Some(output as f64))
        ));
    }
    if model.reasoning {
        details.push(locale.text("推理", "Reasoning").to_owned());
    }
    details.join(" · ")
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::shell) enum ProviderSearch {
    Models,
    Directory,
    Discovery,
}

impl ProviderSearch {
    pub(in crate::shell) fn placeholder(self, shell: &Shell) -> &'static str {
        match self {
            Self::Models => shell.tr(
                "搜索模型 ID 或显示名称",
                "Search model IDs or display names",
            ),
            Self::Directory => shell.tr("搜索供应商", "Search providers"),
            Self::Discovery => shell.tr("搜索模型 ID", "Search model IDs"),
        }
    }
}

impl Panel {
    pub(super) fn init_search(&mut self, field: ProviderSearch, cx: &Context<Shell>) {
        self.searches[field as usize].get_or_insert_with(|| SearchInput::new(cx));
    }

    pub(in crate::shell) fn search_input(&self, field: ProviderSearch) -> Option<&SearchInput> {
        self.searches[field as usize].as_ref()
    }

    pub(in crate::shell) fn search_input_mut(
        &mut self,
        field: ProviderSearch,
    ) -> Option<&mut SearchInput> {
        self.searches[field as usize].as_mut()
    }

    pub(in crate::shell) fn focused_search(&self, window: &Window) -> Option<ProviderSearch> {
        let fields: &[ProviderSearch] = if self.choosing_provider() {
            &[ProviderSearch::Directory]
        } else if self.editing() {
            &[ProviderSearch::Discovery]
        } else {
            &[ProviderSearch::Models]
        };
        fields.iter().copied().find(|field| {
            self.search_input(*field)
                .is_some_and(|input| input.focus.is_focused(window))
        })
    }

    pub(super) fn search_query(&self, field: ProviderSearch) -> String {
        self.search_input(field)
            .map_or_else(String::new, |input| input.buffer.text.trim().to_lowercase())
    }
}

impl Shell {
    /// Reveal the focused group after Tab without adding another scroll container.
    pub(super) fn provider_focus_region(
        &self,
        id: impl Into<ElementId>,
        child: impl IntoElement,
        cx: &Context<Self>,
    ) -> Div {
        let focus = self
            .provider_settings
            .focus_regions
            .borrow_mut()
            .entry(id.into())
            .or_insert_with(|| cx.focus_handle())
            .clone();
        let requested = self.provider_settings.reveal_focus.clone();
        let scroll = if self.provider_settings.editing() {
            self.provider_settings.modal_scroll.clone()
        } else {
            self.settings.content_scroll.clone()
        };
        div()
            .min_w_0()
            .track_focus(&focus)
            .tab_index(0)
            .tab_stop(false)
            .on_children_prepainted(move |children, window, cx| {
                if !requested.get() || !focus.contains_focused(window, cx) {
                    return;
                }
                let Some(bounds) = children.first() else {
                    return;
                };
                requested.set(false);
                let viewport = scroll.bounds();
                let top = viewport.top() + px(8.0);
                let bottom = viewport.bottom() - px(8.0);
                let delta = if bounds.top() < top {
                    top - bounds.top()
                } else if bounds.bottom() > bottom {
                    bottom - bounds.bottom()
                } else {
                    px(0.0)
                };
                if delta != px(0.0) {
                    let scroll = scroll.clone();
                    window.defer(cx, move |window, _| {
                        scroll.set_offset(point(px(0.0), scroll.offset().y + delta));
                        window.refresh();
                    });
                }
            })
            .child(child)
    }

    pub(in crate::shell) fn clear_provider_search(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(input) = self
            .provider_settings
            .focused_search(window)
            .and_then(|field| self.provider_settings.search_input_mut(field))
        else {
            return false;
        };
        if input.buffer.text.is_empty() {
            return false;
        }
        input.clear();
        self.provider_settings.reset_discovery_page();
        cx.notify();
        true
    }

    pub(super) fn provider_search(&self, field: ProviderSearch, cx: &mut Context<Self>) -> Div {
        let palette = self.palette;
        let row = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .min_w(px(140.0))
                    .flex()
                    .items_center()
                    .min_h(px(36.0))
                    .gap_2()
                    .px_2()
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(palette.line)
                    .child(crate::icons::icon("search", 14.0, palette.muted).flex_none())
                    .child(self.provider_search_element(field, cx)),
            )
            .when(
                !self.provider_settings.search_query(field).is_empty(),
                |row| {
                    row.child(
                        self.provider_button(
                            ("clear-provider-search", field as usize),
                            self.tr("清除搜索", "Clear Search"),
                        )
                        .on_click(cx.listener(
                            move |shell, _, window, cx| {
                                if let Some(input) = shell.provider_settings.search_input_mut(field)
                                {
                                    input.clear();
                                    input.focus.focus(window);
                                }
                                if field == ProviderSearch::Discovery {
                                    shell.provider_settings.reset_discovery_page();
                                }
                                cx.notify();
                            },
                        )),
                    )
                },
            );
        self.provider_focus_region(("provider-search-region", field as usize), row, cx)
    }

    pub(super) fn provider_cards(
        &self,
        providers: &[ProviderEntry],
        cx: &mut Context<Self>,
    ) -> Div {
        let query = self.provider_settings.search_query(ProviderSearch::Models);
        let matching: Vec<_> = providers
            .iter()
            .filter(|provider| {
                query.is_empty()
                    || provider.definition.as_ref().is_some_and(|definition| {
                        definition
                            .models
                            .iter()
                            .any(|model| matches_model(model, &query))
                    })
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .gap_3()
            .when(!query.is_empty(), |list| {
                let count = matching
                    .iter()
                    .filter_map(|provider| provider.definition.as_ref())
                    .flat_map(|definition| &definition.models)
                    .filter(|model| matches_model(model, &query))
                    .count();
                list.child(self.text(
                    format!("{} {}", count, self.tr("个匹配模型", "matching models")),
                    12.0,
                    self.palette.muted,
                ))
            })
            .when(matching.is_empty(), |body| {
                body.child(self.text(
                    self.tr(
                        "没有匹配的模型。请尝试其他 ID 或显示名称，或清除搜索。",
                        "No matching models. Try another ID or display name, or clear the search.",
                    ),
                    13.0,
                    self.palette.muted,
                ))
            })
            .children(
                matching
                    .into_iter()
                    .map(|provider| self.provider_card(provider, &query, cx)),
            )
    }

    fn provider_card(&self, provider: &ProviderEntry, query: &str, cx: &mut Context<Self>) -> Div {
        let palette = self.palette;
        let name = quick_setup::entry_name(&provider.id, Some(provider));
        let current = self.session.is_some()
            && self
                .composer_config
                .observed
                .as_ref()
                .is_some_and(|observed| {
                    observed.runtime.provider.as_deref() == Some(provider.id.as_str())
                });
        let count = provider.definition.as_ref().map_or(0, |d| d.models.len());
        let host = provider.definition.as_ref().and_then(|d| {
            reqwest::Url::parse(&d.base_url)
                .ok()?
                .host_str()
                .map(str::to_owned)
        });
        let expanded = !query.is_empty()
            || self
                .provider_settings
                .expanded_providers
                .contains(&provider.id);
        let status = match provider.stored_credential {
            StoredCredential::OAuth => Some(self.tr("已保存订阅授权", "Subscription saved")),
            StoredCredential::ApiKey => Some(self.tr("已保存 API Key", "API key saved")),
            StoredCredential::Other => Some(self.tr("已保存凭据", "Credentials saved")),
            StoredCredential::None if provider.config_key_present => {
                Some(self.tr("已配置凭据", "Credentials configured"))
            }
            StoredCredential::None => None,
        };
        let id = provider.id.clone();
        let open = cx
            .listener(move |shell, _, window, cx| shell.open_provider_management(&id, window, cx));
        let header = div()
            .flex()
            .items_center()
            .gap_2()
            .min_w_0()
            .px_3()
            .py_2()
            .child(
                self.button(
                    SharedString::from(format!("manage-provider-{}", provider.id)),
                    "",
                )
                .flex_1()
                .min_w_0()
                .h_auto()
                .min_h(px(40.0))
                .justify_start()
                .gap_2()
                .px_0()
                .tab_index(0)
                .focus(|style| style.bg(palette.hover))
                .child(self.provider_logo(&provider.id))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            self.text(name.to_owned(), 14.0, palette.text)
                                .font_weight(FontWeight::SEMIBOLD)
                                .truncate(),
                        )
                        .when_some(host, |col, host| {
                            col.child(self.text(host, 12.0, palette.muted).truncate())
                        }),
                )
                .on_click(open),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_end()
                    .gap_2()
                    .when(current, |bar| {
                        bar.child(self.text(self.tr("本会话使用中", "In use"), 11.0, palette.muted))
                    })
                    .when_some(status, |bar, status| {
                        bar.child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .child(div().size(px(5.0)).rounded_full().bg(palette.success))
                                .child(self.text(status, 11.0, palette.muted)),
                        )
                    })
                    .when(provider.diagnostic.is_some(), |bar| {
                        bar.child(crate::icons::icon("circle-alert", 14.0, palette.danger))
                    })
                    .when(count > 0 && query.is_empty(), |bar| {
                        let id = provider.id.clone();
                        bar.child(
                            self.button(
                                SharedString::from(format!("toggle-provider-models-{id}")),
                                "",
                            )
                            .gap_1()
                            .tab_index(0)
                            .focus(|style| style.bg(palette.hover))
                            .child(self.text(
                                format!("{count} {}", self.tr("个模型", "models")),
                                12.0,
                                palette.text,
                            ))
                            .child(crate::icons::icon(
                                if expanded {
                                    "chevron-up"
                                } else {
                                    "chevron-down"
                                },
                                12.0,
                                palette.muted,
                            ))
                            .on_click(cx.listener(
                                move |shell, _, _, cx| {
                                    let set = &mut shell.provider_settings.expanded_providers;
                                    if !set.remove(&id) {
                                        set.insert(id.clone());
                                    }
                                    cx.notify();
                                },
                            )),
                        )
                    })
                    .child(
                        self.provider_icon_action(
                            SharedString::from(format!("provider-management-{}", provider.id)),
                            "chevron-right",
                            self.tr("管理供应商", "Manage Provider").to_owned(),
                        )
                        .on_click(cx.listener({
                            let id = provider.id.clone();
                            move |shell, _, window, cx| {
                                shell.open_provider_management(&id, window, cx)
                            }
                        })),
                    ),
            );
        div()
            .min_w_0()
            .flex_none()
            .rounded(px(10.0))
            .border_1()
            .border_color(palette.line)
            .overflow_hidden()
            .child(self.provider_focus_region(
                SharedString::from(format!("provider-heading-region-{}", provider.id)),
                header,
                cx,
            ))
            .when(
                expanded && count > 0 && !self.provider_settings.editing(),
                |row| {
                    row.child(
                        div()
                            .border_t_1()
                            .border_color(palette.line)
                            .bg(palette.side)
                            .pl(px(52.0))
                            .pr_3()
                            .pb_1()
                            .child(self.provider_models(provider, query, cx)),
                    )
                },
            )
    }

    pub(super) fn provider_model_identity(&self, model: &ProviderModel) -> Div {
        let (title, id) = model_labels(model);
        let title = if title.is_empty() {
            self.tr("未填写模型 ID", "Model ID is empty")
        } else {
            title
        };
        let details = model_capabilities(model, self.preferences.locale);
        div()
            .flex_1()
            .min_w_0()
            .child(
                self.text(title.to_owned(), 13.0, self.palette.text)
                    .w_full()
                    .font_weight(FontWeight::MEDIUM)
                    .truncate(),
            )
            .when_some(id, |col, id| {
                col.child(
                    self.text(id.to_owned(), 12.0, self.palette.muted)
                        .w_full()
                        .truncate(),
                )
            })
            .when(!details.is_empty(), |col| {
                col.child(self.text(details, 11.0, self.palette.muted))
            })
    }

    pub(super) fn provider_credential_status(&self, provider: &ProviderEntry) -> Div {
        let palette = self.palette;
        let stored = match provider.stored_credential {
            StoredCredential::None => self.tr(
                "授权文件：未保存凭据",
                "Authorization file: no saved credentials",
            ),
            StoredCredential::ApiKey => self.tr(
                "授权文件：API Key 已保存  ••••••••",
                "Authorization file: API key saved  ••••••••",
            ),
            StoredCredential::OAuth => self.tr(
                "授权文件：订阅登录已保存  ••••••••",
                "Authorization file: subscription sign-in saved  ••••••••",
            ),
            StoredCredential::Other => self.tr(
                "授权文件：凭据已保存  •••••••••",
                "Authorization file: credentials saved  ••••••••",
            ),
        };
        div().flex().flex_col().gap_1()
            .child(self.text(stored, 13.0, palette.text))
            .when(provider.config_key_present, |status| status.child(self.text(
                self.tr("服务商配置：已配置凭据来源", "Provider configuration: credential source configured"), 13.0, palette.text,
            )))
            .when(provider.stored_credential == StoredCredential::None && !provider.config_key_present, |status| status.child(self.text(
                self.tr("可添加 API Key；节点也可能使用环境变量或其他运行配置。", "Add an API key. The node may also use environment variables or other runtime settings."), 12.0, palette.muted,
            )))
    }

    pub(super) fn provider_management_actions(
        &self,
        provider: &ProviderEntry,
        cx: &mut Context<Self>,
    ) -> Div {
        let palette = self.palette;
        let writable = self.provider_settings.writable_catalog().is_some();
        let dirty = self.provider_settings.definition_dirty();
        let can_act = writable && !dirty;
        let actions = div()
            .flex()
            .flex_col()
            .gap_2()
            .border_t_1()
            .border_color(palette.line)
            .pt_3()
            .child(
                self.text(self.tr("授权", "Authorization"), 14.0, palette.text)
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .child(self.provider_credential_status(provider))
            .when(!writable, |body| {
                body.child(self.text(
                    self.tr("当前配置为只读。", "These settings are read-only."),
                    12.0,
                    palette.muted,
                ))
            })
            .when(dirty, |body| {
                body.child(self.text(
                    self.tr(
                        "先应用或放弃当前编辑，再管理已保存的授权。",
                        "Apply or discard your edits before managing saved authorization.",
                    ),
                    12.0,
                    palette.muted,
                ))
            })
            .when(writable, |body| {
                body.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .children(self.provider_definition_actions(provider, can_act, cx))
                        .children(self.provider_subscription_action(provider, can_act, cx))
                        .children(
                            [
                                (
                                    "provider-key",
                                    if provider.stored_credential == StoredCredential::None {
                                        self.tr("添加授权 API Key", "Add Authorization API Key")
                                    } else {
                                        self.tr("更换授权 API Key", "Replace Authorization API Key")
                                    },
                                    CredentialChange::SetKey,
                                ),
                                (
                                    "provider-clear-stored",
                                    self.tr(
                                        "删除授权文件中的凭据",
                                        "Delete Authorization Credentials",
                                    ),
                                    CredentialChange::Clear(CredentialLocation::Stored),
                                ),
                                (
                                    "provider-clear-config",
                                    self.tr(
                                        "删除服务商配置中的凭据",
                                        "Delete Configuration Credentials",
                                    ),
                                    CredentialChange::Clear(CredentialLocation::Config),
                                ),
                            ]
                            .into_iter()
                            .filter(|(_, _, change)| change.available(provider))
                            .map(|(button, label, change)| {
                                let id = provider.id.clone();
                                self.provider_button(
                                    SharedString::from(format!("{button}-{id}")),
                                    label,
                                )
                                .when(matches!(change, CredentialChange::Clear(_)), |button| {
                                    button
                                        .border_color(palette.danger)
                                        .text_color(palette.danger)
                                })
                                .when(!can_act, |button| button.opacity(0.55).tab_stop(false))
                                .when(can_act, |button| {
                                    button.on_click(cx.listener(move |shell, _, window, cx| {
                                        shell.open_credential_editor(&id, change, window, cx)
                                    }))
                                })
                            }),
                        ),
                )
            });
        self.provider_focus_region("provider-authorization-region", actions, cx)
    }

    pub(super) fn provider_connection_summary(
        &self,
        definition: &work_core::api::ProviderDefinition,
    ) -> Div {
        let palette = self.palette;
        let protocol = match definition.api {
            ProviderApi::AnthropicMessages => "Anthropic Messages",
            ProviderApi::OpenaiCompletions => "OpenAI Completions",
            ProviderApi::OpenaiResponses => "OpenAI Responses",
        };
        div()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_1()
            .child(self.text(protocol, 13.0, palette.text))
            .child(
                self.text(definition.base_url.clone(), 12.0, palette.muted)
                    .font_family(crate::shell::rich_text::CODE_FONT)
                    .truncate(),
            )
    }

    pub(super) fn provider_defaults(&self, defaults: &ProviderDefaults) -> Div {
        let model = match (&defaults.provider, &defaults.model) {
            (Some(provider), Some(model)) => format!("{provider} · {model}"),
            (_, Some(model)) => model.clone(),
            _ => self.tr("自动", "Auto").to_owned(),
        };
        div()
            .min_w_0()
            .flex()
            .items_center()
            .gap_2()
            .child(
                self.text(
                    self.tr("全局默认模型", "Global default model"),
                    13.0,
                    self.palette.muted,
                )
                .flex_none(),
            )
            .child(
                self.text(model, 14.0, self.palette.text)
                    .min_w_0()
                    .truncate(),
            )
    }

    pub(super) fn provider_models(
        &self,
        provider: &ProviderEntry,
        query: &str,
        cx: &mut Context<Self>,
    ) -> Div {
        let palette = self.palette;
        let current_model = self
            .composer_config
            .observed
            .as_ref()
            .filter(|observed| {
                self.session.is_some()
                    && observed.runtime.provider.as_deref() == Some(provider.id.as_str())
            })
            .and_then(|observed| observed.runtime.model_id.as_deref());
        let mut models: Vec<_> = provider
            .definition
            .as_ref()
            .into_iter()
            .flat_map(|definition| definition.models.iter().enumerate())
            .filter(|(_, model)| matches_model(model, query))
            .collect();
        let defaults = self
            .provider_settings
            .catalog
            .as_ref()
            .and_then(|c| c.as_ref().ok())
            .and_then(|c| c.defaults.as_ref());
        let writable = self.provider_settings.writable_catalog().is_some();
        let default_model = defaults
            .filter(|d| d.provider.as_deref() == Some(&provider.id))
            .and_then(|d| d.model.as_deref());
        models.sort_by_key(|(_, model)| {
            (
                Some(model.id.as_str()) != default_model,
                Some(model.id.as_str()) != current_model,
            )
        });
        let count = models.len();
        let limit = self
            .provider_settings
            .visible_models
            .get(&provider.id)
            .copied()
            .unwrap_or(PREVIEW_MODELS);
        div()
            .flex()
            .flex_col()
            .gap_2()
            .min_w_0()
            .when(self.provider_settings.editing(), |list| {
                list.border_t_1().border_color(palette.line).pt_2().child(
                    self.text(
                        format!("{} · {count}", self.tr("模型", "Models")),
                        13.0,
                        palette.text,
                    )
                    .font_weight(FontWeight::SEMIBOLD),
                )
            })
            .when(count == 0, |list| {
                list.child(self.text(
                    if !query.is_empty() {
                        self.tr("没有匹配的模型。", "No matching models.")
                    } else {
                        self.tr(
                            "尚未添加模型。可获取模型列表，或手动填写 Model ID。",
                            "No models yet. Fetch the model list or enter a model ID manually.",
                        )
                    },
                    12.0,
                    palette.muted,
                ))
            })
            .children(models.into_iter().take(limit).map(|(index, model)| {
                let copy_id = model.id.clone();
                let is_default = default_model == Some(&model.id);
                let in_session = Some(model.id.as_str()) == current_model;
                let row = div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap_2()
                    .py_1()
                    .child(self.provider_model_identity(model))
                    .when(is_default || in_session, |row| {
                        let status = match (is_default, in_session) {
                            (true, true) => self.tr("全局默认 · 本会话", "Default · This session"),
                            (true, false) => self.tr("全局默认", "Global default"),
                            _ => self.tr("本会话", "This session"),
                        };
                        row.child(self.text(status, 11.0, palette.muted).flex_none())
                    })
                    .when_some(defaults, |row, _| {
                        if is_default {
                            return row;
                        }
                        let provider_id = provider.id.clone();
                        let model_id = model.id.clone();
                        row.child(
                            self.setting_choice(
                                SharedString::from(format!("default-model-{provider_id}-{index}")),
                                self.tr("设为默认", "Set as default"),
                                false,
                            )
                            .h(px(28.0))
                            .px_2()
                            .when(writable, |button| {
                                button.on_click(cx.listener(move |shell, _, window, cx| {
                                    let id = provider_id.clone();
                                    let model = model_id.clone();
                                    shell.write_provider_settings(
                                        ProviderAction::SetDefaultModel {
                                            id: id.clone(),
                                            model: model.clone(),
                                        },
                                        move |catalog| {
                                            catalog.defaults.as_ref().is_some_and(|d| {
                                                d.provider.as_ref() == Some(&id)
                                                    && d.model.as_ref() == Some(&model)
                                            })
                                        },
                                        window,
                                        cx,
                                    );
                                }))
                            })
                            .when(!writable, |button| button.opacity(0.55).tab_stop(false)),
                        )
                    })
                    .child(
                        self.provider_icon_action(
                            SharedString::from(format!(
                                "copy-provider-model-{}-{index}",
                                provider.id
                            )),
                            "copy",
                            format!("{} · {}", self.tr("复制模型 ID", "Copy model ID"), model.id),
                        )
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(copy_id.clone()));
                        })),
                    );
                self.provider_focus_region(
                    SharedString::from(format!("provider-model-region-{}-{index}", provider.id)),
                    row,
                    cx,
                )
            }))
            .when(count > limit || limit > PREVIEW_MODELS, |list| {
                list.child(
                    self.provider_focus_region(
                        SharedString::from(format!(
                            "provider-model-pagination-region-{}",
                            provider.id
                        )),
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .when(count > limit, |actions| {
                                let id = provider.id.clone();
                                actions.child(
                                    self.setting_choice(
                                        SharedString::from(format!("more-provider-models-{id}")),
                                        self.tr("显示更多模型", "Show More Models"),
                                        false,
                                    )
                                    .on_click(cx.listener(
                                        move |shell, _, _, cx| {
                                            shell.provider_settings.visible_models.insert(
                                                id.clone(),
                                                limit.saturating_add(MODEL_PAGE),
                                            );
                                            cx.notify();
                                        },
                                    )),
                                )
                            })
                            .when(limit > PREVIEW_MODELS, |actions| {
                                let id = provider.id.clone();
                                actions.child(
                                    self.setting_choice(
                                        SharedString::from(format!(
                                            "collapse-provider-models-{id}"
                                        )),
                                        self.tr("收起模型列表", "Collapse Models"),
                                        false,
                                    )
                                    .on_click(cx.listener(
                                        move |shell, _, _, cx| {
                                            shell.provider_settings.visible_models.remove(&id);
                                            cx.notify();
                                        },
                                    )),
                                )
                            }),
                        cx,
                    ),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn configured_model_labels_show_the_id_once_and_keep_distinct_names() {
        let mut model = ProviderModel {
            id: "auto/gpt-6.2-sol".into(),
            name: "auto/gpt-6.2-sol".into(),
            reasoning: true,
            context_window: None,
            max_tokens: None,
        };
        assert_eq!(model_labels(&model), ("auto/gpt-6.2-sol", None));
        model.name = "  ".into();
        assert_eq!(model_labels(&model), ("auto/gpt-6.2-sol", None));
        model.name = "Studio".into();
        assert_eq!(model_labels(&model), ("Studio", Some("auto/gpt-6.2-sol")));
    }

    #[test]
    fn model_search_matches_exact_ids_and_display_names_without_case_sensitivity() {
        let model = ProviderModel {
            id: "group/Cheap-First".into(),
            name: "快速模型 Alpha".into(),
            reasoning: false,
            context_window: None,
            max_tokens: None,
        };
        assert!(matches_model(&model, "group/cheap"));
        assert!(matches_model(&model, "快速模型"));
        assert!(matches_model(&model, "alpha"));
        assert!(!matches_model(&model, "unknown"));
        assert!(matches_model(&model, ""));
    }
}
