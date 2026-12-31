//! Show only confirmed grants. Keep plugin content outside the invitation
//! editor, QR codes, permission changes and native revoke controls.
use super::{Context, Div, Invitations, Shell, div, unix_seconds};
use crate::data::{SessionItem, sharing_invitations::IssuedDevice};
use gpui::{SharedString, prelude::*};
use work_core::api::InvitationTarget;
use work_plugin_api::UiSlot;

fn current_member(device: &IssuedDevice, now: u64) -> bool {
    !device.id.trim().is_empty()
        && device.expires_at.is_none_or(|expiry| expiry > now)
        && device.scope.as_ref().is_none_or(|scope| scope.valid())
}

fn shares_session(device: &IssuedDevice, session: &SessionItem) -> bool {
    // Legacy grants don't carry a verifiable session selection.
    device
        .scope
        .as_ref()
        .is_some_and(|scope| match &scope.target {
            InvitationTarget::All => true,
            InvitationTarget::Projects(ids) => ids.contains(&session.project_id),
            InvitationTarget::Sessions(ids) => ids.contains(&session.id),
        })
}

impl Shell {
    fn current_share_list<'a>(&self, inv: &'a Invitations) -> Option<&'a super::InvitationList> {
        let owner = inv.list_owner.as_ref()?;
        (self.collaboration_settings_open()
            && self.node_share.open
            && inv.visible
            && !inv.busy()
            && inv.error.is_none()
            && inv.created.is_none()
            && inv.editor.device.is_none()
            && !self.local_node_unavailable()
            && owner.is_local()
            && self.node.as_ref()?.same_connection(owner))
        .then_some(inv.list.as_ref()?)
    }

    fn shared_session(&self) -> Option<&SessionItem> {
        let session = self.snapshot.sessions.get(self.session?)?;
        (self.collaboration_session_ready()
            && !session.project_id.is_empty()
            && self
                .snapshot
                .registered_projects()
                .any(|(_, p)| p.id == session.project_id))
        .then_some(session)
    }

    fn member_key(&self, device: &IssuedDevice) -> String {
        self.collaboration_outlet_key(("member", &device.id, device.revision))
    }

    pub(in crate::shell) fn share_outlet_current(&self, slot: UiSlot, key: &str) -> bool {
        let Some(list) = self
            .node_share
            .invitations
            .as_ref()
            .and_then(|inv| self.current_share_list(inv))
        else {
            return false;
        };
        let now = unix_seconds();
        let mut devices = list.devices.iter().filter(|d| current_member(d, now));
        if slot == UiSlot::CollaborationMemberActions {
            return devices.any(|d| self.member_key(d) == key);
        }
        self.shared_session().is_some_and(|session| {
            (slot == UiSlot::CollaborationSessionActions
                || (slot == UiSlot::CollaborationActivityItems && session.activity.is_some()))
                && self.collaboration_outlet_key(("shared", &session.id)) == key
                && devices.any(|d| shares_session(d, session))
        })
    }

    pub(super) fn share_outlets(&self, inv: &Invitations, cx: &Context<Self>) -> Option<Div> {
        let members = self.has_plugin_slot(UiSlot::CollaborationMemberActions);
        if !members
            && !self.has_plugin_slot(UiSlot::CollaborationSessionActions)
            && !self.has_plugin_slot(UiSlot::CollaborationActivityItems)
        {
            return None;
        }
        let list = self.current_share_list(inv)?;
        let now = unix_seconds();
        let mut devices = list
            .devices
            .iter()
            .filter(|device| current_member(device, now));
        let mut rows = Vec::new();
        if members {
            for (index, device) in list
                .devices
                .iter()
                .enumerate()
                .filter(|(_, device)| current_member(device, now))
            {
                let key = self.member_key(device);
                if let Some(actions) =
                    self.plugin_outlet(UiSlot::CollaborationMemberActions, Some(&key), cx)
                {
                    // Use the position in the native list, even if earlier grants
                    // expired. Scope duplicate controls to an anonymous parent.
                    rows.push(
                        div()
                            .id(SharedString::from(key))
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .min_w_0()
                            .child(
                                self.text(
                                    format!("{} {}", self.tr("设备", "Device"), index + 1),
                                    13.,
                                    self.palette.text,
                                )
                                .flex_1()
                                .min_w_0()
                                .truncate(),
                            )
                            .child(actions)
                            .into_any_element(),
                    );
                }
            }
        }
        if let Some(session) = self
            .shared_session()
            .filter(|s| devices.any(|d| shares_session(d, s)))
        {
            let key = self.collaboration_outlet_key(("shared", &session.id));
            let actions = self.plugin_outlet(UiSlot::CollaborationSessionActions, Some(&key), cx);
            let activity = session.activity.and_then(|_| {
                self.plugin_outlet(UiSlot::CollaborationActivityItems, Some(&key), cx)
            });
            if actions.is_some() || activity.is_some() {
                rows.push(
                    self.text(
                        self.tr("当前共享会话", "Current shared conversation"),
                        13.,
                        self.palette.text,
                    )
                    .into_any_element(),
                );
                rows.extend(actions);
                rows.extend(activity);
            }
        }
        (!rows.is_empty()).then(|| {
            div()
                .flex()
                .flex_col()
                .min_w_0()
                .gap_2()
                .pt_2()
                .border_t_1()
                .border_color(self.palette.line)
                .child(self.text(
                    self.tr("协作插件", "Collaboration plugins"),
                    12.,
                    self.palette.muted,
                ))
                .children(rows)
        })
    }
}

#[cfg(all(test, feature = "ui-tests"))]
#[path = "outlet_tests.rs"]
mod tests;
