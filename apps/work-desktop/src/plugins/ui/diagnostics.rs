//! Read-only registration diagnostics. Do not mount a component or read any payload.
use super::{Contribution, HOST_SLOT_OWNER, Key, Shell, UiAction, UiSlot};
use serde_json::{Value, json};
use work_host::plugins::Record;
use work_plugin_api::{
    UiScope, canonical_plugin_id,
    slots::{HOST_SLOTS, SlotContribution, SlotOperation},
};

struct SlotEntry<'a> {
    id: &'a str,
    slot: UiSlot,
    scope: UiScope,
    state: &'static str,
    granted: Option<bool>,
}

impl Shell {
    pub(in crate::shell) fn desktop_plugin_slots(
        &self,
        plugin: Option<&str>,
    ) -> Result<Value, String> {
        let slots = UiSlot::ALL.iter().map(|slot| json!({
            "slot":slot.wire_name(), "panel":slot.is_panel(), "runAction":slot.is_contextual(),
            "decoration":slot.is_decoration(),"liveItems":slot.supports_live_items(),"component":slot.supports_component(),
        })).collect::<Vec<_>>();
        let host = HOST_SLOTS
            .iter()
            .map(|(name, key)| json!({"slot":name,"keyKind":key}))
            .collect::<Vec<_>>();
        let mut result = json!({"version":super::super::HOST_VERSION,"slots":slots,"owner":HOST_SLOT_OWNER,"hostSlots":host});
        if let Some(plugin) = plugin {
            let catalog = &self.desktop_plugins;
            let record = catalog
                .archives
                .records()
                .iter()
                .find(|r| r.manifest.id == plugin)
                .ok_or("Unknown installed plugin")?;
            let entries = self
                .slot_entries(record)
                .map(|entry| {
                    json!({
                        "id":entry.id,"slot":entry.slot,"scope":entry.scope,"state":entry.state,"granted":entry.granted
                    })
                })
                .collect::<Vec<_>>();
            result["contributions"] = Value::Array(entries);
            result["workerAction"] = json!({"state":self.worker_action_state(plugin),"lastReceipt":self.worker_action_receipt(plugin)});
            if let Some(count) = self.tracked_worker_action_count(plugin) {
                result["workerAction"]["pending"] = json!(count);
            }
            result["placements"] = Value::Array(
                record
                    .manifest
                    .slots
                    .contributions
                    .iter()
                    .map(|item| {
                        let state = if !record.enabled {
                            "disabled"
                        } else {
                            self.placement_state(plugin, item)
                        };
                        json!({"id":item.id,"target":item.target,"state":state})
                    })
                    .collect(),
            );
        }
        Ok(result)
    }

    fn slot_entries<'a>(&'a self, record: &'a Record) -> impl Iterator<Item = SlotEntry<'a>> {
        let plugin = &record.manifest.id;
        let catalog = &self.desktop_plugins;
        record
            .manifest
            .contributions
            .iter()
            .filter_map(move |item| {
                let Contribution::Ui {
                    id,
                    slot,
                    scope,
                    action,
                    ..
                } = item
                else {
                    return None;
                };
                let key = Key {
                    plugin: plugin.to_owned(),
                    contribution: id.clone(),
                };
                let grant = match action {
                    Some(UiAction::RunAction { .. }) => Some(work_plugin_api::TAKE_UI_ACTION),
                    Some(UiAction::RunCommand { .. }) => Some(work_plugin_api::TAKE_SLASH_COMMAND),
                    _ => None,
                };
                let worker = matches!(action, Some(UiAction::RunWorker {}));
                let granted = if worker {
                    Some(
                        record.inspector_grants.contains("background.run")
                            && work_plugin_api::host_permission(
                                work_plugin_api::Background::RECEIVE_UI_ACTION,
                            )
                            .is_some_and(|name| record.inspector_grants.contains(&name)),
                    )
                } else {
                    grant.map(|name| record.inspector_grants.contains(name))
                };
                let state = if !record.enabled {
                    "disabled"
                } else if catalog.preferences.is_hidden(plugin, id)
                    || (*slot != UiSlot::SettingsSections && catalog.ui_hidden(plugin))
                {
                    "hidden"
                } else if catalog.entry(&key, *slot).is_none() {
                    "inactive"
                } else if self.plugin_binding(*scope).is_none() {
                    "scopeUnavailable"
                } else if self.plugin_binding(*scope).is_some_and(|binding| {
                    self.live_presentation(&key, &binding)
                        .is_some_and(|item| !item.visible)
                }) {
                    "hiddenByPanel"
                } else if self.plugin_ui.closed_tabs.contains(&key) {
                    "closed"
                } else if granted == Some(false) {
                    "grantRequired"
                } else if worker {
                    self.worker_action_state(plugin)
                } else if let Some(
                    UiAction::RunAction { target }
                    | UiAction::OpenPanel { target }
                    | UiAction::RunCommand { target },
                ) = action
                    && self
                        .resolve_panel_target(plugin.to_owned(), target.clone())
                        .is_none()
                {
                    "targetUnavailable"
                } else {
                    "eligible"
                };
                Some(SlotEntry {
                    id,
                    slot: *slot,
                    scope: *scope,
                    state,
                    granted,
                })
            })
    }

