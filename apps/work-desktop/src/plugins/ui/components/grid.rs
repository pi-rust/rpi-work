//! Native rows. Only the mounted GPUI element owns the editor and its overrides.
use super::{CONTENT_HEIGHT, Contribution, Shell, Surface, UiComponent, UiSlot};
use crate::{data::Node, theme::Palette};
use gpui::{
    App, Context, Div, Entity, EntityInputHandler, WeakEntity, Window, div, prelude::*, px,
    uniform_list,
};
use gpui_component::{
    Sizable,
    button::{Button, ButtonVariants},
    input::{Input, InputState},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Range,
    rc::Rc,
    sync::Weak,
};

#[path = "pivot.rs"]
mod pivot;

const INDENT: f32 = 14.;
const ROW_HEIGHT: f32 = 24.;
const FONT_SIZE: f32 = 12.;
const PREVIEW_HEIGHT: f32 = 60.;
type Cell = (usize, usize);

#[derive(PartialEq)]
enum Rows {
    Tree(Vec<(u8, String)>),
    Pivot {
        columns: Vec<String>,
        rows: Vec<Vec<String>>,
    },
    Table {
        columns: Vec<String>,
        rows: Vec<Vec<String>>,
        editable: bool,
    },
}

pub(super) struct Mount {
    source: Surface,
    slot: UiSlot,
    instance: Option<String>,
    title: String,
    revision: (u64, u64),
    sha256: String,
    grants: BTreeSet<String>,
    connection: Option<Node>,
    publisher: Option<Weak<()>>,
    data: Rows,
}

impl Mount {
    pub(super) fn new(
        shell: &Shell,
        source: Surface,
        slot: UiSlot,
        instance: Option<&str>,
        title: &str,
        live: Option<&super::super::presentation::Item>,
        view: &UiComponent,
    ) -> Option<Self> {
        let record = shell
            .desktop_plugins
            .archives
            .records()
            .iter()
            .find(|r| r.enabled && r.manifest.id == source.key.plugin)?;
        let data = match view {
            UiComponent::Tree { items } => {
                Rows::Tree(items.iter().map(|i| (i.depth, i.label.clone())).collect())
            }
            UiComponent::PivotTable { columns, rows } => Rows::Pivot {
                columns: columns.clone(),
                rows: rows.clone(),
            },
            UiComponent::Table { columns, rows } | UiComponent::TablePreview { columns, rows } => {
                Rows::Table {
                    columns: columns.clone(),
                    rows: rows.clone(),
                    editable: matches!(view, UiComponent::TablePreview { .. })
                        && shell
                            .node
                            .as_ref()
                            .is_none_or(|node| node.is_local() || shell.remote_online()),
                }
            }
            _ => return None,
        };
        Some(Self {
            source,
            slot,
            instance: instance.map(str::to_owned),
            title: title.to_owned(),
            revision: (
                shell.desktop_plugins.archives.revision,
                shell.navigation_revision,
            ),
            sha256: record.sha256.clone(),
            grants: record.inspector_grants.clone(),
            connection: shell.node.clone(),
            publisher: live.map(|item| item.publisher.clone()),
            data,
        })
    }

    fn same(&self, next: &Self) -> bool {
        self.source == next.source
            && self.slot == next.slot
            && self.instance == next.instance
            && self.title == next.title
            && self.revision == next.revision
            && self.sha256 == next.sha256
            && self.grants == next.grants
            && self.data == next.data
            && match (&self.connection, &next.connection) {
                (Some(a), Some(b)) => a.same_connection(b),
                (None, None) => true,
                _ => false,
            }
            && match (&self.publisher, &next.publisher) {
                (Some(a), Some(b)) => a.ptr_eq(b),
                (None, None) => true,
                _ => false,
            }
    }

    // Only the two non-contextual preview surfaces can enter the editor. Re-resolve
    // the source even for a queued click delivered before the next render.
    fn current_preview(&self, shell: &Shell) -> bool {
        let Some(entry) = shell.plugin_surface(&self.source, self.slot) else {
            return false;
        };
        let Contribution::Ui {
            title, component, ..
        } = entry.view
        else {
            return false;
        };
        let live = shell.live_item_for(
            &self.source.key,
            &self.source.binding,
            self.instance.as_deref(),
        );
        let Some(view @ UiComponent::TablePreview { .. }) = live
            .and_then(|i| i.component.as_ref())
            .or(component.as_deref())
        else {
            return false;
        };
        live.is_none_or(|item| item.visible)
            && shell.display_condition(entry.view, &self.source.binding, None)
            && Self::new(
                shell,
                self.source.clone(),
                self.slot,
                self.instance.as_deref(),
                title,
                live,
                view,
            )
            .is_some_and(|next| self.same(&next))
    }
}

