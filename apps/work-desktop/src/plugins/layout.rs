//! Device layout controls shared by plugin management and installed plugin cards.
#[path = "layout/presets.rs"]
mod presets;
pub(super) use presets::Layouts;

use super::{HOST_VERSION, Shell};
use gpui::{Context, CursorStyle, Div, Render, SharedString, Window, div, prelude::*, px};
use work_host::plugins::Preferences;
use work_plugin_api::{Contribution, Manifest, UiSlot};

#[derive(Clone, Debug, PartialEq, Eq)]
struct Entry {
    plugin: String,
    id: String,
    slot: UiSlot,
    pinned: bool,
    global: bool,
    order: i32,
    registration: u64,
    preferences: u64,
}

impl Entry {
    fn same_group(&self, other: &Self) -> bool {
        self.registration == other.registration
            && self.preferences == other.preferences
            && self.global == other.global
            && self.slot == other.slot
            && self.slot != UiSlot::NestedComponents
            && self.pinned == other.pinned
            && (self.plugin == other.plugin
                || self.global
                    && !matches!(
                        self.slot,
                        UiSlot::PluginDetailActions
                            | UiSlot::PluginDetailSections
                            | UiSlot::WorkspaceTasksActions
                            | UiSlot::WorkspaceTasksItems
                    ))
    }
}

impl Render for Entry {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .cursor(CursorStyle::ClosedHand)
            .child(format!("{} / {}", self.plugin, self.id))
    }
}

// Use the target's position in the pre-drag list in both directions. Retain
// existing order values where possible, reserving room even at i32::MAX.
fn reorder(mut entries: Vec<Entry>, source: &Entry, target: &Entry) -> Vec<(String, String, i32)> {
    if source == target || !source.same_group(target) {
        return Vec::new();
    }
    entries.retain(|entry| source.same_group(entry));
    let (Some(from), Some(to)) = (
        entries.iter().position(|item| item == source),
        entries.iter().position(|item| item == target),
    ) else {
        return Vec::new();
    };
    let Ok(count) = i32::try_from(entries.len()) else {
        return Vec::new();
    };
    let moved = entries.remove(from);
    entries.insert(to, moved);
    let moved_order = if from > to {
        target.order.saturating_sub(1)
    } else {
        target.order.saturating_add(1)
    };
    let mut next = i32::MIN;
    let mut changes = Vec::new();
    for (i, entry) in (0..count).zip(entries) {
        let order = if &entry == source {
            moved_order
        } else {
            entry.order
        };
        let order = order.clamp(next, i32::MAX - (count - i - 1));
        next = order.saturating_add(1);
        if order != entry.order {
            changes.push((entry.plugin, entry.id, order));
        }
    }
    changes
}

impl Shell {
    fn layout_manifests(&self) -> impl Iterator<Item = &Manifest> {
        self.desktop_plugins
            .archives
            .records()
            .iter()
            .filter(|record| record.enabled && record.manifest.validate(HOST_VERSION).is_ok())
            .map(|record| &record.manifest)
    }

