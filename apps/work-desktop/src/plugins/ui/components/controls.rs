//! Local controls live only while their GPUI element is mounted. The host owns confirmation.
use super::{ActionTarget, Contribution, Shell, Surface, UiComponent, UiSlot};
use crate::{data::Node, theme::Palette};
use gpui::{App, Context, Entity, EntityInputHandler, WeakEntity, Window, div, prelude::*, px};
use gpui_component::{
    IndexPath, Selectable, Sizable,
    button::{Button, ButtonVariants},
    checkbox::Checkbox,
    input::{Input, InputState},
    select::{Select, SelectState},
};
use serde_json::{Map, Value};
use work_plugin_api::{TAKE_UI_ACTION, UiAction};

#[derive(IntoElement)]
pub(super) struct Pages {
    pub(super) items: Vec<(String, String)>,
    pub(super) segmented: bool,
    pub(super) palette: Palette,
    pub(super) revision: (u64, u64),
}

impl RenderOnce for Pages {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let revision = self.revision;
        let state = window.use_state(cx, |_, _| (revision, 0_usize));
        let (generation, index) = *state.read(cx);
        let selected = if generation == revision && index < self.items.len() {
            index
        } else {
            0
        };
        let p = self.palette;
        let controls = div()
            .flex()
            .flex_wrap()
            .min_w_0()
            .when(self.segmented, |row| row.p_1().rounded_md().bg(p.subtle))
            .children(self.items.iter().enumerate().map(|(i, (title, _))| {
                let state = state.clone();
                let active = selected == i;
                div()
                    .debug_selector(|| format!("plugin-page-{i}"))
                    .when(!self.segmented, |tab| {
                        tab.border_b_2()
                            .border_color(if active { p.focus } else { p.line })
                    })
                    .child(
                        Button::new(("page", i))
                            .small()
                            .ghost()
                            .selected(active)
                            .tab_index(0)
                            .label(title.clone())
                            .on_click(move |_, _, cx| {
                                cx.stop_propagation();
                                state.update(cx, |state, cx| {
                                    *state = (revision, i);
                                    cx.notify();
                                });
                            }),
                    )
            }));
        div()
            .flex()
            .flex_col()
            .gap_1()
            .flex_none()
            .min_w_0()
            .child(controls)
            .child(
                div()
                    .debug_selector(|| format!("plugin-page-body-{selected}"))
                    .text_size(px(12.))
                    .text_color(p.text)
                    .child(self.items[selected].1.clone()),
            )
    }
}

#[derive(Clone)]
struct Owner {
    source: Surface,
    slot: UiSlot,
    revision: (u64, u64),
    connection: Node,
    file_sequence: Option<u64>,
    instance: Option<String>,
}

impl Owner {
    fn same_mount(&self, next: &Self) -> bool {
        self.source == next.source
            && self.slot == next.slot
            && self.revision == next.revision
            && self.instance == next.instance
            && self.file_sequence == next.file_sequence
            && self.connection.same_connection(&next.connection)
    }

    fn current(&self, shell: &Shell, context: Option<&ActionTarget>) -> bool {
        let source = &self.source;
        let plugin = &source.key.plugin;
        if self.revision
            != (
                shell.desktop_plugins.archives.revision,
                shell.navigation_revision,
            )
            || !shell.node.as_ref().is_some_and(|n| {
                self.connection.same_connection(n) && (n.is_local() || shell.remote_online())
            })
            || self
                .file_sequence
                .is_some_and(|seq| seq != shell.files.plugin_sequence())
            || !shell.context_granted(plugin, TAKE_UI_ACTION)
            || shell
                .live_item_for(&source.key, &source.binding, self.instance.as_deref())
                .is_some_and(|v| !v.visible || v.component.is_some())
        {
            return false;
        }
        let Some(entry) = shell.plugin_surface(source, self.slot) else {
            return false;
        };
        let Contribution::Ui {
            action: Some(UiAction::RunAction { target }),
            component: Some(component),
            ..
        } = entry.view
        else {
            return false;
        };
        component.requires_submit()
            && shell.display_condition(entry.view, &source.binding, context)
            && shell
                .resolve_panel_target(plugin.clone(), target.clone())
                .is_some_and(|panel| panel.binding == source.binding)
    }
}

