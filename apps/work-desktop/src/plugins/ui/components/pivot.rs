//! Count by one column, then select a group to inspect its source rows.
use super::{Grid, Mount, ROW_HEIGHT};
use gpui::{App, Div, Window, div, prelude::*, px, relative};
use std::{collections::BTreeMap, rc::Rc};

// Reserve one row each for grouping and pagination inside CONTENT_HEIGHT.
const PAGE: usize = 4;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct View {
    axis: usize,
    page: usize,
    group: Option<usize>,
}
struct State {
    mount: Rc<Mount>,
    view: View,
}

fn groups(rows: &[Vec<String>], axis: usize) -> Vec<(&str, Vec<usize>)> {
    let mut counts = BTreeMap::<&str, Vec<_>>::new();
    for (index, row) in rows.iter().enumerate() {
        counts.entry(&row[axis]).or_default().push(index);
    }
    counts.into_iter().collect()
}
impl Grid {
    pub(super) fn pivot(
        &self,
        columns: &[String],
        rows: &[Vec<String>],
        window: &mut Window,
        cx: &mut App,
    ) -> Div {
        let fresh = || State {
            mount: self.mount.clone(),
            view: View::default(),
        };
        let state = window.use_state(cx, |_, _| fresh());
        if !Rc::ptr_eq(&state.read(cx).mount, &self.mount) {
            state.update(cx, |s, _| *s = fresh());
        }
        let view = state.read(cx).view;
        let Some(shell) = self.shell.upgrade() else {
            return div();
        };
        let shell = shell.read(cx);
        let p = self.palette;
        let line = || {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap_1()
                .min_w_0()
                .w_full()
                .h(px(ROW_HEIGHT))
        };
        let control = |id: String, text: String, next: View| {
            let state = state.clone();
            let mount = self.mount.clone();
            div()
                .id(gpui::SharedString::from(id.clone()))
                .debug_selector(move || crate::frame_probe::selector(id.clone()))
                .min_w_0()
                .truncate()
                .px_1()
                .tab_index(0)
                .cursor_pointer()
                .hover(move |style| style.bg(p.hover))
                .focus(move |style| style.bg(p.selected_bg))
                .child(text)
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    state.update(cx, |s, cx| {
                        if Rc::ptr_eq(&s.mount, &mount) && s.view == view {
                            s.view = next;
                            cx.notify();
                        }
                    });
                })
        };
        let sets = groups(rows, view.axis);
        let mut body = div().flex().flex_none().flex_col().w_full().min_w_0();
        let pages;
        if let Some(index) = view.group {
            let (value, indices) = &sets[index];
            pages = indices.len().div_ceil(PAGE);
            body = body.child(
                line()
                    .bg(p.subtle)
                    .child(control(
                        "pivot-back".into(),
                        shell.tr("返回分组", "Groups").into(),
                        View {
                            group: None,
                            page: index / PAGE,
                            ..view
                        },
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(format!("{} · {value}", columns[view.axis])),
                    ),
            );
            for &i in indices.iter().skip(view.page * PAGE).take(PAGE) {
                body = body.child(
                    line()
                        .debug_selector(|| crate::frame_probe::selector(format!("pivot-row-{i}")))
                        .children(
                            columns
                                .iter()
                                .zip(&rows[i])
                                .enumerate()
                                .filter(|(axis, _)| *axis != view.axis)
                                .map(|(_, (name, value))| {
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .child(format!("{name} · {value}"))
                                }),
                        ),
                );
            }
        } else {
            pages = sets.len().div_ceil(PAGE);
            body = body.child(
                line()
                    .bg(p.subtle)
                    .child(
                        control(
                            "pivot-axis".into(),
                            format!(
                                "{} · {} ↻",
                                shell.tr("分组", "Group by"),
                                columns[view.axis]
                            ),
                            View {
                                axis: (view.axis + 1) % columns.len(),
                                ..Default::default()
                            },
                        )
                        .flex_1(),
                    )
                    .child(shell.tr("计数", "Count")),
            );
            for (index, (value, indices)) in
                sets.iter().enumerate().skip(view.page * PAGE).take(PAGE)
            {
                let count = indices.len();
                body = body.child(
                    line()
                        .child(
                            control(
                                format!("pivot-group-{index}"),
                                value.to_string(),
                                View {
                                    group: Some(index),
                                    page: 0,
                                    ..view
                                },
                            )
                            .flex_1(),
                        )
                        .child(
                            div().flex_1().min_w_0().bg(p.line).child(
                                div()
                                    .h(px(super::super::TRACK_HEIGHT))
                                    .bg(p.focus)
                                    .w(relative(count as f32 / rows.len() as f32)),
                            ),
                        )
                        .child(
                            div()
                                .debug_selector(|| {
                                    crate::frame_probe::selector(format!(
                                        "pivot-count-{index}-{count}"
                                    ))
                                })
                                .child(count.to_string()),
                        ),
                );
            }
        }
        if pages > 1 {
            body = body.child(
                line()
                    .justify_between()
                    .when(view.page > 0, |l| {
                        l.child(control(
                            "pivot-prev".into(),
                            shell.tr("上一页", "Previous").into(),
                            View {
                                page: view.page - 1,
                                ..view
                            },
                        ))
                    })
                    .child(format!("{} / {pages}", view.page + 1))
                    .when(view.page + 1 < pages, |l| {
                        l.child(control(
                            "pivot-next".into(),
                            shell.tr("下一页", "Next").into(),
                            View {
                                page: view.page + 1,
                                ..view
                            },
                        ))
                    }),
            );
        }
        body
    }
}

#[test]
fn group_keys_are_exact_sorted_and_members_keep_source_order() {
    let rows = [["甲", "x"], ["乙", "x"], ["甲", "X"]].map(|row| row.map(String::from).to_vec());
    assert_eq!(groups(&rows, 0), [("乙", vec![1]), ("甲", vec![0, 2])]);
    assert_eq!(groups(&rows, 1), [("X", vec![2]), ("x", vec![0, 1])]);
}
