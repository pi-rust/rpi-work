//! Sidebar group controls and the device-local membership editor.
use super::{Group, Shell, color, valid_name};
use crate::{
    icons::icon,
    shell::navigation::{Layout, Section, tree_inset, viewport},
};
use gpui::{
    Context, Div, ElementId, Entity, FocusHandle, FontWeight, SharedString, WeakEntity, Window,
    div, prelude::*, px,
};
use gpui_component::{
    input::{Input, InputEvent, InputState},
    menu::PopupMenuItem,
};
use std::{collections::BTreeSet, time::Duration};
use uuid::Uuid;
use work_plugin_api::UiSlot;

const COLORS: [&str; 8] = [
    "#3978DE", "#089B9A", "#44955A", "#D49322", "#E06C32", "#D34F57", "#C25299", "#8962CD",
];
const PROJECT_LIST_HEIGHT: f32 = 216.;
const GROUP_LIST_HEIGHT: f32 = 88.;

pub(in crate::shell::navigation) struct Editor {
    target: WeakEntity<Shell>,
    node: String,
    selected: Option<Uuid>,
    project: Option<String>,
    name: Entity<InputState>,
    color: Entity<InputState>,
    projects: BTreeSet<String>,
    scope: FocusHandle,
    trigger: Option<FocusHandle>,
    error: Option<&'static str>,
}

impl Shell {
    pub(in crate::shell::navigation) fn group_heading(
        &self,
        target: &Entity<Self>,
        id: Uuid,
        group: &Group,
        count: usize,
        depth: usize,
        cx: &Context<Self>,
    ) -> (ElementId, viewport::Item) {
        let key = SharedString::from(format!("project-group-{:?}-{id}", target.entity_id()));
        let palette = self.palette;
        let active = target.entity_id() == cx.entity_id();
        let node = if active {
            self.navigation_node_key()
        } else {
            target.read(cx).navigation_node_key()
        };
        let target = target.downgrade();
        let button = self
            .navigation_control(self.button("project-group-toggle", ""), true)
            .debug_selector(|| "project-group-toggle".into())
            .flex_1()
            .min_w_0()
            .justify_start()
            .pl(tree_inset(depth))
            .gap_1()
            .h(px(30.))
            .child(crate::shell::motion::Disclosure {
                open: !group.collapsed,
                duration: self.motion.fast,
                color: palette.muted,
            })
            .child(icon("layers", 15., color(&group.color).unwrap_or(palette.muted)).flex_none())
            .child(
                self.text(group.name.clone(), 13., palette.text)
                    .font_weight(FontWeight::SEMIBOLD)
                    .flex_1()
                    .min_w_0()
                    .truncate(),
            )
            .child(self.text(count.to_string(), 11., palette.muted).flex_none())
            .on_click(cx.listener(move |shell, _, _, cx| {
                let Some(group) = shell
                    .preferences
                    .navigation
                    .groups
                    .get_mut(&node)
                    .and_then(|groups| groups.get_mut(&id))
                else {
                    return;
                };
                group.collapsed = !group.collapsed;
                shell.navigation.clear_project_preview();
                shell.save_device_preferences();
                if shell.device_preferences_save_failed() {
                    if let Some(group) = shell
                        .preferences
                        .navigation
                        .groups
                        .get_mut(&node)
                        .and_then(|groups| groups.get_mut(&id))
                    {
                        group.collapsed = !group.collapsed;
                    }
                    shell.show_workbench_notice(
                        shell.tr("无法保存分组状态。", "Could not save group state."),
                        Duration::from_secs(3),
                        cx,
                    );
                }
                cx.notify();
            }));
        let label = self.tr("编辑项目分组", "Edit Project Group");
        let row = div()
            .flex()
            .items_center()
            .child(self.navigation_tooltip(button, group.name.clone()));
        // The sidebar can contain another node's groups with identical UUIDs.
        let row = if active {
            row.children(self.project_group_outlet(UiSlot::ProjectGroupDecorations, id, cx))
        } else {
            row
        };
        if active
            && self
                .project_group_outlet(UiSlot::ProjectGroupMenu, id, cx)
                .is_some()
        {
            let owner = cx.weak_entity();
            let menu = self.sidebar_row_menu(
                row,
                SharedString::from(format!("group-actions-{id}")),
                label,
                move |menu, _, _| {
                    let edit = owner.clone();
                    let owner = owner.clone();
                    menu.item(PopupMenuItem::new(label).on_click(move |_, window, cx| {
                        let _ = edit.update(cx, |shell, cx| {
                            shell.edit_project_group(&cx.entity(), Some(id), None, window, cx)
                        });
                    }))
                    .item(PopupMenuItem::element(move |_, cx| {
                        // Popup menus are independent views. Recheck membership on redraw.
                        div().children(
                            owner
                                .update(cx, |shell, cx| {
                                    shell.project_group_outlet(UiSlot::ProjectGroupMenu, id, cx)
                                })
                                .ok()
                                .flatten(),
                        )
                    }))
                },
            );
            return (key.into(), menu.into_any_element().into());
        }
        let edit = self
            .navigation_tooltip(
                self.navigation_control(
                    self.icon_button("edit-project-group", "ellipsis", 24.),
                    true,
                )
                .debug_selector(|| "edit-project-group".into()),
                label,
            )
            .on_click(cx.listener(move |shell, _, window, cx| {
                if let Some(view) = target.upgrade() {
                    shell.edit_project_group(&view, Some(id), None, window, cx);
                }
            }));
        let row = row.child(edit);
        (key.into(), row.into_any_element().into())
    }