#[derive(IntoElement)]
pub(super) struct Form {
    owner: Owner,
    shell: WeakEntity<Shell>,
    context: Option<ActionTarget>,
    view: UiComponent,
    palette: Palette,
    confirm: &'static str,
    hint: &'static str,
    incomplete: &'static str,
}

impl Shell {
    pub(super) fn plugin_form(
        &self,
        source: Surface,
        slot: UiSlot,
        context: Option<&ActionTarget>,
        view: &UiComponent,
        cx: &Context<Self>,
    ) -> Option<Form> {
        let owner = Owner {
            source,
            slot,
            revision: (
                self.desktop_plugins.archives.revision,
                self.navigation_revision,
            ),
            connection: self.node.clone()?,
            // Recycled rows must not inherit fields from another tool, file or message.
            // Keep identifiers local even when no enclosing element provides an instance key.
            instance: context.and_then(|target| match target {
                ActionTarget::Outlet { instance: Some(id) }
                | ActionTarget::Tool { call_id: id, .. }
                | ActionTarget::File { path: id, .. }
                | ActionTarget::Editor { path: id }
                | ActionTarget::Markdown { path: id }
                | ActionTarget::Message { row: id, .. }
                | ActionTarget::Turn { row: id, .. }
                | ActionTarget::Session { id }
                | ActionTarget::QueueItem { id }
                | ActionTarget::DraftAttachment { id, .. } => Some(id.clone()),
                ActionTarget::Diff { path, staged, hunk } => {
                    Some(format!("{staged}/{hunk:?}/{path}"))
                }
                _ => None,
            }),
            file_sequence: (slot.file_outlet()
                || matches!(
                    context,
                    Some(
                        ActionTarget::Editor { .. }
                            | ActionTarget::Git
                            | ActionTarget::Diff { .. }
                            | ActionTarget::File { .. }
                            | ActionTarget::Markdown { .. }
                    )
                ))
            .then(|| self.files.plugin_sequence()),
        };
        // Only retain context used for visibility checks. Do not capture selections or attachments.
        let context = context
            .filter(|t| {
                matches!(
                    t,
                    ActionTarget::Outlet { .. }
                        | ActionTarget::Tool { .. }
                        | ActionTarget::Editor { .. }
                        | ActionTarget::Diff { .. }
                        | ActionTarget::File { .. }
                        | ActionTarget::Markdown { .. }
                )
            })
            .cloned();
        if !owner.current(self, context.as_ref()) {
            return None;
        }
        Some(Form {
            owner,
            context,
            shell: cx.weak_entity(),
            view: view.clone(),
            palette: self.palette,
            confirm: self.tr("确认发送给插件", "Confirm and send to plugin"),
            hint: self.tr("请勿输入密码或密钥", "Do not enter passwords or keys"),
            incomplete: self.tr(
                "请先完成输入或选择",
                "Finish typing or selecting a value first",
            ),
        })
    }
}

enum Control {
    Input(Entity<InputState>),
    Select(Entity<SelectState<Vec<String>>>),
    Checkbox(bool),
}

struct Field {
    id: String,
    label: String,
    control: Control,
}

