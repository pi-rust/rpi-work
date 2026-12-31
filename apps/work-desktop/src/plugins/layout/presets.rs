//! Explicit, local device layout review. The confirmation owns the validated bytes.
use super::{HOST_VERSION, Shell};
use gpui::{
    Context, Div, Entity, PathPromptOptions, SharedString, Task, Window, div, prelude::*, px,
};
use gpui_component::input::{Input, InputState};
use std::{
    fs::File,
    io::{Read, Write},
    path::Path,
    sync::Arc,
};
use work_host::plugins::Preferences;

#[derive(Default)]
pub(in super::super) struct Layouts {
    name: Option<Entity<InputState>>,
    pending: Option<Task<()>>,
    review: Option<Arc<Review>>,
    notice: Option<&'static str>,
}

#[cfg(all(test, feature = "ui-tests"))]
impl Layouts {
    pub(in super::super) fn review_pending(&self) -> bool {
        self.review.is_some()
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
struct Revision {
    registration: u64,
    preferences: u64,
}

struct Review {
    revision: Revision,
    message: String,
    change: Change,
}

enum Change {
    Apply(Vec<u8>),
    Save(String),
    Delete(String),
}

fn read_layout(path: &Path) -> Option<Vec<u8>> {
    let limit = Preferences::MAX_LAYOUT_BYTES as u64;
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() > limit {
        return None;
    }
    let file = File::open(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() <= Preferences::MAX_LAYOUT_BYTES).then_some(bytes)
}

fn write_layout(path: &Path, bytes: &[u8]) -> Option<()> {
    let mut staged = tempfile::NamedTempFile::new_in(path.parent()?).ok()?;
    staged.write_all(bytes).ok()?;
    staged.as_file().sync_all().ok()?;
    staged.persist_noclobber(path).ok()?;
    Some(())
}

impl Shell {
    pub(in super::super) fn toggle_layouts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let page = &mut self.resource_settings.plugins;
        page.layout_open = !page.layout_open;
        page.debugger = None;
        page.layouts = Layouts::default();
        if page.layout_open {
            let label = self.tr("新预设名称", "New preset name");
            self.resource_settings.plugins.layouts.name =
                Some(cx.new(|cx| InputState::new(window, cx).placeholder(label)));
        }
        cx.notify();
    }

    fn layout_revision(&self) -> Revision {
        Revision {
            registration: self.desktop_plugins.archives.revision,
            preferences: self.desktop_plugins.preferences.revision(),
        }
    }

    fn layout_ready(&self) -> bool {
        let page = &self.resource_settings.plugins;
        self.settings.open
            && self.automation_section() == Some("settings-plugin-management")
            && page.layout_open
            && page.pending.is_none()
            && page.layouts.pending.is_none()
            && !self.plugin_ui.saving
    }

    fn layout_conflict(&self) -> &'static str {
        self.tr(
            "插件或布局已更改，请重新检查。",
            "Plugins or layout changed. Review again.",
        )
    }

    fn review_layout(
        &mut self,
        revision: Revision,
        bytes: Option<Vec<u8>>,
        cx: &mut Context<Self>,
    ) {
        let summary = bytes.as_ref().and_then(|data| {
            Preferences::preview_layout(data, &self.desktop_plugins.archives, HOST_VERSION)
        });
        let mut review = None;
        let notice = if revision != self.layout_revision() || !self.layout_ready() {
            Some(self.layout_conflict())
        } else if let (Some(bytes), Some((plugins, entries, hidden))) = (bytes, summary) {
            let message = format!("{} · {} {entries} · {} {hidden}\n{}",
                plugins.join(", "), self.tr("显示开关数", "Visibility switches"), self.tr("隐藏数", "Hidden"),
                self.tr("仅覆盖所列插件和入口在本机的显隐、固定和排序。", "Replace visibility, pinning and order on this device for included entries only."));
            review = Some(Arc::new(Review {
                revision,
                message,
                change: Change::Apply(bytes),
            }));
            None
        } else {
            Some(self.tr("无法导入。请检查文件大小、布局格式和本机已启用的插件入口。", "Cannot import. Check file size, layout format and enabled plugin entries on this device."))
        };
        let layouts = &mut self.resource_settings.plugins.layouts;
        layouts.review = review;
        layouts.notice = notice;
        cx.notify();
    }