    fn project_group_outlet(
        &self,
        slot: UiSlot,
        id: Uuid,
        cx: &Context<Self>,
    ) -> Option<gpui::AnyElement> {
        if !self.has_plugin_slot(slot)
            || !self.navigation_keyboard_enabled()
            || !self.local_session_plugins_available()
            || self.local_node_unavailable()
            || !self
                .preferences
                .navigation
                .groups
                .get(&self.navigation_node_key())?
                .contains_key(&id)
        {
            return None;
        }
        self.plugin_outlet(slot, Some(&id.to_string()), cx)
    }

    pub(in crate::shell::navigation) fn edit_project_group(
        &mut self,
        target: &Entity<Self>,
        selected: Option<Uuid>,
        project: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let node = if target.entity_id() == cx.entity_id() {
            self.navigation_node_key()
        } else {
            target.read(cx).navigation_node_key()
        };
        self.navigation.clear_project_preview();
        let group = selected.and_then(|id| self.preferences.navigation.groups.get(&node)?.get(&id));
        if selected.is_some() && group.is_none() {
            return;
        }
        let mut projects = group.map(|g| g.projects.clone()).unwrap_or_default();
        projects.extend(project.iter().cloned());
        let placeholder = self.tr("分组名称", "Group name");
        let name = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(placeholder)
                .default_value(group.map(|g| g.name.clone()).unwrap_or_default())
        });
        let color = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(group.map_or_else(|| COLORS[0].to_owned(), |g| g.color.clone()))
        });
        let trigger = self
            .navigation
            .group_editor
            .as_ref()
            .and_then(|editor| editor.trigger.clone())
            .or_else(|| window.focused(cx));
        for input in [&name, &color] {
            cx.subscribe_in(input, window, |shell, _, event, window, cx| match event {
                InputEvent::PressEnter { secondary: false } => {
                    shell.save_project_group(false, window, cx)
                }
                InputEvent::Change => {
                    if let Some(editor) = &mut shell.navigation.group_editor {
                        editor.error = None;
                    }
                    cx.notify();
                }
                _ => {}
            })
            .detach();
        }
        name.update(cx, |input, cx| input.focus(window, cx));
        self.navigation.group_editor = Some(Editor {
            target: target.downgrade(),
            node,
            selected,
            project,
            name,
            color,
            projects,
            scope: cx.focus_handle(),
            trigger,
            error: None,
        });
        cx.notify();
    }

    pub(in crate::shell) fn close_project_group(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(editor) = self.navigation.group_editor.take() else {
            return false;
        };
        editor
            .trigger
            .unwrap_or_else(|| self.navigation.first.clone())
            .focus(window);
        cx.notify();
        true
    }

    fn save_project_group(&mut self, remove: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.navigation.group_editor.as_ref() else {
            return;
        };
        let node = editor.node.clone();
        let selected = editor.selected;
        let groups = self.preferences.navigation.groups.get(&node);
        let name = editor.name.read(cx).value().trim().to_owned();
        let hex = editor.color.read(cx).value().trim().to_owned();
        let current = editor.target.upgrade().is_some_and(|view| {
            let target = if view.entity_id() == cx.entity_id() {
                &*self
            } else {
                view.read(cx)
            };
            target.navigation_node_key() == node
        });
        let error = if !current
            || selected.is_some_and(|id| !groups.is_some_and(|g| g.contains_key(&id)))
        {
            Some(self.tr(
                "节点或分组已更改，请重新打开。",
                "The node or group changed. Reopen the editor.",
            ))
        } else if remove {
            None
        } else if !valid_name(&name) {
            Some(self.tr(
                "请输入 1–40 个字符的分组名称。",
                "Enter a group name of 1–40 characters.",
            ))
        } else if groups.is_some_and(|groups| {
            groups.iter().any(|(id, g)| {
                Some(*id) != selected && g.name.to_lowercase() == name.to_lowercase()
            })
        }) {
            Some(self.tr(
                "该节点已有同名分组。",
                "This node already has a group with that name.",
            ))
        } else if color(&hex).is_none() {
            Some(self.tr(
                "请输入 #RRGGBB 格式的颜色。",
                "Enter a color in #RRGGBB format.",
            ))
        } else if editor.projects.is_empty() {
            Some(self.tr("请至少选择一个项目。", "Select at least one project."))
        } else {
            None
        };
        if let Some(error) = error {
            self.navigation.group_editor.as_mut().unwrap().error = Some(error);
            cx.notify();
            return;
        }
        let navigation = &mut self.preferences.navigation;
        let previous = navigation.groups.clone();
        let layout = navigation.layout;
        let id = selected.unwrap_or_else(Uuid::new_v4);
        let next = (!remove).then(|| Group {
            name,
            color: hex,
            projects: editor.projects.clone(),
            collapsed: false,
        });
        navigation.replace_group(&node, id, next);
        let reveal = !remove
            && navigation
                .collapsed_sections
                .remove(Section::Projects.key());
        let expand = !remove && navigation.collapsed_nodes.remove(&node);
        if !remove && layout == Layout::Merged {
            navigation.layout = Layout::Nodes;
        }
        self.save_device_preferences();
        if self.device_preferences_save_failed() {
            let navigation = &mut self.preferences.navigation;
            navigation.groups = previous;
            navigation.layout = layout;
            if reveal {
                navigation
                    .collapsed_sections
                    .insert(Section::Projects.key().into());
            }
            if expand {
                navigation.collapsed_nodes.insert(node);
            }
            self.navigation.group_editor.as_mut().unwrap().error = Some(self.tr(
                "无法保存分组，请检查本机设置。",
                "Could not save the group. Check device settings.",
            ));
            cx.notify();
        } else {
            self.close_project_group(window, cx);
        }
    }

    pub(in crate::shell) fn project_group_dialog(&self, cx: &Context<Self>) -> Option<Div> {
        let editor = self.navigation.group_editor.as_ref()?;
        let target = editor.target.upgrade();
        let owner = target.as_ref().map(|view| {
            if view.entity_id() == cx.entity_id() {
                self
            } else {
                view.read(cx)
            }
        });
        let groups = self.preferences.navigation.groups.get(&editor.node);
        let palette = self.palette;
        let mut body = div().flex().flex_col().gap_2().min_h_0();
        if let Some(groups) = groups.filter(|_| editor.project.is_some()) {
            let mut choices = groups.iter().collect::<Vec<_>>();
            choices.sort_by_key(|(_, group)| &group.name);
            let choices = std::iter::once((None, self.tr("新建分组", "New group").to_owned()))
                .chain(
                    choices
                        .into_iter()
                        .map(|(id, group)| (Some(*id), group.name.clone())),
                );
            let list = div()
                .id("group-choices")
                .max_h(px(GROUP_LIST_HEIGHT))
                .overflow_y_scroll()
                .flex()
                .flex_wrap()
                .gap_1()
                .children(choices.enumerate().map(|(index, (id, label))| {
                    let selected = editor.selected == id;
                    self.button(("group-choice", index), "")
                        .tab_index(0)
                        .max_w_full()
                        .gap_1()
                        .when(selected, |b| {
                            b.bg(palette.hover).child(icon("check", 13., palette.text))
                        })
                        .child(self.text(label, 12., palette.text).truncate())
                        .on_click(cx.listener(move |shell, _, window, cx| {
                            let Some(editor) = &shell.navigation.group_editor else {
                                return;
                            };
                            if !selected && let Some(view) = editor.target.upgrade() {
                                shell.edit_project_group(
                                    &view,
                                    id,
                                    editor.project.clone(),
                                    window,
                                    cx,
                                );
                            }
                        }))
                }));
            body = body.child(list);
        }
        let chosen = editor.color.read(cx).value();
        let input = editor.color.clone();
        body = body
            .child(self.text(self.tr("分组名称", "Group name"), 12., palette.muted))
            .child(Input::new(&editor.name))
            .child(self.text(self.tr("分组颜色", "Group color"), 12., palette.muted))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_1()
                    .children(COLORS.iter().enumerate().map(|(index, &hex)| {
                        let input = input.clone();
                        let selected = chosen.eq_ignore_ascii_case(hex);
                        self.navigation_tooltip(
                            self.button(("group-color", index), "")
                                .tab_index(0)
                                .size(px(30.))
                                .px_0()
                                .debug_selector(move || format!("group-color-{index}"))
                                .child(
                                    div()
                                        .size(px(22.))
                                        .rounded_full()
                                        .bg(color(hex).unwrap())
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .when(selected, |dot| {
                                            dot.child(icon("check", 15., gpui::white()))
                                        }),
                                ),
                            hex,
                        )
                        .on_click(cx.listener(move |_, _, window, cx| {
                            input.update(cx, |input, cx| input.set_value(hex, window, cx));
                        }))
                    }))
                    .child(div().w(px(104.)).child(Input::new(&editor.color))),
            )
            .child(self.text(
                self.tr(
                    "选择项目 · 勾选其他组的项目会将其移入此组",
                    "Projects · Selecting a project moves it from its current group",
                ),
                12.,
                palette.muted,
            ));
        let projects = owner
            .into_iter()
            .flat_map(|owner| owner.snapshot.registered_projects())
            .filter(|(_, p)| !self.preferences.navigation.archived(&editor.node, &p.id));
        let list = div()
            .id("group-members")
            .max_h(px(PROJECT_LIST_HEIGHT))
            .overflow_y_scroll()
            .border_1()
            .border_color(palette.line)
            .rounded(px(8.))
            .p_1()
            .children(projects.map(|(index, project)| {
                let id = project.id.clone();
                let selected = editor.projects.contains(&id);
                let previous = groups.and_then(|gs| {
                    gs.iter()
                        .find(|(_, group)| group.projects.contains(&id))
                        .map(|(_, g)| g)
                });
                self.navigation_tooltip(
                    self.button(("group-project", index), "")
                        .tab_index(0)
                        .w_full()
                        .justify_start()
                        .gap_2()
                        .debug_selector(move || format!("group-project-{index}"))
                        .child(
                            div()
                                .flex_none()
                                .size(px(15.))
                                .rounded(px(4.))
                                .border_1()
                                .border_color(palette.muted)
                                .when(selected, |b| {
                                    b.bg(palette.text).child(icon("check", 13., palette.bg))
                                }),
                        )
                        .child(
                            self.text(project.name.clone(), 13., palette.text)
                                .flex_1()
                                .min_w_0()
                                .truncate(),
                        )
                        .when_some(previous, |button, g| {
                            button.child(
                                self.text(g.name.clone(), 11., palette.muted)
                                    .max_w(px(110.))
                                    .truncate(),
                            )
                        }),
                    format!("{} · {}", project.name, project.path),
                )
                .on_click(cx.listener(move |shell, _, _, cx| {
                    if let Some(editor) = &mut shell.navigation.group_editor {
                        super::super::toggle(&mut editor.projects, &id);
                        editor.error = None;
                        cx.notify();
                    }
                }))
            }));
        body = body
            .child(list)
            .when_some(editor.error, |body, error| {
                body.child(self.text(error, 12., palette.danger))
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .flex_wrap()
                    .when(editor.selected.is_some(), |row| {
                        row.child(
                            self.dialog_button(
                                "dissolve-group",
                                self.tr("解散分组", "Dissolve group"),
                                true,
                                false,
                            )
                            .debug_selector(|| "dissolve-group".into())
                            .tab_index(0)
                            .text_color(palette.danger)
                            .on_click(cx.listener(
                                |shell, _, window, cx| shell.save_project_group(true, window, cx),
                            )),
                        )
                    })
                    .child(div().flex_1())
                    .child(
                        self.dialog_button("cancel-group", self.tr("取消", "Cancel"), true, false)
                            .tab_index(0)
                            .on_click(cx.listener(|shell, _, window, cx| {
                                shell.close_project_group(window, cx);
                            })),
                    )
                    .child(
                        self.dialog_button("save-group", self.tr("保存", "Save"), true, true)
                            .tab_index(0)
                            .debug_selector(|| "save-group".into())
                            .on_click(cx.listener(|shell, _, window, cx| {
                                shell.save_project_group(false, window, cx)
                            })),
                    ),
            );
        Some(self.add_dialog(
            "project-group-dialog",
            self.tr("项目分组", "Project Group"),
            &editor.scope,
            body,
        ))
    }
}