impl Field {
    fn new(field: UiComponent, window: &mut Window, cx: &mut App) -> Self {
        match field {
            UiComponent::Input(input) => {
                let state = cx.new(|cx| {
                    InputState::new(window, cx)
                        .placeholder(input.placeholder.unwrap_or_default())
                        .validate(|value, _| UiComponent::valid_input(value))
                });
                Self {
                    id: input.id,
                    label: input.label,
                    control: Control::Input(state),
                }
            }
            UiComponent::Select(select) => {
                let state = cx.new(|cx| {
                    SelectState::new(
                        select.options,
                        Some(IndexPath::default().row(0)),
                        window,
                        cx,
                    )
                });
                Self {
                    id: select.id,
                    label: select.label,
                    control: Control::Select(state),
                }
            }
            UiComponent::Checkbox(check) => Self {
                id: check.id,
                label: check.label,
                control: Control::Checkbox(false),
            },
            _ => unreachable!("only manifest controls can reach a field"),
        }
    }
}

struct Draft {
    owner: Owner,
    fields: Vec<Field>,
    incomplete: bool,
}

impl Draft {
    fn new(form: &Form, window: &mut Window, cx: &mut App) -> Self {
        let fields = match &form.view {
            UiComponent::Form { fields } => fields
                .iter()
                .map(|f| Field::new(f.into(), window, cx))
                .collect(),
            field => vec![Field::new(field.clone(), window, cx)],
        };
        Self {
            owner: form.owner.clone(),
            fields,
            incomplete: false,
        }
    }

    fn payload(&self, window: &mut Window, cx: &mut App) -> Option<Value> {
        let mut values = Map::new();
        for field in &self.fields {
            let value = match &field.control {
                Control::Input(state) => {
                    if state.update(cx, |input, cx| {
                        input.marked_text_range(window, cx).is_some()
                    }) {
                        return None;
                    }
                    let value = state.read(cx).value();
                    if !UiComponent::valid_input(&value) {
                        return None;
                    }
                    Value::String(value.to_string())
                }
                Control::Select(state) => Value::String(state.read(cx).selected_value()?.clone()),
                Control::Checkbox(checked) => Value::Bool(*checked),
            };
            values.insert(field.id.clone(), value);
        }
        Some(Value::Object(values))
    }
}

impl RenderOnce for Form {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let draft = window.use_state(cx, |window, cx| Draft::new(&self, window, cx));
        if !draft.read(cx).owner.same_mount(&self.owner) {
            draft.update(cx, |state, cx| *state = Draft::new(&self, window, cx));
        }
        let p = self.palette;
        let mut body = div()
            .flex()
            .flex_col()
            .flex_none()
            .min_w_0()
            .gap_1()
            .text_size(px(12.))
            .text_color(p.text);
        for (index, field) in draft.read(cx).fields.iter().enumerate() {
            let label = field.label.clone();
            let row = div()
                .id(("field", index))
                .debug_selector(|| format!("plugin-field/{}", field.id))
                .flex()
                .flex_col()
                .flex_none()
                .min_w_0()
                .gap_1();
            body = body.child(match &field.control {
                Control::Input(state) => row
                    .child(label)
                    .child(Input::new(state).small().tab_index(0)),
                Control::Select(state) => {
                    row.child(label).child(Select::new(state).cleanable(false))
                }
                Control::Checkbox(checked) => {
                    let draft = draft.clone();
                    let owner = self.owner.clone();
                    row.child(
                        Checkbox::new("toggle")
                            .small()
                            .tab_index(0)
                            .label(label)
                            .checked(*checked)
                            .on_click(move |checked, _, cx| {
                                cx.stop_propagation();
                                draft.update(cx, |draft, cx| {
                                    if !draft.owner.same_mount(&owner) {
                                        return;
                                    }
                                    draft.fields[index].control = Control::Checkbox(*checked);
                                    cx.notify();
                                });
                            }),
                    )
                }
            });
        }
        if draft.read(cx).incomplete {
            body = body.child(div().text_color(p.warning).child(self.incomplete));
        }
        if draft
            .read(cx)
            .fields
            .iter()
            .any(|f| matches!(f.control, Control::Input(_)))
        {
            body = body.child(div().text_color(p.muted).child(self.hint));
        }
        body.child(
            div()
                .text_color(p.muted)
                .child(self.owner.source.key.plugin.clone()),
        )
        .child(
            Button::new("confirm")
                .debug_selector(|| "plugin-form-submit".into())
                .small()
                .primary()
                .label(self.confirm)
                .tab_index(0)
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    let _ = self.shell.update(cx, |shell, cx| {
                        if !self.owner.current(shell, self.context.as_ref())
                            || !draft.read(cx).owner.same_mount(&self.owner)
                        {
                            return;
                        }
                        let Some(value) = draft.update(cx, |draft, cx| draft.payload(window, cx))
                        else {
                            draft.update(cx, |draft, cx| {
                                draft.incomplete = true;
                                cx.notify();
                            });
                            return;
                        };
                        draft.update(cx, |draft, cx| {
                            draft.incomplete = false;
                            cx.notify();
                        });
                        shell.submit_plugin_form(
                            self.owner.source.clone(),
                            self.owner.slot,
                            value,
                            self.context.clone(),
                            window,
                            cx,
                        );
                    });
                }),
        )
    }
}

