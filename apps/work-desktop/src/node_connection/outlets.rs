//! Device navigation only. Connection, access and presence are host observations.
use std::hash::{BuildHasher, Hash};

use super::{Context, Div, Shell, div};
use gpui::prelude::*;
use work_core::ConnectionState;
use work_plugin_api::UiSlot;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Access {
    Ready,
    Syncing,
    Offline,
}

const NODE_SLOTS: [UiSlot; 4] = [
    UiSlot::NodeConnectionSections,
    UiSlot::NodeHealthSections,
    UiSlot::NodeMonitorItems,
    UiSlot::NodeResourceActions,
];

impl Shell {
    // The namespace belongs to this view and rotates on disconnect and re-login.
    // Neither the address nor a persistent node identity is needed.
    pub(in crate::shell) fn collaboration_outlet_key(&self, subject: impl Hash) -> String {
        let key = self.collaboration.outlet_keys.hash_one((
            self.navigation_revision,
            self.session,
            subject,
        ));
        format!("{key:016x}")
    }

    fn node_outlet_access(&self) -> Option<Access> {
        let node = self.node.as_ref()?;
        if node.is_local() {
            if self.local_node_unavailable() {
                return Some(Access::Offline);
            }
        } else {
            if !self.remote_online() {
                return Some(Access::Offline);
            }
            if self.collaboration.remote_health.verify_recovery {
                return Some(Access::Syncing);
            }
        }
        let Some(index) = self.session else {
            return Some(Access::Ready);
        };
        let Some(frame) = self.runtime.frame.as_ref().filter(|frame| {
            self.snapshot
                .sessions
                .get(index)
                .is_some_and(|session| session.visible() && session.id == frame.session_id)
        }) else {
            return Some(Access::Syncing);
        };
        Some(match frame.projection.connection {
            ConnectionState::Offline | ConnectionState::Reconnecting => Access::Offline,
            ConnectionState::Online
                if frame.access.is_some() && self.runtime.load_error.is_none() =>
            {
                Access::Ready
            }
            _ => Access::Syncing,
        })
    }

    pub(in crate::shell) fn collaboration_session_ready(&self) -> bool {
        self.session.is_some() && self.node_outlet_access() == Some(Access::Ready)
    }

    fn node_slot_available(&self, slot: UiSlot, access: Access) -> bool {
        match slot {
            // An issued credential is not evidence of presence. Only the
            // currently connected remote peer can supply this observation.
            UiSlot::CollaborationPresenceItems => {
                !self.is_local_workbench() && access == Access::Ready
            }
            UiSlot::NodeMonitorItems => {
                access == Access::Ready
                    && (self.session.is_some() || self.remote_probe_latency().is_some())
            }
            UiSlot::NodeResourceActions => access == Access::Ready,
            UiSlot::NodeConnectionSections | UiSlot::NodeHealthSections => {
                access != Access::Offline
            }
            _ => false,
        }
    }

    fn node_tools_visible(&self) -> bool {
        self.collaboration_settings_open()
            && !self.node_share.open
            && !self.node_connection.open
            && self.collaboration.modal.is_none()
            && match self.collaboration.page {
                super::Page::Home => true,
                super::Page::Local => self.is_local_workbench(),
                super::Page::Devices => !self.is_local_workbench(),
                _ => false,
            }
    }

    /// Recheck the anonymous target on activation, including actions from a
    /// previously opened overflow menu. Other outlets use their own validators.
    pub(in crate::shell) fn collaboration_outlet_current(
        &self,
        slot: UiSlot,
        instance: Option<&str>,
    ) -> bool {
        if NODE_SLOTS.contains(&slot) || slot == UiSlot::CollaborationPresenceItems {
            return self.node_tools_visible()
                && self
                    .node_outlet_access()
                    .is_some_and(|access| self.node_slot_available(slot, access))
                && instance.is_some_and(|key| key == self.collaboration_outlet_key("node"));
        }
        if matches!(
            slot,
            UiSlot::CollaborationMemberActions
                | UiSlot::CollaborationSessionActions
                | UiSlot::CollaborationActivityItems
        ) {
            return instance.is_some_and(|key| self.share_outlet_current(slot, key));
        }
        true
    }

    pub(super) fn node_detail_outlets(&self, cx: &Context<Self>) -> Option<Div> {
        let node_tools = NODE_SLOTS.iter().any(|&slot| self.has_plugin_slot(slot));
        let presence = UiSlot::CollaborationPresenceItems;
        if (!node_tools && !self.has_plugin_slot(presence)) || !self.node_tools_visible() {
            return None;
        }
        let access = self.node_outlet_access()?;
        let key = self.collaboration_outlet_key("node");
        let children: Vec<_> = NODE_SLOTS
            .into_iter()
            .chain([presence])
            .filter(|&slot| {
                self.has_plugin_slot(slot) && self.collaboration_outlet_current(slot, Some(&key))
            })
            .filter_map(|slot| self.plugin_outlet(slot, Some(&key), cx))
            .collect();
        if children.is_empty() && (access == Access::Ready || !node_tools) {
            return None;
        }
        let status = match access {
            Access::Ready if self.session.is_none() => {
                self.tr("节点插件 · 已连接", "Node plugins · Connected")
            }
            Access::Ready => self.tr(
                "节点插件 · 访问权限已确认",
                "Node plugins · Access confirmed",
            ),
            Access::Syncing => self.tr("节点插件 · 权限未同步", "Node plugins · Access not synced"),
            Access::Offline => self.tr("节点插件 · 已断开", "Node plugins · Disconnected"),
        };
        Some(
            div()
                .flex()
                .flex_col()
                .min_w_0()
                .gap_1()
                .pt_2()
                .border_t_1()
                .border_color(self.palette.line)
                .child(self.text(status, 12., self.palette.muted))
                .children(children),
        )
    }
}
