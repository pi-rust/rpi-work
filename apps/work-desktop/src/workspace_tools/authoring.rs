//! Ephemeral, local-only plugin authoring inside the existing developer drawer.
mod catalog;
mod template;
mod view;

use super::{Panel, Shell, UiSlot};
use gpui::{ClipboardItem, Context, Entity, Focusable, Subscription, Window, prelude::*};
use gpui_component::input::{InputEvent, InputState};
use std::rc::Rc;
use template::Template;
use uuid::Uuid;
use work_plugin_api::UiComponent;

#[derive(Clone)]
pub(super) struct Studio {
    query: Field,
    region: Option<usize>,
    page: usize,
    preview: Option<Preview>,
}

#[derive(Clone)]
struct Preview {
    slot: UiSlot,
    name: Field,
    draft: Option<Rc<Template>>,
    copied: bool,
    probe: Option<Result<String, ()>>,
}

#[derive(Clone)]
struct Field {
    input: Entity<InputState>,
    _changes: Rc<Subscription>,
}

impl Field {
    fn new(
        placeholder: &'static str,
        value: &'static str,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) -> Self {
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(placeholder)
                .default_value(value)
                .validate(|value, _| UiComponent::valid_input(value))
        });
        let changes = cx.subscribe(&input, |shell, input, event, cx| {
            if !matches!(event, InputEvent::Change) {
                return;
            }
            let Some(mut panel) = shell.active_developer_panel().cloned() else {
                return;
            };
            let Some(studio) = &mut panel.authoring else {
                return;
            };
            match &mut studio.preview {
                Some(preview) if preview.name.input == input => {
                    preview.draft =
                        Template::build(preview.slot, &input.read(cx).value()).map(Rc::new);
                    preview.copied = false;
                }
                None if studio.query.input == input => studio.page = 0,
                _ => return,
            }
            panel.replace_studio(shell, cx);
        });
        Self {
            input,
            _changes: Rc::new(changes),
        }
    }
}

#[derive(Clone, Copy)]
enum Action {
    Open,
    Exit,
    Region(Option<usize>),
    Page(usize),
    Select(UiSlot),
    Back,
    Copy,
    ToggleProbe,
}

impl Panel {
    pub(in crate::shell::workbench) fn authoring_focus(
        &self,
        cx: &gpui::App,
    ) -> Option<gpui::FocusHandle> {
        let studio = self.authoring.as_ref()?;
        let field = studio
            .preview
            .as_ref()
            .map_or(&studio.query, |preview| &preview.name);
        Some(field.input.focus_handle(cx))
    }

    fn replace_studio(mut self, shell: &mut Shell, cx: &mut Context<Shell>) {
        if let Some(native) = &mut shell.workbench_search.native {
            self.instance = Uuid::new_v4().simple().to_string();
            native.tools = Some(self);
            cx.notify();
        }
    }
}

impl Studio {
    fn apply(
        action: Action,
        instance: &str,
        shell: &mut Shell,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) {
        let Some(mut panel) = shell
            .active_developer_panel()
            .filter(|panel| panel.instance == instance && panel.section.available(shell, cx))
            .cloned()
        else {
            return;
        };
        match action {
            Action::Open if panel.authoring.is_none() => {
                let query = Field::new(
                    shell.tr("搜索位置 ID 或区域", "Search slot ID or area"),
                    "",
                    window,
                    cx,
                );
                query.input.focus_handle(cx).focus(window);
                panel.authoring = Some(Box::new(Self {
                    query,
                    region: None,
                    page: 0,
                    preview: None,
                }));
            }
            Action::Exit => {
                panel.authoring = None;
                shell.workbench_search.close_focus.focus(window);
            }
            _ => {
                let Some(studio) = &mut panel.authoring else {
                    return;
                };
                match action {
                    Action::Region(region) => {
                        studio.region = region;
                        studio.page = 0;
                    }
                    Action::Page(page) => studio.page = page,
                    Action::Select(slot) => {
                        let name = shell.tr("我的插件", "My plugin");
                        studio.preview = Some(Preview {
                            slot,
                            name: Field::new(shell.tr("插件名称", "Plugin name"), name, window, cx),
                            draft: Template::build(slot, name).map(Rc::new),
                            copied: false,
                            probe: None,
                        });
                        shell.workbench_search.close_focus.focus(window);
                    }
                    Action::Back => {
                        studio.preview = None;
                        studio.query.input.focus_handle(cx).focus(window);
                    }
                    Action::Copy => {
                        let Some(preview) = &mut studio.preview else {
                            return;
                        };
                        let Some(draft) = &preview.draft else { return };
                        // An input event may still be queued. Never copy a draft the
                        // user hasn't seen, or the last valid draft after an error.
                        if Template::build(preview.slot, &preview.name.input.read(cx).value())
                            .is_none_or(|current| current.json != draft.json)
                        {
                            return;
                        }
                        cx.write_to_clipboard(ClipboardItem::new_string(draft.json.clone()));
                        preview.copied = true;
                    }
                    Action::ToggleProbe => {
                        let Some(preview) = &mut studio.preview else {
                            return;
                        };
                        // A simulated gate for read-only metadata. No plugin ID,
                        // caller, credentials or installed contribution is involved.
                        if preview.probe.take().is_none() {
                            preview.probe = Some(Self::probe(shell, preview.slot).ok_or(()));
                        }
                    }
                    _ => return,
                }
            }
        }
        panel.replace_studio(shell, cx);
    }

    fn probe(shell: &Shell, slot: UiSlot) -> Option<String> {
        let response = shell.desktop_plugin_slots(None).ok()?;
        let row = response["slots"]
            .as_array()?
            .iter()
            .find(|row| row["slot"] == slot.wire_name())?;
        serde_json::to_string_pretty(row).ok()
    }
}