    fn layout_entries<'a>(
        &self,
        manifests: impl IntoIterator<Item = &'a Manifest>,
        global: bool,
    ) -> Vec<(Entry, &'a str)> {
        let catalog = &self.desktop_plugins;
        let prefs = &catalog.preferences;
        let mut rows = Vec::new();
        for manifest in manifests {
            for item in &manifest.contributions {
                let Contribution::Ui {
                    id,
                    slot,
                    title,
                    order,
                    ..
                } = item
                else {
                    continue;
                };
                let (ordinary, order, _, _) = prefs.layout_key(&manifest.id, id, *order);
                rows.push((
                    Entry {
                        plugin: manifest.id.clone(),
                        id: id.clone(),
                        slot: *slot,
                        pinned: !ordinary,
                        global,
                        order,
                        registration: catalog.archives.revision,
                        preferences: prefs.revision(),
                    },
                    title.as_str(),
                ));
            }
        }
        rows.sort_by(|(a, _), (b, _)| {
            let key = |item: &Entry| (item.slot.wire_name(), !item.pinned, item.order);
            key(a)
                .cmp(&key(b))
                .then_with(|| a.plugin.cmp(&b.plugin))
                .then_with(|| a.id.cmp(&b.id))
        });
        rows
    }

    fn drop_plugin_entry(&mut self, source: &Entry, target: &Entry, cx: &mut Context<Self>) {
        if self.plugin_ui.saving || !source.same_group(target) {
            return;
        }
        let rows = self
            .layout_entries(self.layout_manifests(), source.global)
            .into_iter()
            .map(|(entry, _)| entry)
            .collect();
        let changes = reorder(rows, source, target);
        if changes.is_empty() {
            return;
        }
        let revision = source.preferences;
        let conflict = self.tr(
            "布局已更改，请重新拖动。",
            "The layout changed. Drag the entry again.",
        );
        self.save_plugin_preference(
            move || Preferences::set_orders(revision, &changes)?.ok_or_else(|| conflict.to_owned()),
            cx,
        );
    }

    pub(super) fn plugin_layout(&self, cx: &Context<Self>) -> Div {
        let rows = self.layout_entries(self.layout_manifests(), true);
        let help = self.tr(
            "拖动入口名称调整同一槽位的顺序。固定入口排在前面，两组分别排序。",
            "Drag a name to reorder entries in the same slot. Pinned entries come first. Reorder each group separately.",
        );
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(self.layout_presets_bar(cx))
            .child(self.text(help, 13., self.palette.muted))
            .when(rows.is_empty(), |body| {
                body.child(self.text(
                    self.tr("没有已启用的界面入口。", "No enabled UI entries."),
                    13.,
                    self.palette.muted,
                ))
            })
            .children(
                rows.into_iter()
                    .map(|(entry, title)| self.plugin_contribution_controls(entry, title, cx)),
            )
    }

    pub(super) fn plugin_entry_settings(
        &self,
        manifest: &Manifest,
        cx: &Context<Self>,
    ) -> Vec<Div> {
        let palette = self.palette;
        let mut rows: Vec<_> = self
            .layout_entries([manifest], false)
            .into_iter()
            .map(|(entry, title)| self.plugin_contribution_controls(entry, title, cx))
            .collect();
        for item in &manifest.contributions {
            if let Contribution::SettingsPanel { title, fields, .. } = item {
                rows.push(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .p_3()
                        .bg(palette.subtle)
                        .rounded(px(6.0))
                        .child(self.text(title.clone(), 14., palette.text))
                        .children(fields.iter().map(|field| {
                            div()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(self.text(field.label.clone(), 12., palette.muted))
                                .child(self.text(field.text.clone(), 13., palette.text))
                        })),
                );
            }
        }
        rows
    }

    fn plugin_contribution_controls(&self, entry: Entry, title: &str, cx: &Context<Self>) -> Div {
        let prefs = &self.desktop_plugins.preferences;
        let plugin = &entry.plugin;
        let id = &entry.id;
        let pinned = entry.pinned;
        let hidden = prefs.is_hidden(plugin, id);
        let customized = hidden || pinned || prefs.order(plugin, id).is_some();
        let ready = !self.plugin_ui.saving;
        // Nested placement ranking is controlled by the target resolver, not the outlet index.
        let sortable = entry.slot != UiSlot::NestedComponents;
        let label = if entry.global {
            format!("{title} · {plugin}")
        } else {
            title.to_owned()
        };
        let mut location = self.plugin_entry_location(entry.slot).to_owned();
        if sortable {
            location.push_str(&format!(" · {} {}", self.tr("顺序", "Order"), entry.order));
        }
        let handle = div()
            .id(SharedString::from(format!("plugin-drag/{plugin}/{id}")))
            .debug_selector(|| format!("plugin-drag/{plugin}/{id}"))
            .flex()
            .flex_col()
            .min_w_0()
            .child(self.text(label, 13., self.palette.text))
            .child(self.text(location, 12., self.palette.muted))
            .when(ready && sortable, |handle| {
                handle
                    .cursor(CursorStyle::OpenHand)
                    .on_drag(entry.clone(), |info, _, _, cx| cx.new(|_| info.clone()))
            });
        let mut row = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(handle);
        if ready && sortable {
            let target = entry.clone();
            let highlight = self.palette.subtle;
            row = row
                .can_drop(move |value, _, _| {
                    value
                        .downcast_ref::<Entry>()
                        .is_some_and(|source| source != &target && source.same_group(&target))
                })
                .drag_over::<Entry>(move |style, _, _, _| style.bg(highlight))
                .on_drop(cx.listener({
                    let target = entry.clone();
                    move |shell, source: &Entry, _, cx| shell.drop_plugin_entry(source, &target, cx)
                }));
        }
        let action = |name: &str, label: &str, enabled: bool, change: LayoutChange| {
            let key = format!("plugin-{name}/{plugin}/{id}");
            self.catalog_text_action(SharedString::from(key.clone()), label, enabled && ready)
                .debug_selector(|| key)
                .when(enabled && ready, |button| {
                    button.on_click(cx.listener({
                        let (plugin, id) = (plugin.clone(), id.clone());
                        move |shell, _, _, cx| {
                            let (plugin, id) = (plugin.clone(), id.clone());
                            shell.save_plugin_preference(
                                move || match change {
                                    LayoutChange::Hide(value) => {
                                        Preferences::set_hidden(&plugin, &id, value)
                                    }
                                    LayoutChange::Pin(value) => {
                                        Preferences::set_pinned(&plugin, &id, value)
                                    }
                                    LayoutChange::Order(value) => {
                                        Preferences::set_order(&plugin, &id, Some(value))
                                    }
                                    LayoutChange::Reset => Preferences::reset_layout(&plugin, &id),
                                },
                                cx,
                            );
                        }
                    }))
                })
        };
        row = row.child(action(
            "visibility",
            if hidden {
                self.tr("显示入口", "Show entry")
            } else {
                self.tr("隐藏入口", "Hide entry")
            },
            true,
            LayoutChange::Hide(!hidden),
        ));
        if sortable {
            row = row.child(action(
                "pin",
                if pinned {
                    self.tr("取消固定", "Unpin")
                } else {
                    self.tr("固定", "Pin")
                },
                true,
                LayoutChange::Pin(!pinned),
            ));
            for (delta, label) in [
                (-1, self.tr("提前一档", "Move earlier")),
                (1, self.tr("延后一档", "Move later")),
            ] {
                let order = entry.order.saturating_add(delta);
                row = row.child(action(
                    &format!("order-{delta}"),
                    label,
                    order != entry.order,
                    LayoutChange::Order(order),
                ));
            }
        }
        if entry.slot == UiSlot::CommandShortcuts && !prefs.safe_mode() {
            let current = prefs.shortcut(&self.desktop_plugins.archives, plugin, id);
            row = row.child(self.text(
                format!(
                    "{} · {}",
                    self.tr("当前快捷键", "Current shortcut"),
                    current.unwrap_or(title)
                ),
                12.,
                self.palette.muted,
            ));
            for choice in Preferences::SHORTCUTS.into_iter().map(Some).chain([None]) {
                let label = choice.unwrap_or_else(|| self.tr("恢复默认快捷键", "Restore shortcut"));
                let key = format!("shortcut/{plugin}/{id}/{}", choice.unwrap_or("reset"));
                let available = ready && choice != current && choice != Some(title);
                let target = entry.clone();
                let conflict = self.tr(
                    "快捷键冲突或插件已变化，请重新检查。",
                    "Shortcut conflict or plugin changed. Review the entries again.",
                );
                row = row.child(
                    self.catalog_text_action(SharedString::from(key.clone()), label, available)
                        .debug_selector(|| key)
                        .when(available, |button| {
                            button.on_click(cx.listener(move |shell, _, _, cx| {
                                let target = target.clone();
                                shell.save_plugin_preference(
                                    move || {
                                        Preferences::set_shortcut(
                                            target.preferences,
                                            target.registration,
                                            &target.plugin,
                                            &target.id,
                                            choice,
                                        )
                                        .ok()
                                        .flatten()
                                        .ok_or_else(|| conflict.to_owned())
                                    },
                                    cx,
                                );
                            }))
                        }),
                );
            }
        }
        row.child(action(
            "reset",
            self.tr("恢复默认", "Reset"),
            customized,
            LayoutChange::Reset,
        ))
    }
}