#[cfg(all(test, feature = "ui-tests"))]
#[gpui::test]
fn project_group_sidebar_edits_persist_and_collapse_without_hiding_recent(
    cx: &mut gpui::TestAppContext,
) {
    use gpui::{AppContext, px, size};
    use serde_json::json;
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("settings.json");
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::updates::Updates::initialize(vec![], cx);
    });
    let (_, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| {
            let mut shell = Shell::new(
                crate::data::Snapshot::fixture(),
                None,
                window.appearance(),
                cx,
            );
            shell.use_test_settings(path.clone());
            shell
        });
        crate::prepare_node_view(&view, window, cx, false);
        crate::Workbench::root(view, window, cx)
    });
    cx.simulate_resize(size(px(1320.), px(920.)));
    cx.run_until_parked();
    let click = |cx: &mut gpui::VisualTestContext, id: &'static str| {
        let bounds = cx.debug_bounds(id).expect(id);
        cx.simulate_click(bounds.center(), Default::default());
        cx.run_until_parked();
    };
    let actions = cx.debug_bounds("project-actions-0").unwrap();
    let menu = gpui::point(actions.right() - px(12.), actions.center().y);
    cx.simulate_mouse_move(menu, None, Default::default());
    cx.simulate_click(menu, Default::default());
    cx.run_until_parked();
    click(cx, "project-group-action");
    cx.simulate_input("Studio");
    cx.run_until_parked();
    click(cx, "group-project-1");
    click(cx, "group-color-3");
    click(cx, "save-group");
    let saved = || {
        serde_json::from_slice::<serde_json::Value>(&std::fs::read(&path).unwrap()).unwrap()["navigation"].clone()
    };
    // Cached GPUI debug bounds can outlive a row. Check actual mounted focus
    // targets so a folded project cannot still receive keyboard input.
    let mounted = |cx: &mut gpui::VisualTestContext| {
        cx.update(|window, cx| {
            let view = crate::Workbench::from_window(window, cx)
                .unwrap()
                .read(cx)
                .active();
            view.read(cx)
                .navigation
                .mounted
                .iter()
                .map(|(key, _)| key.clone())
                .collect::<Vec<_>>()
        })
    };
    let settings = saved();
    let groups = settings["projectGroups"]["fixture"]
        .as_object()
        .expect("saved group");
    assert_eq!(groups.len(), 1);
    let (id, group) = groups.iter().next().unwrap();
    assert_eq!(group["name"], "Studio");
    assert_eq!(group["color"], "#D49322");
    assert_eq!(group["projects"], json!(["pi-rust", "rpi-work"]));
    assert!(cx.debug_bounds("project-controls-1").is_some());
    click(cx, "project-group-toggle");
    assert_eq!(saved()["projectGroups"]["fixture"][id]["collapsed"], true);
    let rows = mounted(cx);
    for i in [0usize, 1] {
        assert!(!rows.contains(&ElementId::from(("project-row", i))));
    }
    assert!(!rows.contains(&ElementId::from(("project-session-row", 0usize))));
    assert!(rows.contains(&ElementId::from(("session-row", 0usize))));
    click(cx, "edit-project-group");
    cx.simulate_keystrokes("secondary-a");
    cx.simulate_input("Design");
    cx.run_until_parked();
    click(cx, "group-project-1");
    click(cx, "save-group");
    let edited = saved();
    assert_eq!(edited["projectGroups"]["fixture"][id]["name"], "Design");
    assert_eq!(
        edited["projectGroups"]["fixture"][id]["projects"],
        json!(["rpi-work"])
    );
    click(cx, "edit-project-group");
    click(cx, "dissolve-group");
    assert!(saved().get("projectGroups").is_none());
    let rows = mounted(cx);
    for i in [0usize, 1] {
        assert!(rows.contains(&ElementId::from(("project-row", i))));
    }
}