#[cfg(all(test, feature = "ui-tests"))]
mod tests {
    use super::*;
    use crate::shell::{desktop_plugins::Store, workbench::Workbench};
    use serde_json::json;
    use work_plugin_api::UiScope;

    fn fixture(component: Value, grants: &[&str]) -> Store {
        let mut contribution = json!({"type":"ui","slot":"workspace.tasks.items","id":"test","title":"Test","scope":"project","component":component});
        if !matches!(component["kind"].as_str(), Some("tabs" | "segmented")) {
            contribution["action"] = json!({"type":"runAction","target":"panel"});
        }
        Store(serde_json::from_value(json!({"revision":2,"records":[{
            "manifest":{"schemaVersion":2,"id":"form-kit","name":"Test","version":"1.0.0","engines":{"work":"*"},"contributions":[
                {"type":"ui","id":"panel","title":"Tools","slot":"workspace.bottom.panels","scope":"project"}, contribution
            ]},"enabled":true,"sha256":"a".repeat(64),"inspector_grants":grants
        }]})).unwrap())
    }

    #[gpui::test]
    fn switch_pages_locally_without_a_grant(cx: &mut gpui::TestAppContext) {
        let cx = super::super::super::plugin_tabs_fixture(cx, false, false);
        cx.update(|window, cx| {
            let view = Workbench::from_window(window, cx).unwrap().read(cx).active();
            view.update(cx, |shell, cx| {
                shell.desktop_plugins.set_archives(fixture(json!({"kind":"tabs","items":[{"label":"One","body":"A"},{"label":"Two","body":"B"}]}), &[]));
                shell.open_resource_downloads(window, cx);
                shell.show_resource_downloads(window, cx);
            });
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("plugin-page-body-0").is_some());
        let button = cx.debug_bounds("plugin-page-1").unwrap();
        cx.simulate_click(button.center(), Default::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("plugin-page-body-1").is_some());
        assert!(cx.debug_bounds("plugin-form-submit").is_none());
    }

    #[gpui::test]
    fn editing_does_not_send_marked_text_or_transfer_a_draft(cx: &mut gpui::TestAppContext) {
        let root = tempfile::tempdir().unwrap();
        let cx = super::super::super::plugin_tabs_fixture(cx, false, false);
        cx.update(|window, cx| {
            let view = Workbench::from_window(window, cx)
                .unwrap()
                .read(cx)
                .active();
            view.update(cx, |shell, cx| {
                let component = json!({"kind":"form","fields":[
                    {"kind":"input","id":"name","label":"Name"},
                    {"kind":"select","id":"mode","label":"Mode","options":["A","B"]},
                    {"kind":"checkbox","id":"copy","label":"Copy"}
                ]});
                shell.node = Some(Node::share_test_node(root.path()));
                shell
                    .desktop_plugins
                    .set_archives(fixture(component.clone(), &[TAKE_UI_ACTION]));
                let slot = UiSlot::WorkspaceTasksItems;
                let source = Surface {
                    key: super::super::Key {
                        plugin: "form-kit".into(),
                        contribution: "test".into(),
                    },
                    binding: shell.plugin_binding(UiScope::Project).unwrap(),
                };
                let form = shell
                    .plugin_form(
                        source,
                        slot,
                        None,
                        &serde_json::from_value(component.clone()).unwrap(),
                        cx,
                    )
                    .unwrap();
                let draft = Draft::new(&form, window, cx);
                let Control::Input(input) = &draft.fields[0].control else {
                    panic!()
                };
                input.update(cx, |input, cx| {
                    input.replace_and_mark_text_in_range(None, "zhong", None, window, cx)
                });
                assert!(draft.payload(window, cx).is_none());
                input.update(cx, |input, cx| {
                    input.replace_text_in_range(None, "中", window, cx)
                });
                input.update(cx, |input, cx| {
                    input.replace_text_in_range(None, &"界".repeat(256), window, cx)
                });
                let Control::Select(select) = &draft.fields[1].control else {
                    panic!()
                };
                select.update(cx, |select, cx| {
                    select.set_selected_index(Some(IndexPath::default().row(1)), window, cx)
                });
                assert_eq!(
                    draft.payload(window, cx),
                    Some(json!({"name":"中","mode":"B","copy":false}))
                );
                assert!(shell.plugin_ui.document(UiSlot::BottomPanels).is_none());
                assert!(form.owner.current(shell, None));
                shell
                    .desktop_plugins
                    .set_archives(fixture(component.clone(), &[]));
                assert!(!form.owner.current(shell, None));
                shell
                    .desktop_plugins
                    .set_archives(fixture(component, &[TAKE_UI_ACTION]));
                shell.node = Some(Node::column_test_node());
                assert!(!form.owner.current(shell, None));
            });
        });
    }

    #[gpui::test]
    fn checkbox_requires_explicit_confirmation(cx: &mut gpui::TestAppContext) {
        let root = tempfile::tempdir().unwrap();
        let cx = super::super::super::plugin_tabs_fixture(cx, false, false);
        // Activation asynchronously refreshes registrations. Finish it before
        // mounting the isolated plugin, so it cannot replace the test form.
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        let view = cx.update(|window, cx| {
            let view = Workbench::from_window(window, cx)
                .unwrap()
                .read(cx)
                .active();
            view.update(cx, |shell, cx| {
                shell.desktop_plugins.set_archives(fixture(
                    json!({"kind":"checkbox","id":"include","label":"Include"}),
                    &[TAKE_UI_ACTION],
                ));
                shell.open_resource_downloads(window, cx);
                shell.show_resource_downloads(window, cx);
                shell.node = Some(Node::share_test_node(root.path()));
            });
            view
        });
        cx.run_until_parked();
        let toggle = cx.debug_bounds("plugin-field/include").unwrap();
        cx.simulate_click(toggle.center(), Default::default());
        cx.run_until_parked();
        cx.update(|_, cx| {
            assert!(
                view.read(cx)
                    .plugin_ui
                    .document(UiSlot::BottomPanels)
                    .is_none()
            )
        });
        let submit = cx.debug_bounds("plugin-form-submit").unwrap();
        cx.simulate_click(submit.center(), Default::default());
        cx.run_until_parked();
        cx.update(|_, cx| {
            view.update(cx, |shell, cx| {
                let request = shell
                    .plugin_ui
                    .document(UiSlot::BottomPanels)
                    .unwrap()
                    .request
                    .clone();
                assert!(
                    shell
                        .plugin_ui
                        .document(UiSlot::BottomPanels)
                        .unwrap()
                        .invocation
                        .is_some(),
                    "pending gesture lost"
                );
                let action = shell.take_ui_action(&request, cx).unwrap();
                assert_eq!(action["action"], "test");
                assert!(action["context"].to_string().contains(r#""include":true"#));
                assert!(shell.take_ui_action(&request, cx).is_none());
            })
        });
    }
}