struct Editor {
    cell: Cell,
    input: Entity<InputState>,
    invalid: bool,
}
struct State {
    mount: Rc<Mount>,
    collapsed: BTreeSet<usize>,
    sort: Option<(usize, bool)>,
    edits: BTreeMap<Cell, String>,
    editor: Option<Editor>,
}
impl State {
    fn new(mount: Rc<Mount>) -> Self {
        Self {
            mount,
            collapsed: BTreeSet::new(),
            sort: None,
            edits: BTreeMap::new(),
            editor: None,
        }
    }
}

#[derive(Clone)]
struct Preview {
    shell: WeakEntity<Shell>,
    state: Entity<State>,
    mount: Rc<Mount>,
}
impl Preview {
    fn current(&self, cx: &App) -> bool {
        Rc::ptr_eq(&self.state.read(cx).mount, &self.mount)
            && self
                .shell
                .upgrade()
                .is_some_and(|s| self.mount.current_preview(s.read(cx)))
    }
    fn start(&self, cell: Cell, window: &mut Window, cx: &mut App) {
        if !self.current(cx) || self.state.read(cx).editor.is_some() {
            return;
        }
        let Rows::Table { rows, .. } = &self.mount.data else {
            return;
        };
        let Some(original) = rows.get(cell.0).and_then(|row| row.get(cell.1)) else {
            return;
        };
        let value = self
            .state
            .read(cx)
            .edits
            .get(&cell)
            .unwrap_or(original)
            .clone();
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(value)
                .validate(|s, _| UiComponent::valid_input(s))
        });
        input.update(cx, |input, cx| input.focus(window, cx));
        self.state.update(cx, |s, cx| {
            s.editor = Some(Editor {
                cell,
                input,
                invalid: false,
            });
            cx.notify();
        });
    }
    fn finish(&self, input: &Entity<InputState>, apply: bool, window: &mut Window, cx: &mut App) {
        if !self.current(cx) {
            return;
        }
        self.state.update(cx, |s, cx| {
            let Some(editor) = s.editor.as_mut().filter(|e| e.input == *input) else {
                return;
            };
            if apply {
                let value = input.read(cx).value();
                if !UiComponent::valid_preview_cell(&value)
                    || input.update(cx, |input, cx| {
                        input.marked_text_range(window, cx).is_some()
                    })
                {
                    editor.invalid = true;
                    cx.notify();
                    return;
                }
                let Rows::Table { rows, .. } = &self.mount.data else {
                    return;
                };
                let (r, c) = editor.cell;
                if rows[r][c].as_str() == value.as_ref() {
                    s.edits.remove(&editor.cell);
                } else {
                    s.edits.insert(editor.cell, value.to_string());
                }
            }
            s.editor = None;
            cx.notify();
        });
    }
}