    fn commit_layout(&mut self, revision: Revision, change: Change, cx: &mut Context<Self>) {
        if !self.layout_ready() || self.layout_revision() != revision {
            self.resource_settings.plugins.layouts.notice = Some(self.layout_conflict());
            cx.notify();
            return;
        }
        self.resource_settings.plugins.layouts.notice = None;
        let failed = self.tr(
            "无法保存布局。请检查插件、布局修订和预设数量。",
            "Cannot save layout. Check plugins, layout revision and preset count.",
        );
        self.save_plugin_preference(
            move || {
                let Revision {
                    registration,
                    preferences,
                } = revision;
                let saved = match change {
                    Change::Save(name) => Preferences::save_layout_preset(
                        preferences,
                        registration,
                        HOST_VERSION,
                        &name,
                    ),
                    Change::Delete(name) => Preferences::delete_layout_preset(preferences, &name),
                    Change::Apply(bytes) => {
                        Preferences::apply_layout(preferences, registration, HOST_VERSION, &bytes)
                    }
                };
                saved.ok().flatten().ok_or_else(|| failed.to_owned())
            },
            cx,
        );
    }

    fn save_named_layout(&mut self, cx: &mut Context<Self>) {
        let Some(input) = &self.resource_settings.plugins.layouts.name else {
            return;
        };
        let value = input.read(cx).value();
        let name = value.trim();
        if !Preferences::valid_layout_name(name)
            || self
                .desktop_plugins
                .preferences
                .layout_presets()
                .any(|item| item == name)
        {
            self.resource_settings.plugins.layouts.notice = Some(self.tr("请使用未占用的预设名称，仅限字母、数字、空格、点、短横线或下划线。", "Choose an unused name with letters, numbers, spaces, dots, hyphens or underscores."));
            cx.notify();
            return;
        }
        self.commit_layout(self.layout_revision(), Change::Save(name.to_owned()), cx);
    }