#[derive(Clone, Copy)]
enum LayoutChange {
    Hide(bool),
    Pin(bool),
    Order(i32),
    Reset,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(plugin: &str, order: i32) -> Entry {
        Entry {
            plugin: plugin.into(),
            id: "card".into(),
            slot: UiSlot::HomeCards,
            pinned: false,
            global: true,
            order,
            registration: 3,
            preferences: 7,
        }
    }

    #[test]
    fn drag_reorders_equal_ranks_in_both_directions_even_at_limits() {
        for order in [i32::MIN, 0, i32::MAX] {
            for (from, to, expected) in [(0, 2, ["b", "c", "a"]), (2, 0, ["c", "a", "b"])] {
                let mut rows = vec![entry("a", order), entry("b", order), entry("c", order)];
                let changes = reorder(rows.clone(), &rows[from], &rows[to]);
                for (plugin, id, order) in changes {
                    rows.iter_mut()
                        .find(|e| e.plugin == plugin && e.id == id)
                        .unwrap()
                        .order = order;
                }
                rows.sort_by_key(|e| e.order);
                assert_eq!(
                    rows.iter().map(|e| e.plugin.as_str()).collect::<Vec<_>>(),
                    expected
                );
            }
        }
    }

    #[test]
    fn drag_rejects_stale_or_unrelated_entries() {
        let a = entry("a", 0);
        let b = entry("b", 0);
        let rows = vec![a.clone(), b.clone()];
        for invalid in [
            Entry {
                slot: UiSlot::SidebarEntries,
                ..b.clone()
            },
            Entry {
                pinned: true,
                ..b.clone()
            },
            Entry {
                registration: 4,
                ..b.clone()
            },
            Entry {
                preferences: 8,
                ..b.clone()
            },
            Entry {
                global: false,
                ..b.clone()
            },
            entry("missing", 0),
            a.clone(),
        ] {
            assert!(reorder(rows.clone(), &a, &invalid).is_empty());
        }
        for slot in [
            UiSlot::PluginDetailSections,
            UiSlot::PluginDetailActions,
            UiSlot::NestedComponents,
        ] {
            assert!(!Entry { slot, ..a.clone() }.same_group(&Entry { slot, ..b.clone() }));
        }
        assert!(!Entry { global: false, ..a }.same_group(&Entry { global: false, ..b }));
    }
}