#[derive(IntoElement)]
pub(super) struct Grid {
    mount: Rc<Mount>,
    shell: WeakEntity<Shell>,
    palette: Palette,
    hint: &'static str,
    invalid: &'static str,
    preview: &'static str,
    cancel: &'static str,
    reset: &'static str,
}
impl Grid {
    pub(super) fn new(shell: &Shell, mount: Mount, cx: &Context<Shell>) -> Self {
        Self {
            mount: Rc::new(mount),
            shell: cx.weak_entity(),
            palette: shell.palette,
            hint: shell.tr(
                "仅本地预览 · 请勿输入密钥",
                "Local preview only · No secrets",
            ),
            invalid: shell.tr(
                "请完成输入，内容不能为空或过长",
                "Finish typing a nonempty, shorter value",
            ),
            preview: shell.tr("预览", "Preview"),
            cancel: shell.tr("取消", "Cancel"),
            reset: shell.tr("全部还原", "Reset all"),
        }
    }
    fn tree(&self, items: &[(u8, String)], state: &Entity<State>, cx: &App) -> Div {
        let mut body = div().flex().flex_col().min_w_0().flex_none();
        let mut hidden = None;
        let p = self.palette;
        for (index, (depth, label)) in items.iter().enumerate() {
            if hidden.is_some_and(|ancestor| *depth > ancestor) {
                continue;
            }
            let branch = items.get(index + 1).is_some_and(|(next, _)| next > depth);
            let closed = state.read(cx).collapsed.contains(&index);
            hidden = closed.then_some(*depth);
            let line = div()
                .id(("tree", index))
                .debug_selector(|| crate::frame_probe::selector(format!("plugin-tree-{index}")))
                .flex()
                .items_center()
                .h(px(ROW_HEIGHT))
                .flex_none()
                .min_w_0()
                .pl(px(INDENT * f32::from(*depth)));
            let line = if branch {
                let state = state.clone();
                let mount = self.mount.clone();
                line.tab_index(0)
                    .cursor_pointer()
                    .hover(move |v| v.bg(p.hover))
                    .focus(move |v| v.bg(p.selected_bg))
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        state.update(cx, |s, cx| {
                            if !Rc::ptr_eq(&s.mount, &mount) {
                                return;
                            }
                            if !s.collapsed.remove(&index) {
                                s.collapsed.insert(index);
                            }
                            cx.notify();
                        });
                    })
            } else {
                line
            };
            body = body.child(
                line.child(div().w(px(INDENT)).flex_none().child(if !branch {
                    ""
                } else if closed {
                    "▸"
                } else {
                    "▾"
                }))
                .child(div().min_w_0().truncate().child(label.clone())),
            );
        }
        body
    }
    fn toolbar(&self, preview: &Preview, columns: &[String], cx: &App) -> Div {
        let p = self.palette;
        let state = preview.state.read(cx);
        let bar = div()
            .flex()
            .flex_col()
            .min_w_0()
            .flex_none()
            .h(px(PREVIEW_HEIGHT))
            .justify_center()
            .gap_1();
        let controls = div().flex().items_center().min_w_0().gap_1();
        let Some(editor) = &state.editor else {
            let preview = preview.clone();
            return bar.child(
                controls
                    .child(
                        div()
                            .text_color(p.muted)
                            .flex_1()
                            .truncate()
                            .child(self.hint),
                    )
                    .when(!state.edits.is_empty(), |row| {
                        row.child(
                            Button::new("reset")
                                .debug_selector(|| {
                                    crate::frame_probe::selector("plugin-grid-reset".into())
                                })
                                .small()
                                .ghost()
                                .label(self.reset)
                                .on_click(move |_, _, cx| {
                                    cx.stop_propagation();
                                    if preview.current(cx) {
                                        preview.state.update(cx, |s, cx| {
                                            if s.editor.is_none() {
                                                s.edits.clear();
                                                cx.notify();
                                            }
                                        });
                                    }
                                }),
                        )
                    }),
            );
        };
        let (r, c) = editor.cell;
        let confirm = |apply, label: &'static str, id: &'static str| {
            let input = editor.input.clone();
            let preview = preview.clone();
            Button::new(id)
                .debug_selector(|| id.into())
                .small()
                .tab_index(0)
                .label(label)
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    preview.finish(&input, apply, window, cx);
                })
        };
        bar.child(if editor.invalid {
            div()
                .debug_selector(|| crate::frame_probe::selector("plugin-grid-invalid".into()))
                .text_color(p.warning)
                .truncate()
                .child(self.invalid)
        } else {
            div().text_color(p.muted).truncate().child(format!(
                "{} · {} / {}",
                self.hint,
                r + 1,
                columns[c]
            ))
        })
        .child(
            controls
                .child(
                    div()
                        .debug_selector(|| crate::frame_probe::selector("plugin-grid-input".into()))
                        .flex_1()
                        .min_w_0()
                        .child(Input::new(&editor.input).small().tab_index(0)),
                )
                .child(confirm(true, self.preview, "plugin-grid-preview").primary())
                .child(confirm(false, self.cancel, "plugin-grid-cancel").ghost()),
        )
    }
    fn table(
        &self,
        columns: &[String],
        count: usize,
        editable: bool,
        state: Entity<State>,
        cx: &App,
    ) -> Div {
        let p = self.palette;
        let preview = Preview {
            mount: self.mount.clone(),
            shell: self.shell.clone(),
            state,
        };
        let available = CONTENT_HEIGHT - ROW_HEIGHT - if editable { PREVIEW_HEIGHT } else { 0. };
        let columns_count = columns.len();
        let height = px((count as f32 * ROW_HEIGHT).min(available));
        let line = || {
            div()
                .flex()
                .items_center()
                .flex_none()
                .w_full()
                .min_w_0()
                .h(px(ROW_HEIGHT))
                .gap_1()
        };
        let mut body = div().flex().flex_none().flex_col().min_w_0().w_full();
        if editable {
            body = body.child(self.toolbar(&preview, columns, cx));
        }
        // A message table sorts only an index vector. Its manifest and the
        // coordinates used by editable previews on other surfaces stay intact.
        let sort = preview.state.read(cx).sort;
        let order = sort.and_then(|(column, descending)| {
            let Rows::Table { rows, .. } = &preview.mount.data else {
                return None;
            };
            let mut indices: Vec<_> = (0..count).collect();
            indices.sort_by(|&a, &b| {
                let ordering = rows[a][column].cmp(&rows[b][column]);
                if descending {
                    ordering.reverse()
                } else {
                    ordering
                }
            });
            Some(indices)
        });
        let header =
            line()
                .bg(p.subtle)
                .children(columns.iter().enumerate().map(|(column, name)| {
                    let label = div().flex_1().min_w_0().truncate();
                    if self.mount.slot != UiSlot::MessageRenderer {
                        return label.child(name.clone()).into_any_element();
                    }
                    let state = preview.state.clone();
                    let mount = preview.mount.clone();
                    let (arrow, next) = match sort {
                        Some((c, false)) if c == column => (" ↑", Some((column, true))),
                        Some((c, true)) if c == column => (" ↓", None),
                        _ => ("", Some((column, false))),
                    };
                    label
                        .id(("sort", column))
                        .debug_selector(|| {
                            crate::frame_probe::selector(format!("message-sort-{column}"))
                        })
                        .tab_index(0)
                        .cursor_pointer()
                        .hover(move |v| v.bg(p.hover))
                        .focus(move |v| v.bg(p.selected_bg))
                        .child(format!("{name}{arrow}"))
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            state.update(cx, |s, cx| {
                                if Rc::ptr_eq(&s.mount, &mount) && s.sort == sort {
                                    s.sort = next;
                                    cx.notify();
                                }
                            });
                        })
                        .into_any_element()
                }));
        body.child(header).child(
            uniform_list(
                "plugin-grid-body",
                count,
                move |range: Range<usize>, _, cx| {
                    let Rows::Table { rows, .. } = &preview.mount.data else {
                        return Vec::new();
                    };
                    let local = preview.state.read(cx);
                    range
                        .map(|r| {
                            let r = order.as_ref().map_or(r, |order| order[r]);
                            line()
                                .debug_selector(|| {
                                    crate::frame_probe::selector(format!("plugin-grid-row-{r}"))
                                })
                                .children(rows[r].iter().enumerate().map(|(c, value)| {
                                    let cell = (r, c);
                                    let edit = local.edits.get(&cell);
                                    let label = div()
                                        .id(("cell", r * columns_count + c))
                                        .debug_selector(|| {
                                            crate::frame_probe::selector(if edit.is_some() {
                                                format!("plugin-grid-edited-{r}-{c}")
                                            } else {
                                                format!("plugin-grid-{r}-{c}")
                                            })
                                        })
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .child(edit.unwrap_or(value).clone())
                                        .when(edit.is_some(), |v| v.text_color(p.focus))
                                        .when(
                                            local.editor.as_ref().is_some_and(|e| e.cell == cell),
                                            |v| v.bg(p.selected_bg),
                                        );
                                    if !editable || local.editor.is_some() {
                                        return label;
                                    }
                                    let preview = preview.clone();
                                    label
                                        .cursor_pointer()
                                        .tab_index(0)
                                        .hover(move |v| v.bg(p.hover))
                                        .focus(move |v| v.bg(p.selected_bg))
                                        .on_click(move |_, window, cx| {
                                            cx.stop_propagation();
                                            preview.start(cell, window, cx);
                                        })
                                }))
                        })
                        .collect()
                },
            )
            .w_full()
            .h(height),
        )
    }
}
impl RenderOnce for Grid {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_state(cx, |_, _| State::new(self.mount.clone()));
        if state.read(cx).mount.same(&self.mount) {
            self.mount = state.read(cx).mount.clone();
        } else {
            state.update(cx, |s, _| *s = State::new(self.mount.clone()));
        }
        match &self.mount.data {
            Rows::Tree(items) => self.tree(items, &state, cx),
            Rows::Pivot { columns, rows } => self.pivot(columns, rows, window, cx),
            Rows::Table {
                columns,
                rows,
                editable,
            } => self.table(columns, rows.len(), *editable, state, cx),
        }
        .text_size(px(FONT_SIZE))
        .text_color(self.palette.text)
    }
}

#[cfg(all(test, feature = "ui-tests"))]
#[path = "grid_tests.rs"]
mod tests;