    fn import_device_layout(&mut self, cx: &mut Context<Self>) {
        if !self.layout_ready() {
            return;
        }
        let revision = self.layout_revision();
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(self.tr("选择布局 JSON", "Choose layout JSON").into()),
        });
        let executor = cx.background_executor().clone();
        let layouts = &mut self.resource_settings.plugins.layouts;
        layouts.notice = None;
        layouts.pending = Some(cx.spawn(async move |this, cx| {
            let result = match picker.await {
                Ok(Ok(Some(paths))) if paths.len() == 1 => {
                    Some(executor.spawn(async move { read_layout(&paths[0]) }).await)
                }
                Ok(Ok(None)) => None,
                _ => Some(None),
            };
            let _ = this.update(cx, |shell, cx| {
                shell.resource_settings.plugins.layouts.pending = None;
                if let Some(bytes) = result {
                    shell.review_layout(revision, bytes, cx);
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn export_device_layout(&mut self, cx: &mut Context<Self>) {
        if !self.layout_ready() {
            return;
        }
        let catalog = &self.desktop_plugins;
        let Some(bytes) = catalog
            .preferences
            .export_layout(&catalog.archives, HOST_VERSION)
        else {
            self.resource_settings.plugins.layouts.notice = Some(self.tr(
                "布局为空或超出大小限制。",
                "Layout is empty or exceeds the size limit.",
            ));
            cx.notify();
            return;
        };
        let picker = cx.prompt_for_new_path(
            &std::env::current_dir().unwrap_or_default(),
            Some("workrpi-layout.json"),
        );
        let executor = cx.background_executor().clone();
        let success = self.tr("布局已导出。", "Layout exported.");
        let failed = self.tr(
            "无法导出，请选择新的文件名。",
            "Cannot export. Choose a new filename.",
        );
        let layouts = &mut self.resource_settings.plugins.layouts;
        layouts.notice = None;
        layouts.pending = Some(cx.spawn(async move |this, cx| {
            let notice = match picker.await {
                Ok(Ok(Some(path))) => Some(
                    executor
                        .spawn(async move { write_layout(&path, &bytes) })
                        .await
                        .map_or(failed, |()| success),
                ),
                Ok(Ok(None)) => None,
                _ => Some(failed),
            };
            let _ = this.update(cx, |shell, cx| {
                let layouts = &mut shell.resource_settings.plugins.layouts;
                layouts.pending = None;
                layouts.notice = notice;
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub(super) fn layout_presets_bar(&self, cx: &Context<Self>) -> Div {
        let state = &self.resource_settings.plugins.layouts;
        let ready = self.layout_ready();
        let mut body = div()
            .flex()
            .flex_col()
            .gap_2()
            .p_2()
            .rounded(px(6.))
            .bg(self.palette.subtle);
        if let Some(review) = &state.review {
            let review = review.clone();
            let label = if matches!(review.change, Change::Delete(_)) {
                self.tr("确认删除", "Confirm deletion")
            } else {
                self.tr("确认应用布局", "Confirm layout")
            };
            return body
                .child(self.text(review.message.clone(), 13., self.palette.text))
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(
                            self.catalog_text_action("layout-confirm", label, ready)
                                .debug_selector(|| "layout-confirm".into())
                                .when(ready, |button| {
                                    button.on_click(cx.listener(move |shell, _, _, cx| {
                                        let state = &mut shell.resource_settings.plugins.layouts;
                                        if !state
                                            .review
                                            .as_ref()
                                            .is_some_and(|r| Arc::ptr_eq(r, &review))
                                        {
                                            return;
                                        }
                                        state.review = None;
                                        let change = match &review.change {
                                            Change::Delete(name) => Change::Delete(name.clone()),
                                            Change::Apply(bytes) => Change::Apply(bytes.clone()),
                                            Change::Save(_) => return,
                                        };
                                        shell.commit_layout(review.revision, change, cx);
                                    }))
                                }),
                        )
                        .child(
                            self.catalog_text_action(
                                "layout-cancel",
                                self.tr("取消", "Cancel"),
                                true,
                            )
                            .debug_selector(|| "layout-cancel".into())
                            .on_click(cx.listener(
                                |shell, _, _, cx| {
                                    shell.resource_settings.plugins.layouts.review = None;
                                    cx.notify();
                                },
                            )),
                        ),
                );
        }
        let action = |key: &'static str,
                      label: &'static str,
                      handler: fn(&mut Shell, &mut Context<Shell>)| {
            self.catalog_text_action(key, label, ready)
                .debug_selector(|| key.into())
                .when(ready, |button| {
                    button.on_click(cx.listener(move |shell, _, _, cx| handler(shell, cx)))
                })
        };
        let limits = format!(
            "{} {} · {} {} · {} {} KiB",
            self.tr("最多预设数", "Preset limit"),
            Preferences::MAX_LAYOUT_PRESETS,
            self.tr("名称字符上限", "Name length limit"),
            Preferences::MAX_LAYOUT_NAME_CHARS,
            self.tr("布局文件上限", "File limit"),
            Preferences::MAX_LAYOUT_BYTES / 1024
        );
        body = body
            .child(self.text(limits, 12., self.palette.muted))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .when_some(state.name.as_ref(), |row, name| {
                        row.child(div().min_w(px(120.)).flex_1().child(Input::new(name)))
                    })
                    .child(action(
                        "layout-save",
                        self.tr("保存为预设", "Save preset"),
                        Self::save_named_layout,
                    ))
                    .child(action(
                        "layout-export",
                        self.tr("导出布局", "Export layout"),
                        Self::export_device_layout,
                    ))
                    .child(action(
                        "layout-import",
                        self.tr("导入布局", "Import layout"),
                        Self::import_device_layout,
                    )),
            );
        if let Some(notice) = state.notice {
            body = body.child(self.text(notice, 13., self.palette.text));
        }
        let revision = self.layout_revision();
        for (index, name) in self
            .desktop_plugins
            .preferences
            .layout_presets()
            .enumerate()
        {
            let mut row = div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_2()
                .child(self.text(name.to_owned(), 13., self.palette.text));
            for (delete, label, id) in [
                (false, self.tr("应用", "Apply"), "apply"),
                (true, self.tr("删除", "Delete"), "delete"),
            ] {
                let name = name.to_string();
                let key = format!("layout-{id}/{index}");
                row = row.child(
                    self.catalog_text_action(SharedString::from(key.clone()), label, ready)
                        .debug_selector(|| key)
                        .when(ready, |button| {
                            button.on_click(cx.listener(move |shell, _, _, cx| {
                                if delete {
                                    let message = format!(
                                        "{} “{name}” ?",
                                        shell.tr("删除本机预设", "Delete device preset")
                                    );
                                    shell.resource_settings.plugins.layouts.review =
                                        Some(Arc::new(Review {
                                            revision,
                                            message,
                                            change: Change::Delete(name.clone()),
                                        }));
                                    cx.notify();
                                } else {
                                    shell.review_layout(
                                        revision,
                                        shell.desktop_plugins.preferences.layout_preset(&name),
                                        cx,
                                    );
                                }
                            }))
                        }),
                );
            }
            body = body.child(row);
        }
        body
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_file_round_trip_is_bounded_and_never_replaces_an_existing_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("layout.json");
        assert!(read_layout(dir.path()).is_none());
        assert!(read_layout(&path).is_none());
        let bytes = vec![b' '; Preferences::MAX_LAYOUT_BYTES];
        write_layout(&path, &bytes).unwrap();
        assert!(write_layout(&path, b"changed").is_none());
        assert_eq!(read_layout(&path).unwrap(), bytes);
        File::options()
            .append(true)
            .open(&path)
            .unwrap()
            .write_all(b" ")
            .unwrap();
        assert!(read_layout(&path).is_none());
        #[cfg(unix)]
        {
            let link = dir.path().join("link.json");
            let small = dir.path().join("small.json");
            write_layout(&small, b"{}").unwrap();
            std::os::unix::fs::symlink(&small, &link).unwrap();
            assert!(read_layout(&link).is_none());
            assert!(write_layout(&link, b"changed").is_none());
            assert_eq!(read_layout(&small).unwrap(), b"{}");
        }
    }
}