#[cfg(all(test, feature = "ui-tests"))]
#[gpui::test]
#[ignore = "run via tests/e2e/plugin-shortcuts.py with a private registry"]
fn live_plugin_shortcut_settings(cx: &mut gpui::TestAppContext) {
    use crate::shell::{desktop_plugins::Store, resource_settings::outlet_tests::fixture};
    let registry = Store(work_host::plugins::Store::load().unwrap());
    let id = "example.shortcuts";
    assert_eq!(registry.records().len(), 1);
    assert_eq!(registry.records()[0].manifest.id, id);
    let (view, cx) = fixture(cx);
    let click = |cx: &mut gpui::VisualTestContext, selector: &'static str| {
        let point = cx.debug_bounds(selector).expect(selector).center();
        cx.simulate_click(point, Default::default());
        cx.run_until_parked();
    };
    for (selector, expected, letter, old) in [
        (
            "shortcut/example.shortcuts/open/mod-shift-k",
            Some("mod-shift-k"),
            "k",
            "j",
        ),
        ("shortcut/example.shortcuts/open/reset", None, "j", "k"),
    ] {
        cx.update(|window, cx| {
            view.update(cx, |shell, cx| {
                shell.desktop_plugins.set_archives(registry.clone());
                shell.resource_settings.plugins.expanded_plugin = None;
                shell
                    .desktop_settings_section("settings-plugin-management", window, cx)
                    .unwrap();
            })
        });
        cx.run_until_parked();
        click(cx, "manage-entries/example.shortcuts");
        click(cx, selector);
        let prefs = Preferences::load().unwrap();
        assert_eq!(prefs.shortcut(&registry, id, "open"), expected);
        cx.update(|window, cx| {
            view.update(cx, |shell, cx| {
                assert_eq!(
                    shell.desktop_plugins.preferences.revision(),
                    prefs.revision()
                );
                shell.close_settings(window, cx);
                let key = |letter: &str| gpui::KeyDownEvent {
                    keystroke: gpui::Keystroke::parse(&format!(
                        "{}-shift-{letter}",
                        if cfg!(target_os = "macos") {
                            "cmd"
                        } else {
                            "ctrl"
                        }
                    ))
                    .unwrap(),
                    is_held: false,
                };
                assert!(!shell.handle_workbench_shortcut(&key(old), window, cx));
                assert!(shell.handle_workbench_shortcut(&key(letter), window, cx));
                assert!(shell.plugin_ui.dock_open(UiSlot::BottomPanels));
                shell.plugin_ui.close_dock(UiSlot::BottomPanels);
                cx.notify();
            })
        });
        cx.run_until_parked();
    }
}
