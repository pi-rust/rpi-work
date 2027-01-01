//! Native presentation. Values are data, and only a static manifest can link a button to a panel.
mod chart;
mod controls;
mod grid;
pub(super) mod message_cards;
use super::{ActionTarget, Binding, Contribution, Key, Shell, Surface, UiSlot};
use gpui::{AnyElement, Context, SharedString, div, prelude::*, px, relative};
use work_plugin_api::UiComponent;

const CONTENT_HEIGHT: f32 = 156.;
const TRACK_HEIGHT: f32 = 5.;

impl Shell {
    pub(in crate::shell) fn workspace_plugin_tasks(
        &self,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        if !self.has_plugin_slot(UiSlot::WorkspaceTasksItems)
            && !self.has_plugin_slot(UiSlot::WorkspaceTasksActions)
        {
            return None;
        }
        let mut groups = Vec::new();
        for record in self
            .desktop_plugins
            .archives
            .records()
            .iter()
            .filter(|r| r.enabled)
        {
            let id = &record.manifest.id;
            let items = self.plugin_detail_items(UiSlot::WorkspaceTasksItems, id, cx);
            let actions = self.plugin_detail_items(UiSlot::WorkspaceTasksActions, id, cx);
            if items.is_empty() && actions.is_empty() {
                continue;
            }
            groups.push(
                div()
                    .id(SharedString::from(format!("plugin-tasks/{id}")))
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .gap_1()
                    .child(self.text(id.clone(), 12., self.palette.muted).truncate())
                    .children(items)
                    .child(div().flex().flex_wrap().gap_1().children(actions)),
            );
        }
        (!groups.is_empty()).then(|| {
            div()
                .debug_selector(|| crate::frame_probe::selector("workspace-plugin-tasks".into()))
                .flex()
                .flex_col()
                .gap_2()
                .min_w_0()
                .child(self.text(
                    self.tr("工作区任务", "Workspace tasks"),
                    14.,
                    self.palette.text,
                ))
                .children(groups)
                .into_any_element()
        })
    }
    pub(in crate::shell) fn plugin_component_group(
        &self,
        slot: UiSlot,
        target: ActionTarget,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let mut content = Vec::new();
        for (_, action, _) in self.context_actions(slot, target.clone()) {
            let source = &action.source;
            if let Some(component) =
                self.plugin_component(&source.key, &source.binding, slot, Some(&target), cx)
            {
                content.push(component);
            }
        }
        let group = self.plugin_context_group(slot, target, cx)?;
        if content.is_empty() {
            return Some(group);
        }
        Some(
            div()
                .flex()
                .flex_col()
                .min_w_0()
                .gap_1()
                .child(group)
                .children(content)
                .into_any_element(),
        )
    }
    pub(super) fn plugin_component(
        &self,
        key: &Key,
        binding: &Binding,
        slot: UiSlot,
        context: Option<&ActionTarget>,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        if !slot.supports_component() {
            return None;
        }
        let entry = self.desktop_plugins.entry(key, slot)?;
        let Contribution::Ui {
            component, title, ..
        } = entry.view
        else {
            return None;
        };
        let instance = context.and_then(ActionTarget::instance);
        let live = (slot != UiSlot::MessageRenderer)
            .then(|| self.live_item_for(key, binding, instance))
            .flatten();
        let published = live.and_then(|item| item.component.as_ref());
        if let Some(update) = published
            && (!update.allows_live() || component.as_deref().is_some_and(|c| !c.allows_live()))
        {
            return None;
        }
        let card = if slot == UiSlot::MessageRenderer {
            self.message_card_data(key, binding, context?, cx)
        } else {
            None
        };
        let view = card.or(published).or(component.as_deref())?;
        if !view.valid_for(slot) {
            return None;
        }
        let id = SharedString::from(format!(
            "plugin-component/{}/{}",
            key.plugin, key.contribution
        ));
        let row = div()
            .id(id.clone())
            .debug_selector(move || id.to_string())
            .min_w_0()
            .flex()
            .flex_col()
            .gap_1()
            .max_h(px(CONTENT_HEIGHT))
            .overflow_y_scroll();
        let p = self.palette;
        let revision = (
            self.desktop_plugins.archives.revision,
            self.navigation_revision,
        );
        let label = |s: &String| self.text(s.clone(), 12., p.text).min_w_0().truncate();
        let element = match view {
            UiComponent::Metric { label: name, value } => row
                .child(self.text(name.clone(), 12., p.muted).truncate())
                .child(self.text(value.clone(), 20., p.text).truncate()),
            UiComponent::Sparkline { values } => row.child(chart::plot(values, false, true, p)),
            UiComponent::Chart {
                label: name,
                style,
                values,
            } => row
                .child(label(name))
                .child(chart::plot(values, style == "bar", false, p)),
            UiComponent::Timeline { items } => row.children(items.iter().map(|item| {
                div()
                    .flex_none()
                    .border_l_2()
                    .border_color(p.focus)
                    .pl_2()
                    .child(label(&item.label))
                    .child(self.text(item.body.clone(), 12., p.muted))
            })),
            UiComponent::Empty { message } => row.items_center().py_2().child(
                self.text(message.clone(), 12., p.muted)
                    .debug_selector(|| crate::frame_probe::selector("plugin-empty".into())),
            ),
            UiComponent::Alert { level, message } => {
                let (name, color) = match level.as_str() {
                    "error" => (self.tr("错误", "Error"), p.danger),
                    "warning" => (self.tr("警告", "Warning"), p.warning),
                    "success" => (self.tr("成功", "Success"), p.success),
                    _ => (self.tr("提示", "Info"), p.info),
                };
                row.bg(p.subtle)
                    .border_l_2()
                    .border_color(color)
                    .p_2()
                    .child(self.text(name, 12., color).debug_selector(|| {
                        crate::frame_probe::selector(format!("plugin-alert-{level}"))
                    }))
                    .child(self.text(message.clone(), 12., p.text))
            }
            UiComponent::Tabs { items } | UiComponent::Segmented { items } => {
                row.child(controls::Pages {
                    items: items
                        .iter()
                        .map(|i| (i.label.clone(), i.body.clone()))
                        .collect(),
                    segmented: matches!(view, UiComponent::Segmented { .. }),
                    palette: p,
                    revision,
                })
            }
            UiComponent::Input(_)
            | UiComponent::Select(_)
            | UiComponent::Checkbox(_)
            | UiComponent::Form { .. } => {
                let source = Surface {
                    key: key.clone(),
                    binding: binding.clone(),
                };
                row.child(self.plugin_form(source, slot, context, view, cx)?)
            }
            UiComponent::Badge { label: text } => row
                .items_start()
                .child(label(text).px_2().rounded_md().bg(p.selected_bg)),
            UiComponent::Progress { percent } => row
                .child(self.text(format!("{percent}%"), 12., p.muted))
                .child(
                    div().w_full().h(px(TRACK_HEIGHT)).bg(p.line).child(
                        div()
                            .h_full()
                            .w(relative(f32::from(*percent) / 100.))
                            .bg(p.focus),
                    ),
                ),
            UiComponent::List { items } => row.children(items.iter().map(label)),
            UiComponent::Tree { .. }
            | UiComponent::Table { .. }
            | UiComponent::PivotTable { .. }
            | UiComponent::TablePreview { .. } => {
                let source = Surface {
                    key: key.clone(),
                    binding: binding.clone(),
                };
                let mount = grid::Mount::new(self, source, slot, instance, title, live, view)?;
                row.child(grid::Grid::new(self, mount, cx))
            }
            UiComponent::Disclosure { summary, body } => {
                let selection = (revision.0, revision.1, key.clone());
                let open = self.plugin_ui.disclosure.as_ref() == Some(&selection);
                row.child(
                    self.button(
                        "toggle-section",
                        &format!("{} {summary}", if open { "▾" } else { "▸" }),
                    )
                    .debug_selector(|| {
                        format!("plugin-disclosure/{}/{}", key.plugin, key.contribution)
                    })
                    .tab_index(0)
                    .on_click(cx.listener(move |shell, _, _, cx| {
                        if revision
                            != (
                                shell.desktop_plugins.archives.revision,
                                shell.navigation_revision,
                            )
                        {
                            return;
                        }
                        shell.plugin_ui.disclosure = (!open).then(|| selection.clone());
                        shell.repaint_transcript(cx);
                        cx.notify();
                        cx.stop_propagation();
                    })),
                )
                .when(open, |r| r.child(self.text(body.clone(), 12., p.muted)))
            }
            UiComponent::Buttons { items } => {
                row.flex_row()
                    .flex_wrap()
                    .children(items.iter().enumerate().filter_map(|(index, button)| {
                        let context = context.cloned();
                        let sequence = self.files.plugin_sequence();
                        let source = Surface {
                            key: key.clone(),
                            binding: binding.clone(),
                        };
                        let target =
                            self.resolve_panel_target(key.plugin.clone(), button.target.clone())?;
                        if target.binding != *binding {
                            return None;
                        }
                        Some(
                            self.button(("component-button", index), &button.label)
                                .tab_index(0)
                                .on_click(cx.listener(move |shell, _, window, cx| {
                                    cx.stop_propagation();
                                    if revision
                                        != (
                                            shell.desktop_plugins.archives.revision,
                                            shell.navigation_revision,
                                        )
                                    {
                                        return;
                                    }
                                    let Some(entry) = shell.plugin_surface(&source, slot) else {
                                        return;
                                    };
                                    if matches!(
                                        context,
                                        Some(ActionTarget::Editor { .. } | ActionTarget::Git)
                                    ) && sequence != shell.files.plugin_sequence()
                                    {
                                        return;
                                    }
                                    if !shell.display_condition(
                                        entry.view,
                                        &source.binding,
                                        context.as_ref(),
                                    ) || shell
                                        .live_item_for(
                                            &source.key,
                                            &source.binding,
                                            context.as_ref().and_then(ActionTarget::instance),
                                        )
                                        .is_some_and(|i| !i.visible || i.component.is_some())
                                    {
                                        return;
                                    }
                                    if shell
                                        .resolve_panel_target(
                                            source.key.plugin.clone(),
                                            target.key.contribution.clone(),
                                        )
                                        .as_ref()
                                        != Some(&target)
                                    {
                                        return;
                                    }
                                    if !shell.plugin_origin_current(
                                        slot,
                                        context.as_ref().and_then(ActionTarget::instance),
                                    ) || !shell.exit_plugin_settings(window, cx)
                                    {
                                        return;
                                    }
                                    if Shell::developer_slot(slot)
                                        || slot == UiSlot::WorkspaceCommandProviders
                                    {
                                        shell.close_workbench_search(window, cx);
                                    }
                                    shell.show_plugin_panel(target.clone(), window, cx);
                                })),
                        )
                    }))
            }
        };
        Some(element.into_any_element())
    }
}

