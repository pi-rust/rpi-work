//! Optional controls for a verified, current capability snapshot. Tool definitions,
//! arguments and access requests stay on the host. No tool is called by this view.
use super::*;
use crate::shell::resource_settings::outlet_key;

// Bound per-row mounting to one desktop definition catalog page. Only allow the
// ASCII tool name grammar from work-plugin-api's UI manifest validation.
const MAX_TOOL_ROWS: usize = 128;
const MAX_NAME_BYTES: usize = 64;
const SLOTS: [UiSlot; 5] = [
    UiSlot::ToolRegistryActions,
    UiSlot::ToolRowBadges,
    UiSlot::ToolPermissionSections,
    UiSlot::ToolTestActions,
    UiSlot::ToolSchemaProviders,
];

#[derive(Default)]
pub(super) struct Extensions {
    pub(super) registry: Option<gpui::AnyElement>,
    pub(super) rows: Option<Div>,
    pub(super) definitions: Option<Div>,
    pub(super) permissions: Option<Div>,
}

struct Tools<'a> {
    key: String,
    items: Option<&'a [Value]>,
    details: bool,
    permissions: bool,
}

fn name(item: &Value) -> Option<&str> {
    item.as_str()
        .or_else(|| item["name"].as_str())
        .filter(|name| {
            !name.is_empty()
                && name.len() <= MAX_NAME_BYTES
                && name.bytes().any(|b| b.is_ascii_alphanumeric())
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
        })
}

impl Tools<'_> {
    fn rows(&self) -> Option<impl Iterator<Item = (usize, &str, String)>> {
        let items = self.items?;
        if !self.details
            || items.len() > MAX_TOOL_ROWS
            || items.iter().any(|item| name(item).is_none())
        {
            return None;
        }
        Some(items.iter().enumerate().filter_map(move |(index, item)| {
            let name = name(item)?;
            Some((index, name, outlet_key((&self.key, index, name))))
        }))
    }

    fn accepts(&self, slot: UiSlot, key: &str) -> bool {
        match slot {
            UiSlot::ToolRowBadges => self
                .rows()
                .is_some_and(|mut rows| rows.any(|(_, _, k)| k == key)),
            UiSlot::ToolPermissionSections => self.permissions && self.key == key,
            UiSlot::ToolRegistryActions | UiSlot::ToolTestActions | UiSlot::ToolSchemaProviders => {
                self.items.is_some() && self.key == key
            }
            _ => false,
        }
    }
}