    // Eligibility is not evidence of a mount. Only count existing roots and
    // inspect the selected document for this registration and scope.
    fn slot_mount(&self, key: &Key, slot: UiSlot) -> &'static str {
        let frame = self.desktop_plugins.nested.0.borrow();
        if frame
            .roots
            .iter()
            .any(|(root, mount)| root.component == *key && frame.resolver.is_mounted(*mount))
        {
            return self.tr("根组件已挂载", "Root mounted");
        }
        if !slot.is_panel() {
            return self.tr("按需显示", "Rendered on demand");
        }
        let document = self.plugin_ui.document(slot).filter(|doc| {
            doc.surface.key == *key
                && doc.revision == self.desktop_plugins.archives.revision
                && self.plugin_ui.surface(slot) == Some(&doc.surface)
                && (doc.surface.binding.follows_session()
                    || doc.navigation == self.navigation_revision)
                && self.plugin_surface(&doc.surface, slot).is_some()
        });
        let Some(document) = document else {
            return self.tr("未挂载", "Not mounted");
        };
        match &document.result {
            None => self.tr("加载中", "Loading"),
            Some(Err(_)) => self.tr("加载失败", "Load failed"),
            Some(Ok(Some(super::Document::Interactive(panel)))) if panel.error.is_some() => {
                self.tr("面板出错", "Panel error")
            }
            Some(Ok(_)) => self.tr("面板已加载", "Panel loaded"),
        }
    }

    fn slot_state_label(&self, state: &str) -> &'static str {
        match state {
            "disabled" => self.tr("已停用", "Disabled"),
            "hidden" => self.tr("已隐藏", "Hidden"),
            "inactive" => self.tr("未激活", "Inactive"),
            "scopeUnavailable" => self.tr("作用域不可用", "Scope unavailable"),
            "hiddenByPanel" => self.tr("面板已隐藏入口", "Hidden by panel"),
            "closed" => self.tr("已关闭", "Closed"),
            "grantRequired" => self.tr("需要授权", "Grant required"),
            "targetUnavailable" => self.tr("目标不可用", "Target unavailable"),
            "workerStopped" => self.tr("项目后台未启动", "Project worker stopped"),
            "workerInactive" => self.tr("后台绑定已失效", "Worker binding inactive"),
            "workerNotSubscribed" => self.tr("后台未订阅操作", "Worker not subscribed"),
            "workerBusy" => self.tr("正在处理点击", "Click pending"),
            "workerQueueFull" => self.tr("后台队列已满", "Worker queue full"),
            "eligible" => self.tr("可用", "Eligible"),
            "unknownSlot" => self.tr("未知槽位", "Unknown slot"),
            "keyMismatch" => self.tr("槽位键不匹配", "Slot key mismatch"),
            "ownerUnavailable" => self.tr("槽位提供方不可用", "Owner unavailable"),
            "cycle" => self.tr("循环引用", "Cycle"),
            "replaced" => self.tr("已被替换", "Replaced"),
            "lowerPriority" => self.tr("优先级较低", "Lower priority"),
            _ => self.tr("未知状态", "Unknown state"),
        }
    }

    pub(in crate::shell) fn plugin_debug_rows(&self, record: &Record) -> Vec<String> {
        let manifest = &record.manifest;
        let mut rows = Vec::new();
        for entry in self.slot_entries(record) {
            let key = Key {
                plugin: manifest.id.clone(),
                contribution: entry.id.into(),
            };
            let registered = if self.desktop_plugins.entry(&key, entry.slot).is_some() {
                self.tr("已注册", "Registered")
            } else {
                self.tr("未注册", "Not registered")
            };
            let grant = match entry.granted {
                Some(true) => self.tr("动作已授权", "Action granted"),
                Some(false) => self.tr("动作未授权", "Action not granted"),
                None => self.tr("无动作授权要求", "No action grant required"),
            };
            rows.push(format!(
                "{} / {} · {} · {} · {} · {}",
                entry.slot.wire_name(),
                entry.id,
                registered,
                self.slot_state_label(entry.state),
                grant,
                self.slot_mount(&key, entry.slot)
            ));
        }
        for declaration in &manifest.slots.declarations {
            let key = Key {
                plugin: manifest.id.clone(),
                contribution: declaration.component.clone(),
            };
            rows.push(format!(
                "{} / {} · {} · {}",
                self.tr("声明槽位", "Declared slot"),
                declaration.id,
                declaration.component,
                self.slot_mount(&key, UiSlot::NestedComponents)
            ));
        }
        for placement in &manifest.slots.contributions {
            let state = if record.enabled {
                self.placement_state(&manifest.id, placement)
            } else {
                "disabled"
            };
            rows.push(format!(
                "{} → {} / {} · {}",
                placement.id,
                placement.target.owner,
                placement.target.slot,
                self.slot_state_label(state)
            ));
        }
        rows
    }

    fn placement_state(&self, plugin: &str, item: &SlotContribution) -> &'static str {
        let owner = canonical_plugin_id(&item.target.owner);
        let frame = self.desktop_plugins.nested.0.borrow();
        let name = &item.target.slot;
        if owner == HOST_SLOT_OWNER {
            let Some((_, key)) = HOST_SLOTS.iter().find(|(slot, _)| slot == name) else {
                return "unknownSlot";
            };
            if item.key.is_some() != key.is_some() {
                return "keyMismatch";
            }
        }
        let Some((_, manifest)) = frame
            .registrations
            .iter()
            .find(|(id, _)| canonical_plugin_id(id) == owner)
            .map(|(_, pair)| pair)
        else {
            return "ownerUnavailable";
        };
        let Some(declaration) = manifest.declarations.iter().find(|slot| slot.id == *name) else {
            return "unknownSlot";
        };
        let eligible = |id: &str, component: &str| {
            let key = Key {
                plugin: id.to_owned(),
                contribution: component.to_owned(),
            };
            self.desktop_plugins.entry(&key,UiSlot::NestedComponents).is_some_and(|entry|matches!(entry.view,Contribution::Ui{scope,..} if self.plugin_binding(*scope).is_some()))
        };
        if !eligible(plugin, &item.component) {
            return "inactive";
        }
        // Resolve against a private root. Live mount IDs and visibility sets must
        // never be changed by inspection. Dynamic keys still require a matching UI.
        let mut resolver = work_plugin_api::slots::SlotResolver::default();
        for (id, (_, spec)) in &frame.registrations {
            if resolver.set_plugin(id, spec.clone()).is_err() {
                return "inactive";
            }
        }
        let Ok(root) = resolver.mount_root(work_plugin_api::slots::SlotComponentId {
            plugin: owner.to_owned(),
            component: declaration.component.clone(),
        }) else {
            return "inactive";
        };
        let Ok(resolved) = resolver.resolve_filtered(root, name, item.key.as_deref(), eligible)
        else {
            return "inactive";
        };
        let matches = |candidate: &work_plugin_api::slots::SlotPlacement| {
            candidate.contribution.plugin == canonical_plugin_id(plugin)
                && candidate.contribution.id == item.id
        };
        if resolved
            .cycles
            .iter()
            .any(|id| id.plugin == canonical_plugin_id(plugin) && id.id == item.id)
        {
            return "cycle";
        }
        if item.operation == SlotOperation::Wrap && resolved.wrappers.iter().any(matches) {
            return "eligible";
        }
        match resolved.content {
            work_plugin_api::slots::SlotContent::Replace(selected) if !matches(&selected) => {
                "replaced"
            }
            work_plugin_api::slots::SlotContent::Add(list) if !list.iter().any(matches) => {
                "lowerPriority"
            }
            _ => "eligible",
        }
    }
}
