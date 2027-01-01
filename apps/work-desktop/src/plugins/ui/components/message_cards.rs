//! Role-scoped cards carry only the row identity into local GPUI controls.
use super::{ActionTarget, CONTENT_HEIGHT, Contribution, Shell, Surface, UiSlot};
use crate::{
    data::Node,
    shell::{Row, transcript_list::MessageRenderers},
};
use gpui::{AvailableSpace, Context, Div, SharedString, canvas, div, prelude::*, px};
use work_plugin_api::UiScope;

const HEADER_HEIGHT: f32 = 28.;
const SLOT: UiSlot = UiSlot::MessageRenderer;

#[derive(Clone)]
pub(in crate::shell::desktop_plugins::ui) struct Selection {
    source: Surface,
    connection: Node,
    revision: (u64, u64, u64),
    digest: String,
    index: usize,
    row: String,
    role: &'static str,
}

impl Selection {
    pub(in crate::shell::desktop_plugins::ui) fn current(&self, shell: &Shell) -> bool {
        let Some(row) = shell.transcript.rows.get(self.index) else {
            return false;
        };
        let Some(entry) = shell.plugin_surface(&self.source, SLOT) else {
            return false;
        };
        let Contribution::Ui {
            component: Some(_),
            tool: Some(role),
            text: None,
            action: None,
            ..
        } = entry.view
        else {
            return false;
        };
        self.revision == shell.card_revision()
            && shell
                .card_node()
                .is_some_and(|n| self.connection.same_connection(n))
            && shell.session == shell.transcript.session
            && !shell.transcript.user_history.browsing()
            && row.key() == self.row
            && row.has_durable_key()
            && role == self.role
            && matches!(
                (self.role, row),
                ("user", Row::User { .. })
                    | (
                        "assistant",
                        Row::Assistant {
                            streaming: false,
                            ..
                        }
                    )
            )
            && shell
                .desktop_plugins
                .archives
                .records()
                .iter()
                .any(|record| {
                    record.enabled
                        && record.manifest.id == self.source.key.plugin
                        && record.sha256 == self.digest
                })
    }
}

impl Shell {
    fn card_node(&self) -> Option<&Node> {
        self.node
            .as_ref()
            .filter(|node| node.is_local() || self.remote_online())
    }

    fn card_revision(&self) -> (u64, u64, u64) {
        (
            self.desktop_plugins.archives.revision,
            self.desktop_plugins.preferences.revision(),
            self.navigation_revision,
        )
    }

    pub(in crate::shell) fn message_renderers(&self, live: bool) -> MessageRenderers {
        let catalog = &self.desktop_plugins;
        let mut flags = MessageRenderers::default();
        let enabled = live
            && self.has_plugin_slot(SLOT)
            && self.card_node().is_some()
            && self.plugin_binding(UiScope::Session).is_some();
        for entry in catalog.entries(SLOT) {
            match entry.view {
                Contribution::Ui {
                    component: Some(_),
                    tool: Some(role),
                    ..
                } => match role.as_str() {
                    "user" => flags.user = enabled,
                    "assistant" => flags.assistant = enabled,
                    _ => (),
                },
                _ => flags.templates = true,
            }
        }
        // Templates and all other transcript outlets still require their original
        // full layout. Card-only installations use the normal measured gaps.
        flags.reusable = !catalog.has_transcript_outlets()
            || (!flags.templates
                && !catalog.has_transcript_slots
                && super::super::super::TRANSCRIPT_SLOTS
                    .iter()
                    .all(|&slot| slot == SLOT || !catalog.outlets.contains_key(&slot)));
        let roles = (flags.user, flags.assistant);
        flags.changed = self.plugin_ui.card_roles.replace(roles) != roles;
        flags
    }

    pub(in crate::shell) fn message_card_expanded(&self, index: usize) -> bool {
        self.plugin_ui
            .message_card
            .as_ref()
            .is_some_and(|card| card.index == index)
    }