#[cfg(all(test, feature = "ui-tests"))]
#[gpui::test]
fn workspace_task_components_and_details_are_scoped(cx: &mut gpui::TestAppContext) {
    use crate::shell::{desktop_plugins::Store, workbench::Workbench};
    use serde_json::json;
    let cx = super::plugin_tabs_fixture(cx, false, false);
    let mut manifest: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../examples/work-plugin-workbench/plugin.json"
    ))
    .unwrap();
    manifest["engines"]["work"] = json!(super::super::HOST_VERSION);
    let store=Store(serde_json::from_value(json!({"revision":2,"records":[{"manifest":manifest,"enabled":true,"sha256":"a".repeat(64),"inspector_grants":[work_plugin_api::TAKE_UI_ACTION,work_plugin_api::OBSERVE_LIFECYCLE]}]})).unwrap());
    store.records()[0]
        .manifest
        .validate(super::super::HOST_VERSION)
        .unwrap();
    let view = cx.update(|window, cx| {
        let view = Workbench::from_window(window, cx)
            .unwrap()
            .read(cx)
            .active();
        view.update(cx, |shell, cx| {
            shell.desktop_plugins.set_archives(store);
            for slot in [
                UiSlot::PluginDetailActions,
                UiSlot::PluginDetailSections,
                UiSlot::WorkspaceTasksActions,
                UiSlot::WorkspaceTasksItems,
            ] {
                assert!(shell.plugin_detail_items(slot, "foreign", cx).is_empty());
                assert_eq!(
                    shell
                        .plugin_detail_items(slot, "example.workbench", cx)
                        .len(),
                    1
                );
            }
            shell.open_resource_downloads(window, cx);
            shell.show_resource_downloads(window, cx);
        });
        view
    });
    cx.run_until_parked();
    let selector = "plugin-component/example.workbench/workspace-tasks-items";
    let before = cx.debug_bounds(selector).unwrap();
    assert!(cx.debug_bounds("workspace-plugin-tasks").is_some());
    let toggle = cx
        .debug_bounds("plugin-disclosure/example.workbench/workspace-tasks-items")
        .unwrap();
    cx.simulate_click(toggle.center(), Default::default());
    cx.run_until_parked();
    cx.update(|_, cx| assert!(view.read(cx).plugin_ui.disclosure.is_some()));
    assert!(cx.debug_bounds(selector).unwrap().size.height > before.size.height);
}