impl Shell {
    fn observed_tools<'a>(&self, form: &'a Form) -> Option<Tools<'a>> {
        let view = &form.capabilities;
        let state = live_state(form)?;
        let (connection, observation) = view.observation.as_ref()?;
        let generation = state.generation.as_deref().filter(|s| !s.is_empty())?;
        if !view.visible
            || view.read.is_some()
            || view.confirming
            || view.confirm_access.is_some()
            || form.pending.is_some()
            || self.resource_settings.install_form.is_some()
            || self
                .resource_settings
                .configuration
                .pending
                .contains_key(&form.key())
            || state.readiness != NativeReadiness::Verified
            || state.actual.is_none()
            || !connection.same_connection(self.node.as_ref()?)
            || self.current_agent_session()? != form.session
            || self.navigation_node_key() != form.target.node
            || self.snapshot.projects.get(self.project?)?.id != form.target.project
        {
            return None;
        }
        Some(Tools {
            key: outlet_key(("tools", observation, generation, revision(state))),
            items: effective_tools(Some(state), view.active_tools.as_deref()),
            details: view.details,
            permissions: !view.access_failed
                && view
                    .access
                    .as_ref()
                    .is_some_and(|access| access_matches(form, access)),
        })
    }

    pub(in crate::shell) fn capability_tool_current(
        &self,
        slot: UiSlot,
        key: Option<&str>,
    ) -> bool {
        let Some(Editor::Session(form)) = &self.resource_settings.editor else {
            return false;
        };
        key.is_some_and(|key| {
            self.observed_tools(form)
                .is_some_and(|tools| tools.accepts(slot, key))
        })
    }

    pub(super) fn tool_extensions(&self, form: &Form, cx: &Context<Self>) -> Extensions {
        if !SLOTS.iter().any(|slot| self.has_plugin_slot(*slot)) {
            return Extensions::default();
        }
        let Some(tools) = self.observed_tools(form) else {
            return Extensions::default();
        };
        let outlet = |slot| {
            tools
                .accepts(slot, &tools.key)
                .then(|| self.plugin_outlet(slot, Some(&tools.key), cx))
                .flatten()
        };
        let schema = outlet(UiSlot::ToolSchemaProviders);
        let test = outlet(UiSlot::ToolTestActions);
        let definitions = (schema.is_some() || test.is_some()).then(|| {
            div()
                .flex()
                .flex_col()
                .gap_1()
                .min_w_0()
                .when_some(schema, |group, content| {
                    group
                        .child(self.text(
                            self.tr("工具定义", "Tool definitions"),
                            13.,
                            self.palette.text,
                        ))
                        .child(content)
                })
                .when_some(test, |group, content| {
                    group
                        .child(self.text(
                            self.tr("工具测试", "Tool testing"),
                            13.,
                            self.palette.text,
                        ))
                        .child(content)
                })
        });
        let permissions = outlet(UiSlot::ToolPermissionSections).map(|content| {
            div()
                .flex()
                .flex_col()
                .gap_1()
                .min_w_0()
                .child(self.text(
                    self.tr("插件提供的权限信息", "Permission information from plugins"),
                    12.,
                    self.palette.muted,
                ))
                .child(content)
        });
        let mut rows = None;
        if self.has_plugin_slot(UiSlot::ToolRowBadges)
            && let Some(items) = tools.rows()
        {
            let mut list = div().flex().flex_col().min_w_0().gap_1();
            let mut visible = false;
            for (index, name, key) in items {
                let badge = self.plugin_outlet(UiSlot::ToolRowBadges, Some(&key), cx);
                visible |= badge.is_some();
                list = list.child(
                    div()
                        .id(("capability-tool", index))
                        .min_w_0()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_1()
                        .child(
                            self.text(name.to_owned(), 13., self.palette.text)
                                .min_w_0()
                                .truncate(),
                        )
                        .children(badge),
                );
            }
            rows = visible.then(|| {
                div()
                    .child(self.text(self.tr("可用工具", "Tools"), 13., self.palette.muted))
                    .child(list)
            });
        }
        Extensions {
            registry: outlet(UiSlot::ToolRegistryActions),
            definitions,
            permissions,
            rows,
        }
    }
}

#[test]
fn row_actions_are_scoped_to_the_report_and_reject_ambiguous_data() {
    let items = [
        Value::from("read"),
        serde_json::json!({"name":"write","schema":"private"}),
    ];
    let mut tools = Tools {
        key: "original".into(),
        items: Some(&items),
        details: true,
        permissions: false,
    };
    let keys: Vec<_> = tools.rows().unwrap().map(|(_, _, key)| key).collect();
    assert_ne!(keys[0], keys[1]);
    assert!(
        keys.iter()
            .all(|key| key.bytes().all(|b| b.is_ascii_hexdigit()))
    );
    assert!(tools.accepts(UiSlot::ToolRowBadges, &keys[0]));
    assert!(!tools.accepts(UiSlot::ToolPermissionSections, "original"));
    tools.details = false;
    assert!(!tools.accepts(UiSlot::ToolRowBadges, &keys[0]));
    tools.details = true;
    tools.key = "refreshed".into();
    assert!(!tools.accepts(UiSlot::ToolRowBadges, &keys[0]));
    let oversized = vec![Value::from("read"); MAX_TOOL_ROWS + 1];
    tools.items = Some(&oversized);
    assert!(tools.rows().is_none());
    for invalid in [
        Value::Null,
        Value::from(""),
        Value::from("a/b"),
        Value::from(".."),
        Value::from("rm\ncommand"),
        Value::from("x".repeat(MAX_NAME_BYTES + 1)),
    ] {
        assert!(name(&invalid).is_none());
    }
}

#[cfg(all(test, feature = "ui-tests"))]
#[path = "agent_tool_outlets_tests.rs"]
mod tests;