    // Initial measurement, selection and mixed-outlet layouts can visit history
    // outside the clip. Reserve space there without resolving any contributions.
    pub(in crate::shell) fn message_card_strip(
        &self,
        index: usize,
        row: &str,
        role: &'static str,
        cx: &Context<Self>,
    ) -> Option<Div> {
        if !super::super::presentation::valid_instance(row) {
            return None;
        }
        let expanded = self.message_card_expanded(index);
        let height = HEADER_HEIGHT + if expanded { CONTENT_HEIGHT } else { 0. };
        let owner = cx.weak_entity();
        let row = row.to_owned();
        Some(
            div()
                .flex_none()
                .w_full()
                .h(px(height))
                .overflow_hidden()
                .child(
                    canvas(
                        move |bounds, window, cx| {
                            let clip = window.content_mask().bounds;
                            if clip.is_empty() || !bounds.intersects(&clip) {
                                return None;
                            }
                            let mut content = owner
                                .update(cx, |shell, cx| {
                                    shell.visible_message_cards(index, row, role, cx)
                                })
                                .ok()??
                                .w(bounds.size.width)
                                .h(bounds.size.height)
                                .into_any_element();
                            content.layout_as_root(
                                gpui::size(
                                    AvailableSpace::Definite(bounds.size.width),
                                    AvailableSpace::Definite(bounds.size.height),
                                ),
                                window,
                                cx,
                            );
                            content.prepaint_at(bounds.origin, window, cx);
                            Some(content)
                        },
                        |_, content, window, cx| {
                            if let Some(mut content) = content {
                                content.paint(window, cx);
                            }
                        },
                    )
                    .size_full(),
                ),
        )
    }

    fn visible_message_cards(
        &self,
        index: usize,
        row: String,
        role: &'static str,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let binding = self.plugin_binding(UiScope::Session)?;
        let connection = self.card_node()?;
        let mut controls = div()
            .id("message-cards")
            .flex()
            .flex_none()
            .h(px(HEADER_HEIGHT))
            .w_full()
            .overflow_x_scroll();
        let mut body = None;
        for entry in self.desktop_plugins.entries(SLOT) {
            let Contribution::Ui {
                component: Some(_),
                title,
                tool: Some(target),
                ..
            } = entry.view
            else {
                continue;
            };
            if target != role {
                continue;
            }
            let key = entry.key();
            let id = SharedString::from(format!(
                "message-card/{}/{}/{row}",
                key.plugin, key.contribution
            ));
            let open = self.plugin_ui.message_card.as_ref().is_some_and(|card| {
                card.index == index && card.row == row && card.source.key == key
            });
            if open {
                let context = ActionTarget::Message {
                    row: row.clone(),
                    role,
                };
                body = self.plugin_component(&key, &binding, SLOT, Some(&context), cx);
            }
            let digest = self
                .desktop_plugins
                .archives
                .records()
                .iter()
                .find(|record| record.manifest.id == key.plugin)?
                .sha256
                .clone();
            let selection = Selection {
                source: Surface {
                    key,
                    binding: binding.clone(),
                },
                connection: connection.clone(),
                revision: self.card_revision(),
                digest,
                index,
                row: row.clone(),
                role,
            };
            let rows_revision = self.transcript.rows_revision;
            let label = format!(
                "{} {} · {title}",
                if open { "▾" } else { "▸" },
                entry.plugin
            );
            controls = controls.child(
                self.selectable_button(id.clone(), open)
                    .debug_selector(move || crate::frame_probe::selector(id.to_string()))
                    .tab_index(0)
                    .child(self.text(label, 12., self.palette.muted).truncate())
                    .on_click(cx.listener(move |shell, _, _, cx| {
                        cx.stop_propagation();
                        if shell.transcript.rows_revision != rows_revision
                            || !selection.current(shell)
                        {
                            return;
                        }
                        shell.plugin_ui.message_card = (!open).then(|| selection.clone());
                        shell.repaint_transcript(cx);
                        cx.notify();
                    })),
            );
        }
        Some(
            div()
                .flex()
                .flex_col()
                .min_w_0()
                .child(controls)
                .children(body),
        )
    }
}
