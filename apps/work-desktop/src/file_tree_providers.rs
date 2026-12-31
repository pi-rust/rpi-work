//! The filter is local to the displayed tree. Only loaded rows participate,
//! so filtering never triggers a directory read or sends a query to a provider.
use super::{Shell, Tree, UiSlot, operations::Scope, plugin_relative_path};
use gpui::{AnyElement, Context, Div, Entity, Focusable, Subscription, div, prelude::*};
use gpui_component::{
    Sizable,
    input::{Escape, Input, InputEvent, InputState},
};

pub(super) struct Filter {
    input: Entity<InputState>,
    query: String,
    visible: std::cell::Cell<bool>,
    _changes: Subscription,
}

// A type preset matches only a filename suffix, never a parent directory.
// Other expressions are literal relative path fragments, not regular expressions.
fn matches_filter(path: &str, query: &str) -> bool {
    if let Some(suffix) = query.strip_prefix('*').filter(|s| s.starts_with('.')) {
        return path
            .rsplit('/')
            .next()
            .is_some_and(|name| name.to_lowercase().ends_with(suffix));
    }
    path.to_lowercase().contains(query)
}

impl Tree {
    pub(super) fn loaded_directory(&self, directory: &str) -> bool {
        if directory.is_empty() {
            return true;
        }
        if !plugin_relative_path(directory) {
            return false;
        }
        let mut path = directory;
        while !path.is_empty() {
            let (parent, name) = path.rsplit_once('/').unwrap_or(("", path));
            if !self
                .directories
                .get(parent)
                .and_then(|dir| dir.listing.as_ref())
                .is_some_and(|listing| {
                    listing.path == parent
                        && listing.entries.iter().any(|entry| {
                            entry.kind == "directory" && entry.path == path && entry.name == name
                        })
                })
            {
                return false;
            }
            path = parent;
        }
        true
    }
}

impl Shell {
    pub(super) fn tree_filter_matches(&self, path: &str) -> bool {
        let Some(filter) = &self.files.tree.filter else {
            return true;
        };
        !filter.visible.get()
            || filter.query.is_empty()
            || !self.has_plugin_slot(UiSlot::FileTreeFilters)
            || matches_filter(path, &filter.query)
    }

    pub(super) fn tree_filter_bar(&self, cx: &Context<Self>) -> Option<Div> {
        if !self.has_plugin_slot(UiSlot::FileTreeFilters) {
            return None;
        }
        let active = self.displayed_plugin_file();
        let outlet = self.project_outlet(UiSlot::FileTreeFilters, active, cx);
        if let Some(filter) = &self.files.tree.filter {
            filter.visible.set(outlet.is_some());
        }
        let outlet = outlet?;
        let scope = self.tree_scope()?;
        let filter = &self.files.tree.filter;
        let preset = active
            .and_then(|path| std::path::Path::new(path).extension()?.to_str())
            .filter(|ext| !ext.is_empty() && ext.chars().all(char::is_alphanumeric))
            .map(|ext| format!("*.{}", ext.to_lowercase()))
            .unwrap_or_default();
        let label = if filter.is_some() {
            self.tr("清除筛选", "Clear filter").to_owned()
        } else {
            format!("{} {preset}", self.tr("筛选文件路径", "Filter file paths"))
        };
        let sequence = self.files.plugin_sequence();
        let toggle = self
            .project_toolbar_button(
                "tree-filter-toggle",
                if filter.is_some() { "x" } else { "search" },
                &label,
                true,
            )
            .debug_selector(|| "tree-filter-toggle".into())
            .on_click(cx.listener(move |shell, _, window, cx| {
                if shell.files.plugin_sequence() != sequence
                    || shell.tree_scope().as_ref() != Some(&scope)
                    || !shell.project_keyboard_enabled()
                    || shell
                        .project_outlet(UiSlot::FileTreeFilters, shell.displayed_plugin_file(), cx)
                        .is_none()
                {
                    return;
                }
                if shell.files.tree.filter.take().is_none() {
                    let input = cx.new(|cx| {
                        InputState::new(window, cx)
                            .placeholder(shell.tr("筛选文件路径", "Filter file paths"))
                            .default_value(preset.clone())
                    });
                    let changes = cx.subscribe(&input, |shell, input, event, cx| {
                        if matches!(event, InputEvent::Change)
                            && let Some(filter) = shell
                                .files
                                .tree
                                .filter
                                .as_mut()
                                .filter(|filter| filter.input == input)
                        {
                            filter.query = input.read(cx).value().trim().to_lowercase();
                            cx.notify();
                        }
                    });
                    input.focus_handle(cx).focus(window);
                    shell.files.tree.filter = Some(Filter {
                        input,
                        query: preset.clone(),
                        visible: true.into(),
                        _changes: changes,
                    });
                }
                cx.notify();
            }));
        Some(
            div()
                .flex()
                .flex_col()
                .min_w_0()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .min_w_0()
                        .child(toggle)
                        .child(outlet),
                )
                .when_some(filter.as_ref(), |bar, filter| {
                    bar.child(
                        div()
                            .on_action(cx.listener(|shell, _: &Escape, window, cx| {
                                shell.files.tree.filter = None;
                                shell.layout.inspector_focus.focus(window);
                                cx.stop_propagation();
                                cx.notify();
                            }))
                            .child(Input::new(&filter.input).cleanable(true).small()),
                    )
                }),
        )
    }

    pub(super) fn offer_tree_drop(
        &mut self,
        scope: &Scope,
        nonempty: bool,
        cx: &mut Context<Self>,
    ) {
        if nonempty
            && self.project_keyboard_enabled()
            && self.tree_scope().as_ref() == Some(scope)
            && self
                .project_outlet(UiSlot::FileTreeDropActions, None, cx)
                .is_some()
        {
            self.files.tree.show_drop_actions = true;
            self.files.tree.scroll.set_offset(Default::default());
            cx.notify();
        }
    }

    pub(super) fn tree_drop_bar(&self, actions: AnyElement, cx: &Context<Self>) -> Div {
        div().flex().min_w_0().items_center().child(actions).child(
            self.project_toolbar_button(
                "tree-drop-dismiss",
                "x",
                self.tr("关闭拖放操作", "Dismiss drop actions"),
                true,
            )
            .on_click(cx.listener(|shell, _, _, cx| {
                shell.files.tree.show_drop_actions = false;
                cx.notify();
            })),
        )
    }
}

#[test]
fn type_presets_match_filenames_and_path_fragments_are_literal() {
    assert!(matches_filter("src/MAIN.RS", "*.rs"));
    assert!(!matches_filter("foo.rs/data.txt", "*.rs"));
    assert!(!matches_filter("foo.rs.bak", "*.rs"));
    assert!(matches_filter("目录/[A].rs", "目录/[a]"));
    assert!(matches_filter("目录/[A].rs", ""));
}
