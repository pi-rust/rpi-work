use serde_json::{Value, json};
use work_plugin_api::{
    Contribution, Manifest, UiAction, UiField, UiIcon, UiMetric, UiScope, UiSlot,
};

const HOST: &str = "0.1.34";

fn manifest(schema_version: u32, contributions: Vec<Value>) -> Manifest {
    serde_json::from_value(json!({
        "schemaVersion": schema_version,
        "id": "example.desktop",
        "name": "Desktop example",
        "version": "1.0.0",
        "engines": { "work": "^0.1.34" },
        "contributions": contributions,
    }))
    .unwrap()
}

fn ui(id: &str, slot: &str, mut details: Value) -> Value {
    let fields = details.as_object_mut().unwrap();
    fields.insert("type".into(), json!("ui"));
    fields.insert("id".into(), json!(id));
    fields.insert("slot".into(), json!(slot));
    fields.insert("title".into(), json!("Example"));
    details
}

#[test]
fn v2_wire_names_and_defaults() {
    for (slot, key) in [
        (UiSlot::HomeCards, "home.cards"),
        (UiSlot::SidebarEntries, "sidebar.entries"),
        (UiSlot::SidebarRailActions, "sidebar.rail.actions"),
        (UiSlot::SidebarFooterActions, "sidebar.footer.actions"),
        (
            UiSlot::ConversationMessageActions,
            "conversation.message.actions",
        ),
        (UiSlot::ConversationTurnAfter, "conversation.turn.after"),
        (UiSlot::ConversationToolResult, "conversation.tool.result"),
        (UiSlot::InspectorTabs, "inspector.tabs"),
        (UiSlot::SidebarTabs, "sidebar.tabs"),
        (UiSlot::ComposerActions, "composer.actions"),
        (UiSlot::ComposerFooterItems, "composer.footer.items"),
        (UiSlot::SettingsMenuItems, "settings.menu.items"),
        (UiSlot::SettingsSections, "settings.sections"),
    ] {
        assert_eq!(serde_json::to_value(slot).unwrap(), json!(key));
        assert_eq!(serde_json::from_value::<UiSlot>(json!(key)).unwrap(), slot);
    }
    assert_eq!(serde_json::to_value(UiScope::Project).unwrap(), "project");
    assert_eq!(
        serde_json::to_value(UiMetric::InputTokens).unwrap(),
        "inputTokens"
    );
    assert_eq!(
        serde_json::to_value(UiMetric::OutputTokens).unwrap(),
        "outputTokens"
    );
    assert_eq!(
        serde_json::to_value(UiMetric::ContextPercent).unwrap(),
        "contextPercent"
    );
    let card = ui("welcome", "home.cards", json!({}));
    let contribution = serde_json::from_value::<Contribution>(card).unwrap();
    let Contribution::Ui {
        slot,
        scope,
        order,
        text,
        metric,
        tool,
        action,
        fields,
        ..
    } = &contribution
    else {
        panic!("expected a UI contribution");
    };
    assert_eq!(
        (*slot, *scope, *order),
        (UiSlot::HomeCards, UiScope::Device, 0)
    );
    assert!(text.is_none() && metric.is_none() && tool.is_none() && action.is_none());
    assert!(fields.is_empty());
    let wire = serde_json::to_value(contribution).unwrap();
    assert_eq!(wire["type"], "ui");
    assert_eq!(wire["scope"], "device");
    assert_eq!(
        serde_json::to_value(UiAction::CopyMessage {}).unwrap(),
        json!({"type": "copyMessage"})
    );
    assert!(
        serde_json::from_value::<UiAction>(json!({"type": "copyMessage", "text": "extra"}))
            .is_err()
    );
    assert!(
        serde_json::from_value::<UiField>(
            json!({"type": "toggle", "id": "quiet", "label": "Quiet", "default": "false"})
        )
        .is_err()
    );
}

#[test]
fn rail_icon_opens_a_panel_in_its_scope() {
    let panel = ui("jobs", "inspector.tabs", json!({"scope": "project"}));
    let mut rail = ui(
        "jobs-entry",
        "sidebar.rail.actions",
        json!({"scope": "project", "icon": "clock", "action": {"type": "openPanel", "target": "jobs"}}),
    );
    let usage = json!({
        "type": "ui", "id": "usage-entry", "slot": "sidebar.rail.actions",
        "icon": "chartColumn", "scope": "device", "title": "Token 用量",
        "action": {"type": "openPanel", "target": "usage"}
    });
    let archive = manifest(
        2,
        vec![
            rail.clone(),
            usage,
            panel.clone(),
            ui("usage", "inspector.tabs", json!({})),
        ],
    );
    archive.validate(HOST).unwrap();
    for (item, (expected, wire)) in archive.contributions.iter().zip([
        (UiIcon::Clock, "clock"),
        (UiIcon::ChartColumn, "chartColumn"),
    ]) {
        let Contribution::Ui { icon, .. } = item else {
            panic!("expected rail action")
        };
        assert_eq!(*icon, Some(expected));
        assert_eq!(serde_json::to_value(item).unwrap()["icon"], wire);
    }

    let left_panel = ui("jobs-left", "sidebar.tabs", json!({"scope": "project"}));
    let left_rail = ui(
        "jobs-left-entry",
        "sidebar.rail.actions",
        json!({
            "scope": "project", "icon": "clock",
            "action": {"type": "openPanel", "target": "jobs-left"}
        }),
    );
    let mut wrong_scope = left_rail.clone();
    wrong_scope["scope"] = json!("device");
    assert!(
        manifest(2, vec![wrong_scope, left_panel.clone()])
            .validate(HOST)
            .is_err()
    );
    let mut wrong_slot = left_rail.clone();
    wrong_slot["slot"] = json!("browser.toolbar");
    assert!(
        manifest(2, vec![wrong_slot, left_panel.clone()])
            .validate(HOST)
            .is_err()
    );
    manifest(2, vec![left_rail, left_panel])
        .validate(HOST)
        .unwrap();

    for invalid in ["unknown", "chart-column", "ChartColumn"] {
        let mut unsupported = rail.clone();
        unsupported["icon"] = json!(invalid);
        assert!(serde_json::from_value::<Contribution>(unsupported).is_err());
    }

    let mut wrong_scope = rail.clone();
    wrong_scope["scope"] = json!("device");
    assert!(
        manifest(2, vec![wrong_scope, panel.clone()])
            .validate(HOST)
            .is_err()
    );

    let mut unsupported_action = rail.clone();
    unsupported_action["action"] = json!({"type": "copyText", "text": "jobs"});
    assert!(
        manifest(2, vec![unsupported_action])
            .validate(HOST)
            .is_err()
    );

    let mut text_entry = rail.clone();
    text_entry["slot"] = json!("sidebar.entries");
    assert!(
        manifest(2, vec![text_entry, panel.clone()])
            .validate(HOST)
            .is_err()
    );

    rail.as_object_mut().unwrap().remove("icon");
    assert!(manifest(2, vec![rail, panel]).validate(HOST).is_err());
}

#[test]
fn composer_icon_is_optional_and_cannot_hide_metrics_or_captions() {
    let panel = ui("flow", "inspector.tabs", json!({"scope":"session"}));
    let mut button = ui(
        "entry",
        "composer.actions",
        json!({"scope":"session","action":{"type":"openPanel","target":"flow"}}),
    );
    manifest(2, vec![button.clone(), panel.clone()])
        .validate(HOST)
        .unwrap();
    button["icon"] = json!("workflow");
    let package = manifest(2, vec![button.clone(), panel.clone()]);
    package.validate(HOST).unwrap();
    assert_eq!(
        serde_json::to_value(&package.contributions[0]).unwrap()["icon"],
        "workflow"
    );
    for (field, value) in [
        ("text", "caption"),
        ("metric", "inputTokens"),
        ("slot", "sidebar.entries"),
    ] {
        let mut bad = button.clone();
        bad[field] = json!(value);
        assert!(
            manifest(2, vec![bad, panel.clone()])
                .validate(HOST)
                .is_err()
        );
    }
}

#[test]
fn footer_icons_require_an_action_and_leave_plain_metrics_available() {
    let panel = ui("trace", "inspector.tabs", json!({"scope":"session"}));
    let mut button = ui(
        "entry",
        "composer.footer.items",
        json!({"scope":"session", "icon":"workflow", "action":{"type":"openPanel","target":"trace"}}),
    );
    let metric = ui(
        "tokens",
        "composer.footer.items",
        json!({"scope":"session", "metric":"inputTokens"}),
    );
    manifest(2, vec![button.clone(), panel.clone(), metric])
        .validate(HOST)
        .unwrap();
    for (field, value) in [
        ("text", "caption"),
        ("metric", "inputTokens"),
        ("scope", "device"),
    ] {
        let mut bad = button.clone();
        bad[field] = json!(value);
        assert!(
            manifest(2, vec![bad, panel.clone()])
                .validate(HOST)
                .is_err()
        );
    }
    button.as_object_mut().unwrap().remove("action");
    assert!(manifest(2, vec![button, panel]).validate(HOST).is_err());
}

#[test]
fn v1_wire_and_limits_are_preserved() {
    let prompts: Vec<_> = (0..9)
        .map(|index| {
            json!({ "type": "promptTemplate", "id": format!("p{index}"),
                "command": format!("p{index}"), "label": "Prompt", "text": "Do something" })
        })
        .collect();
    let legacy = manifest(1, prompts[..8].to_vec());
    legacy.validate(HOST).unwrap();
    assert_eq!(
        serde_json::to_value(&legacy.contributions).unwrap(),
        json!(prompts[..8])
    );
    assert!(manifest(1, prompts.clone()).validate(HOST).is_err());
    manifest(2, prompts).validate(HOST).unwrap();

    let cards: Vec<_> = (0..33)
        .map(|index| ui(&format!("card-{index}"), "home.cards", json!({})))
        .collect();
    assert!(manifest(1, cards[..1].to_vec()).validate(HOST).is_err());
    assert!(manifest(3, cards[..1].to_vec()).validate(HOST).is_err());
    manifest(2, cards[..32].to_vec()).validate(HOST).unwrap();
    assert!(manifest(2, cards).validate(HOST).is_err());
}

#[test]
fn rejects_invalid_slot_scope_tool_and_action_combinations() {
    let invalid = [
        ("sidebar.entries", json!({})),
        ("sidebar.footer.actions", json!({})),
        ("conversation.message.actions", json!({"scope": "session"})),
        ("composer.actions", json!({})),
        ("settings.menu.items", json!({})),
        (
            "settings.menu.items",
            json!({"action": {"type": "insertDraft", "text": "Draft"}}),
        ),
        (
            "conversation.message.actions",
            json!({"action": {"type": "copyMessage"}}),
        ),
        ("conversation.turn.after", json!({"scope": "project"})),
        ("conversation.tool.result", json!({"tool": "read"})),
        ("conversation.tool.result", json!({"scope": "session"})),
        (
            "conversation.tool.result",
            json!({"scope": "session", "tool": "read*"}),
        ),
        (
            "conversation.turn.after",
            json!({"scope": "session", "tool": "read"}),
        ),
        (
            "composer.footer.items",
            json!({"scope": "project", "metric": "contextPercent"}),
        ),
        (
            "composer.actions",
            json!({"scope": "session", "action": {"type": "copyMessage"}}),
        ),
    ];
    for (slot, details) in invalid {
        let item = ui("invalid", slot, details);
        assert!(
            manifest(2, vec![item.clone()]).validate(HOST).is_err(),
            "accepted {item}"
        );
    }

    manifest(
        2,
        vec![
            ui(
                "copy",
                "conversation.message.actions",
                json!({"scope": "session", "action": {"type": "copyMessage"}}),
            ),
            ui(
                "turn",
                "conversation.turn.after",
                json!({"scope": "session", "metric": "outputTokens"}),
            ),
            ui(
                "tool",
                "conversation.tool.result",
                json!({"scope": "session", "tool": "mcp__Example_tool"}),
            ),
            ui(
                "usage",
                "composer.footer.items",
                json!({"scope": "session", "metric": "contextPercent"}),
            ),
        ],
    )
    .validate(HOST)
    .unwrap();
}

#[test]
fn action_targets_use_the_correct_slot_and_equal_or_broader_scope() {
    for (action_type, target_slot) in [
        ("openPanel", "inspector.tabs"),
        ("openSettings", "settings.sections"),
    ] {
        for (origin_rank, origin) in ["device", "project", "session"].into_iter().enumerate() {
            let opener = ui(
                "entry",
                "settings.menu.items",
                json!({
                    "scope": origin, "action": {"type": action_type, "target": "surface"}
                }),
            );
            for (target_rank, target) in ["device", "project", "session"].into_iter().enumerate() {
                let surface = ui("surface", target_slot, json!({"scope": target}));
                assert_eq!(
                    manifest(2, vec![opener.clone(), surface])
                        .validate(HOST)
                        .is_ok(),
                    target_rank <= origin_rank,
                    "{origin} {action_type} to {target}",
                );
            }
            let wrong_surface = ui("surface", "home.cards", json!({}));
            assert!(
                manifest(2, vec![opener.clone(), wrong_surface])
                    .validate(HOST)
                    .is_err()
            );
            let legacy_surface = json!({ "type": "settingsPanel", "id": "surface",
                "title": "Legacy", "fields": [{"label": "Help", "text": "Instructions"}] });
            assert!(
                manifest(2, vec![opener.clone(), legacy_surface])
                    .validate(HOST)
                    .is_err()
            );
            assert!(manifest(2, vec![opener]).validate(HOST).is_err());
        }
    }
}

#[test]
fn validates_plain_form_fields_and_stable_unique_ids() {
    let toggle = json!({"type": "toggle", "id": "quiet", "label": "Quiet", "default": false});
    let choice = json!({"type": "choice", "id": "mode", "label": "Mode",
        "options": ["Fast", "Detailed"], "default": "Detailed"});
    let section = ui(
        "preferences",
        "settings.sections",
        json!({"fields": [toggle, choice]}),
    );
    let form = manifest(2, vec![section.clone()]);
    form.validate(HOST).unwrap();
    assert_eq!(
        serde_json::to_value(&form.contributions[0]).unwrap()["fields"],
        section["fields"]
    );

    let fields = section["fields"].clone();
    assert!(
        manifest(2, vec![ui("card", "home.cards", json!({"fields": fields}))])
            .validate(HOST)
            .is_err()
    );
    assert!(
        manifest(2, vec![section.clone(), section.clone()])
            .validate(HOST)
            .is_err()
    );
    let mut invalid_id = section.clone();
    invalid_id["id"] = json!("../preferences");
    assert!(manifest(2, vec![invalid_id]).validate(HOST).is_err());
    for (key, invalid) in [
        ("id", json!("quiet")),
        ("id", json!("Mode")),
        ("label", json!("\nMode")),
        ("options", json!(["Detailed", "Detailed"])),
        ("options", json!(["   ", "Detailed"])),
        (
            "options",
            json!(["Detailed", "a", "b", "c", "d", "e", "f", "g", "h"]),
        ),
        ("default", json!("Missing")),
    ] {
        let mut item = section.clone();
        item["fields"][1][key] = invalid;
        assert!(
            manifest(2, vec![item.clone()]).validate(HOST).is_err(),
            "accepted {item}"
        );
    }
    let too_many_fields: Vec<_> = (0..9)
        .map(|index| json!({"type": "toggle", "id": format!("toggle-{index}"), "label": "Toggle", "default": true}))
        .collect();
    assert!(
        manifest(
            2,
            vec![ui(
                "form",
                "settings.sections",
                json!({"fields": too_many_fields})
            )]
        )
        .validate(HOST)
        .is_err()
    );
}

#[test]
fn bounds_title_body_and_action_text() {
    let card = ui(
        "card",
        "home.cards",
        json!({"text": "Body\nline", "action": {"type": "copyText", "text": "Copy\tthis"}}),
    );
    manifest(2, vec![card.clone()]).validate(HOST).unwrap();
    for (key, invalid) in [
        ("title", json!("Two\nlines")),
        ("title", json!("x".repeat(121))),
        ("text", json!("\u{0000}")),
        ("text", json!("x".repeat(2049))),
        ("action", json!({"type": "copyText", "text": " "})),
        (
            "action",
            json!({"type": "insertDraft", "text": "x".repeat(4097)}),
        ),
    ] {
        let mut item = card.clone();
        item[key] = invalid;
        assert!(
            manifest(2, vec![item]).validate(HOST).is_err(),
            "accepted invalid {key}"
        );
    }
}

#[test]
fn requires_conditions_to_reference_own_settings_toggle() {
    let field = ui(
        "settings",
        "settings.sections",
        json!({"fields": [
            {"type": "toggle", "id": "show", "label": "Show", "default": true}
        ]}),
    );
    let mut card = ui(
        "card",
        "home.cards",
        json!({
            "when": {"section": "settings", "field": "show", "equals": true}
        }),
    );
    manifest(2, vec![field.clone(), card.clone()])
        .validate(HOST)
        .unwrap();
    card["when"]["field"] = json!("missing");
    assert!(manifest(2, vec![field, card]).validate(HOST).is_err());
}

#[test]
fn validates_native_dependencies_and_resources_that_provide_them() {
    let mut plugin = manifest(2, vec![]);
    assert!(plugin.validate(HOST).is_err());
    plugin.dependencies = serde_json::from_value(json!([
        {"kind": "skill", "name": "review-kit", "version": "^1.0"},
        {"kind": "package", "name": "review-kit", "version": "~2.4"},
        {"kind": "extension", "name": "review_helper", "version": "=3.0.0", "sha256": "a".repeat(64)}
    ])).unwrap();
    plugin.validate(HOST).unwrap();
    assert_eq!(plugin.external_dependencies().count(), 3);

    plugin.resources = serde_json::from_value(json!([
        {"kind": "skill", "name": "review-kit", "version": "1.2.0", "source": {"type": "bundled", "path": "resources/review-kit"}}
    ])).unwrap();
    plugin.validate(HOST).unwrap();
    assert_eq!(plugin.external_dependencies().count(), 2);

    plugin.resources[0].version = "2.0.0".into();
    assert!(
        plugin
            .validate(HOST)
            .unwrap_err()
            .contains("does not satisfy")
    );
    plugin.resources[0].version = "1.2.0".into();
    plugin.dependencies[0].sha256 = Some("b".repeat(64));
    assert!(plugin.validate(HOST).unwrap_err().contains("pins SHA-256"));
    plugin.resources[0].source = work_plugin_api::Source::Global {
        sha256: "b".repeat(64),
    };
    plugin.validate(HOST).unwrap();

    plugin.dependencies[1].version = "latest".into();
    assert!(plugin.validate(HOST).is_err());
    plugin.dependencies[1].version = "~2.4".into();
    plugin.dependencies.push(plugin.dependencies[1].clone());
    plugin.dependencies[3].name = "Review-kit".into();
    assert!(plugin.validate(HOST).is_err());
    plugin.dependencies.pop();
    plugin.schema_version = 1;
    assert!(
        plugin
            .validate(HOST)
            .unwrap_err()
            .contains("require schema v2")
    );
    assert!(
        serde_json::to_value(manifest(1, vec![]))
            .unwrap()
            .get("dependencies")
            .is_none()
    );
}

#[test]
fn project_actions_only_open_project_panels() {
    for (slot, wire) in [
        (UiSlot::ProjectCreateActions, "project.create.actions"),
        (UiSlot::ProjectTreeActions, "project.tree.actions"),
        (UiSlot::ProjectRowMenu, "project.row.menu"),
    ] {
        assert_eq!(serde_json::to_value(slot).unwrap(), wire);
        let entry = ui(
            "review",
            wire,
            json!({"scope":"project","action":{"type":"openPanel","target":"overview"}}),
        );
        let panel = ui("overview", "inspector.tabs", json!({"scope":"project"}));
        for target in UiSlot::PANELS {
            let mut candidate = panel.clone();
            candidate["slot"] = json!(target);
            assert_eq!(
                manifest(2, vec![entry.clone(), candidate])
                    .validate(HOST)
                    .is_ok(),
                *target != UiSlot::SidebarTabs,
                "{wire} -> {target:?}"
            );
        }
        for scope in ["device", "session", "sessionMaybe"] {
            let mut other = panel.clone();
            other["scope"] = json!(scope);
            assert!(
                manifest(2, vec![entry.clone(), other])
                    .validate(HOST)
                    .is_err()
            );
            let mut wrong = entry.clone();
            wrong["scope"] = json!(scope);
            assert!(
                manifest(2, vec![wrong, panel.clone()])
                    .validate(HOST)
                    .is_err()
            );
        }
        for action in [
            Value::Null,
            json!({"type":"insertDraft","text":"hello"}),
            json!({"type":"openPanel","target":"missing"}),
        ] {
            let mut wrong = entry.clone();
            wrong["action"] = action;
            assert!(
                manifest(2, vec![wrong, panel.clone()])
                    .validate(HOST)
                    .is_err()
            );
        }
    }
}

#[test]
fn sdk_covers_every_stable_desktop_operation_and_no_preview_grants() {
    use std::collections::BTreeSet;
    use work_component_api::{
        BROWSER_OPERATIONS, INSPECTOR_OPERATIONS, PROJECT_OPERATIONS, SESSION_OPERATIONS,
    };
    let supported: BTreeSet<_> = [
        BROWSER_OPERATIONS,
        INSPECTOR_OPERATIONS,
        PROJECT_OPERATIONS,
        work_component_api::workflow::OPERATIONS,
        SESSION_OPERATIONS,
    ]
    .into_iter()
    .flatten()
    .copied()
    .collect();
    let declarations = include_str!("../sdk/work.d.mts");
    let (before, rest) = declarations
        .split_once("export type NativeWorkspaceGrants = {")
        .unwrap();
    let (native, after) = rest.split_once("\n};").unwrap();
    let grants: BTreeSet<_> = native
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| {
            line.strip_prefix('\'')
                .and_then(|line| line.strip_suffix("': never;"))
                .expect("native grants must not have callable SDK signatures")
        })
        .collect();
    assert_eq!(
        grants,
        BTreeSet::from([
            work_component_api::LAUNCH_WORKSPACE,
            work_component_api::WORKSPACE_TERMINAL,
            work_component_api::WORKSPACE_FOLLOW,
            work_component_api::WORKSPACE_REVIEW,
            work_component_api::WORKSPACE_CONTEXT,
            work_component_api::WORKSPACE_RECOVERY,
        ])
    );
    assert!(grants.is_disjoint(&supported));
    let sdk: BTreeSet<_> = before
        .lines()
        .chain(after.lines())
        .filter_map(|line| {
            let (name, _) = line.trim_start().strip_prefix('\'')?.split_once("':")?;
            name.starts_with("desktop.").then_some(name)
        })
        .collect();
    assert_eq!(supported, sdk);
}

#[test]
fn workspace_renderers_and_shortcuts_have_bounded_inputs() {
    let mut shortcut = ui(
        "show",
        "command.shortcuts",
        json!({"action":{"type":"openPanel","target":"page"}}),
    );
    let page = ui("page", "workspace.center.tabs", json!({}));
    for key in ["mod-shift-a", "escape", "mod-shift-zz", "j"] {
        shortcut["title"] = json!(key);
        assert_eq!(
            manifest(2, vec![page.clone(), shortcut.clone()])
                .validate(HOST)
                .is_ok(),
            key == "mod-shift-a"
        );
    }
    for (slot, tool, valid) in [
        ("conversation.tool.renderer", "read", true),
        ("conversation.message.renderer", "user", true),
        ("conversation.message.renderer", "system", false),
    ] {
        let mut card = ui(
            "card",
            slot,
            json!({"scope":"session","tool":tool,"text":"{{text}}"}),
        );
        assert_eq!(
            manifest(2, vec![card.clone()]).validate(HOST).is_ok(),
            valid
        );
        card["scope"] = json!("device");
        assert!(manifest(2, vec![card]).validate(HOST).is_err());
    }
}

#[test]
fn host_range_and_dependency_source_are_checked_before_installation() {
    let mut plugin = manifest(2, vec![]);
    plugin.engines.work = ">=0.1.90, <0.2.0".into();
    plugin.dependencies = serde_json::from_value(json!([
        {"kind":"skill","name":"sample","bundle":"collection","version":"^1"}
    ]))
    .unwrap();
    plugin.validate("0.1.90").unwrap();
    for version in ["0.1.89", "0.2.0"] {
        let error = plugin.validate(version).unwrap_err();
        assert!(error.contains(&plugin.engines.work) && error.contains(version));
    }
    for invalid in ["", "latest", "1.0.0\n"] {
        let mut copy = plugin.clone();
        copy.engines.work = invalid.into();
        assert!(copy.validate("0.1.91").is_err());
    }
    plugin.dependencies[0].kind = work_plugin_api::NativeKind::Extension;
    assert!(plugin.validate("0.1.90").is_err());
    plugin.dependencies[0].kind = work_plugin_api::NativeKind::Skill;
    plugin.dependencies[0].bundle = Some("../collection".into());
    assert!(plugin.validate("0.1.90").is_err());
}

#[test]
fn executable_slash_commands_require_scoped_local_targets_and_unique_names() {
    let panel = ui("jobs", "inspector.tabs", json!({"scope":"project"}));
    let command = |id: &str, name: &str| {
        json!({"type":"ui", "id":id, "title":name,
        "slot":"composer.commands","text":"Manage jobs","icon":"clock","scope":"project",
        "action":{"type":"runCommand","target":"jobs"}})
    };
    let root = command("main", "/tasks");
    let sub = command("list", "/tasks list");
    manifest(2, vec![panel.clone(), root.clone(), sub.clone()])
        .validate(HOST)
        .unwrap();
    for name in [
        "tasks",
        "//list",
        "/",
        "/skill:name",
        "/foo  bar",
        "/TASKS",
        "/a\nb",
    ] {
        assert!(
            manifest(2, vec![panel.clone(), command("bad", name)])
                .validate(HOST)
                .is_err()
        );
    }
    for (key, value) in [
        ("scope", json!("device")),
        ("slot", json!("composer.completions")),
        ("action", json!({"type":"openPanel","target":"other"})),
        ("action", json!({"type":"copyText","text":"x"})),
        ("action", Value::Null),
    ] {
        let mut invalid = root.clone();
        invalid[key] = value;
        assert!(
            manifest(2, vec![panel.clone(), invalid])
                .validate(HOST)
                .is_err()
        );
    }
    for conflict in [
        command("same", "/tasks list"),
        json!({"type":"promptTemplate","id":"tpl","command":"tasks","label":"Template","text":"hello"}),
    ] {
        assert!(
            manifest(2, vec![panel.clone(), sub.clone(), conflict])
                .validate(HOST)
                .is_err()
        );
    }
}

#[test]
fn slot_catalog_matches_serde_and_keeps_legacy_aliases() {
    let mut names = std::collections::BTreeSet::new();
    assert_eq!(UiSlot::ALL.len(), 277);
    for &slot in UiSlot::ALL {
        let name = slot.wire_name();
        assert!(names.insert(name));
        assert_eq!(json!(slot), name);
        assert_eq!(serde_json::from_value::<UiSlot>(json!(name)).unwrap(), slot);
    }
    let legacy: UiSlot = serde_json::from_value(json!("browser.toolbar.actions")).unwrap();
    assert_eq!(legacy.wire_name(), "browser.toolbar");
    assert_eq!(
        UiSlot::ALL.iter().filter(|s| s.is_contextual()).count(),
        212
    );
    assert_eq!(UiSlot::ALL.iter().filter(|s| s.is_decoration()).count(), 3);
}

#[test]
fn desktop_action_slots_limit_context_scope_and_static_actions() {
    let scopes = ["device", "project", "sessionMaybe", "session"];
    for (wire, allowed) in [
        ("session.row.decorations", &["device", "session"][..]),
        ("session.row.actions", &["session"]),
        ("session.tab.menu", &["session"]),
        ("session.context.sections", &["session"]),
        ("composer.selection.actions", &["project", "session"]),
        ("composer.context.menu", &["project", "session"]),
        ("composer.above", &scopes),
        (
            "session.create.actions",
            &["device", "project", "sessionMaybe"],
        ),
        ("workspace.search.providers", &["project", "session"]),
        ("conversation.tool.actions", &["session"]),
        ("conversation.turn.summary", &["session"]),
        ("file.tree.menu", &["project"]),
        ("file.tree.actions", &["project"]),
        ("file.tree.decorations", &["project"]),
        ("editor.toolbar", &["project"]),
        ("editor.context.menu", &["project"]),
        ("editor.selection.actions", &["project"]),
        ("editor.tab.menu", &["project"]),
        ("git.toolbar", &["project"]),
        ("git.file.menu", &["project"]),
        ("git.diff.actions", &["project"]),
        ("conversation.selection.actions", &["session"]),
        ("conversation.message.header", &["session"]),
        ("conversation.message.footer", &["session"]),
        ("conversation.message.decorations", &["session"]),
        ("conversation.activity.summary", &["session"]),
        ("conversation.empty", &scopes),
        ("attachment.actions", &["project", "session"]),
        ("image.viewer.actions", &["project", "session"]),
        ("markdown.preview.actions", &["project", "session"]),
        ("markdown.code.actions", &["project", "session"]),
    ] {
        let slot: UiSlot = serde_json::from_value(json!(wire)).unwrap();
        let decoration = wire.ends_with(".decorations");
        let contextual = !decoration
            && !matches!(
                wire,
                "conversation.empty" | "session.create.actions" | "composer.above"
            );
        assert_eq!(slot.is_decoration(), decoration);
        assert_eq!(slot.is_contextual(), contextual);
        for scope in scopes {
            let panel = ui("panel", "inspector.tabs", json!({"scope":scope}));
            let section = ui("section", "settings.sections", json!({}));
            for (action, permitted) in [
                (
                    Value::Null,
                    decoration
                        || matches!(
                            wire,
                            "conversation.activity.summary"
                                | "conversation.turn.summary"
                                | "conversation.empty"
                                | "composer.above"
                                | "session.context.sections"
                        ),
                ),
                (json!({"type":"runAction","target":"panel"}), contextual),
                (json!({"type":"openPanel","target":"panel"}), true),
                (json!({"type":"openSettings","target":"section"}), true),
                (json!({"type":"runCommand","target":"panel"}), false),
                (json!({"type":"copyText","text":"x"}), false),
                (json!({"type":"insertDraft","text":"x"}), false),
                (json!({"type":"copyMessage"}), false),
            ] {
                let entry = ui("action", wire, json!({"scope":scope,"action":action}));
                assert_eq!(
                    manifest(2, vec![entry, panel.clone(), section.clone()])
                        .validate(HOST)
                        .is_ok(),
                    permitted && allowed.contains(&scope),
                    "{wire} {scope} {action}"
                );
            }
        }
    }
}

#[test]
fn run_action_only_targets_a_same_scope_inspector_or_workspace_panel() {
    let action = json!({"type":"runAction","target":"panel"});
    assert_eq!(
        json!(UiAction::RunAction {
            target: "panel".into()
        }),
        action
    );
    assert!(
        serde_json::from_value::<UiAction>(
            json!({"type":"runAction","target":"panel","context":{}})
        )
        .is_err()
    );
    for scope in ["project", "session"] {
        let entry = ui(
            "review",
            "attachment.actions",
            json!({"scope":scope,"action":action}),
        );
        assert!(manifest(2, vec![entry.clone()]).validate(HOST).is_err());
        for slot in UiSlot::PANELS.iter().chain([&UiSlot::SettingsSections]) {
            for other in ["device", "project", "sessionMaybe", "session"] {
                let panel = ui("panel", slot.wire_name(), json!({"scope":other}));
                assert_eq!(
                    manifest(2, vec![entry.clone(), panel])
                        .validate(HOST)
                        .is_ok(),
                    scope == other
                        && (*slot == UiSlot::InspectorTabs || UiSlot::WORKSPACE.contains(slot)),
                    "{scope} -> {slot:?} {other}"
                );
            }
        }
    }
    let old = ui(
        "review",
        "conversation.message.actions",
        json!({"scope":"session","action":action}),
    );
    let panel = ui("panel", "inspector.tabs", json!({"scope":"session"}));
    assert!(manifest(2, vec![old, panel]).validate(HOST).is_err());
}

#[test]
fn local_visibility_filters_require_a_compatible_source() {
    let check = |slot: &str, scope: &str, rule: Value| {
        let panel = ui("panel", "workspace.floating.panel", json!({"scope":scope}));
        let entry = ui(
            "entry",
            slot,
            json!({"scope":scope,"showIf":rule,"action":{"type":"openPanel","target":"panel"}}),
        );
        manifest(2, vec![entry, panel]).validate(HOST).is_ok()
    };
    assert!(check(
        "file.tree.menu",
        "project",
        json!({"kind":"fileExtension","extension":"rs"})
    ));
    assert!(!check(
        "file.tree.menu",
        "project",
        json!({"kind":"fileExtension","extension":"../"})
    ));
    assert!(check(
        "session.row.actions",
        "session",
        json!({"kind":"sessionPinned"})
    ));
    assert!(check(
        "composer.above",
        "session",
        json!({"kind":"model","id":"demo"})
    ));
    assert!(check(
        "composer.context.menu",
        "project",
        json!({"kind":"hasSelection"})
    ));
    assert!(!check(
        "session.tab.menu",
        "session",
        json!({"kind":"toolFailed"})
    ));
    assert!(check(
        "conversation.tool.actions",
        "session",
        json!({"kind":"toolFailed"})
    ));
    assert!(!check(
        "workspace.search.providers",
        "project",
        json!({"kind":"sessionRunning"})
    ));
    assert!(
        serde_json::from_value::<work_plugin_api::UiVisibility>(
            json!({"kind":"hasDraft","read":true})
        )
        .is_err()
    );
}

#[test]
fn a_project_worker_can_request_display_updates_but_not_panel_access() {
    use work_plugin_api::{
        READ_UI_ATTACHMENT, SET_UI_CONTROLS, SET_UI_ITEMS, TAKE_UI_ACTION, host_permission,
    };
    assert_eq!(
        host_permission(SET_UI_ITEMS).as_deref(),
        Some("background.host.setUiItems")
    );
    for action in [
        TAKE_UI_ACTION,
        work_plugin_api::PUBLISH_MESSAGE_CARD,
        READ_UI_ATTACHMENT,
        SET_UI_CONTROLS,
        "desktop.observeInput",
    ] {
        assert!(host_permission(action).is_none());
    }
}

#[test]
fn native_components_are_bounded_and_can_only_open_declared_same_scope_panels() {
    let valid = |component: Value, scope: &str| {
        manifest(
            2,
            vec![
                ui(
                    "card",
                    "workspace.tasks.items",
                    json!({"scope":"project","component":component}),
                ),
                ui(
                    "preview",
                    "workspace.floating.panel",
                    json!({"scope":scope}),
                ),
            ],
        )
        .validate(HOST)
        .is_ok()
    };
    for item in [
        json!({"kind":"progress","percent":100}),
        json!({"kind":"badge","label":"Ready"}),
        json!({"kind":"tree","items":[{"depth":0,"label":"Root"},{"depth":1,"label":"Child"}]}),
        json!({"kind":"table","columns":["A"],"rows":[["1"]]}),
        json!({"kind":"disclosure","summary":"Show","body":"Line 1\nLine 2"}),
        json!({"kind":"list","items":["Item"]}),
    ] {
        assert!(valid(item, "project"));
    }
    let group = json!({"kind":"buttons","items":[{"target":"preview","label":"Open"}]});
    assert!(valid(group.clone(), "project"));
    assert!(!valid(group, "device"));
    for item in [
        json!({"kind":"progress","percent":101}),
        json!({"kind":"tree","items":[{"depth":0,"label":"Root"},{"depth":2,"label":"Skip"}]}),
        json!({"kind":"table","columns":["A"],"rows":[["1","2"]]}),
        json!({"kind":"badge","label":"Too\nlong"}),
        json!({"kind":"list","items":vec!["item";25]}),
        json!({"kind":"buttons","items":[{"target":"missing","label":"Open"}]}),
    ] {
        assert!(!valid(item, "project"));
    }
    let invalid = ui(
        "hint",
        "composer.draft.status",
        json!({"scope":"session","component":{"kind":"progress","percent":1}}),
    );
    assert!(manifest(2, vec![invalid]).validate(HOST).is_err());
}

#[test]
fn outlet_predicates_and_project_action_permissions_are_bounded() {
    let check = |rule: Value| {
        manifest(
            2,
            vec![ui(
                "cost",
                "conversation.annotations",
                json!({"scope":"session","showIf":rule}),
            )],
        )
        .validate(HOST)
        .is_ok()
    };
    let condition = json!({"kind":"sessionRunning"});
    assert!(check(
        json!({"kind":"and","rules":[condition,{"kind":"not","rule":{"kind":"sessionPinned"}}]})
    ));
    assert!(!check(json!({"kind":"or","rules":[]})));
    assert!(!check(
        json!({"kind":"or","rules":[condition,{"kind":"hasSelection"}]})
    ));
    assert!(!check(
        (0..5).fold(condition, |rule, _| json!({"kind":"not","rule":rule}))
    ));
    let mut request = manifest(
        2,
        vec![ui(
            "watch",
            "workspace.titlebar.actions",
            json!({"scope":"project","action":{"type":"runWorker"}}),
        )],
    );
    assert!(request.validate(HOST).is_err());
    request.background=Some(serde_json::from_value(json!({"activation":"project","permissions":["background.run","background.host.observeLifecycle"]})).unwrap());
    assert!(request.validate(HOST).is_err());
    request
        .background
        .as_mut()
        .unwrap()
        .permissions
        .push("background.host.receiveUiAction".into());
    assert!(request.validate(HOST).is_ok());
    for slot in ["browser.page.actions", "composer.above"] {
        request.contributions = vec![
            serde_json::from_value(ui(
                "watch",
                slot,
                json!({"scope":"project","action":{"type":"runWorker"}}),
            ))
            .unwrap(),
        ];
        assert!(request.validate(HOST).is_err());
    }
}

#[test]
fn service_outlets_are_scoped_and_keep_existing_canonical_names() {
    for (alias, canonical) in [
        ("model.row.badges", UiSlot::ModelRowDecorations),
        ("provider.details.sections", UiSlot::ProviderDetailSections),
    ] {
        let slot: UiSlot = serde_json::from_value(json!(alias)).unwrap();
        assert_eq!(slot, canonical);
        assert_eq!(json!(slot), canonical.wire_name());
    }
    for (slot, only, component) in [
        (UiSlot::ModelPickerHeader, "device", true),
        (UiSlot::ModelPickerFooter, "device", true),
        (UiSlot::ModelParametersSections, "device", true),
        (UiSlot::ModelCostItems, "device", true),
        (UiSlot::ProviderRowActions, "device", false),
        (UiSlot::ProviderStatusItems, "device", true),
        (UiSlot::ProviderHealthActions, "device", false),
        (UiSlot::ProviderSetupProviders, "device", true),
        (UiSlot::AgentListActions, "device", false),
        (UiSlot::AgentRowBadges, "device", false),
        (UiSlot::AgentDetailsSections, "device", true),
        (UiSlot::AgentTemplateProviders, "device", true),
        (UiSlot::AgentRuntimeItems, "device", true),
        (UiSlot::AgentHistoryActions, "session", false),
        (UiSlot::ToolRegistryActions, "session", false),
        (UiSlot::ToolRowBadges, "session", false),
        (UiSlot::ToolPermissionSections, "session", true),
        (UiSlot::ToolTestActions, "session", false),
        (UiSlot::ToolSchemaProviders, "session", true),
        (UiSlot::ContextSourceProviders, "session", true),
        (UiSlot::ContextItemActions, "session", false),
        (UiSlot::ContextMemorySections, "session", true),
        (UiSlot::ContextBudgetItems, "session", true),
        (UiSlot::ContextCompressionActions, "session", false),
        (UiSlot::ContextReferenceActions, "session", false),
        (UiSlot::TerminalToolbarActions, "project", false),
        (UiSlot::TerminalTabActions, "project", false),
        (UiSlot::TerminalSelectionActions, "project", false),
        (UiSlot::TerminalOutputActions, "project", false),
        (UiSlot::TerminalStatusItems, "project", true),
        (UiSlot::TerminalProfileProviders, "project", true),
        (UiSlot::DebugToolbarActions, "project", false),
        (UiSlot::DebugVariableActions, "project", false),
        (UiSlot::TestExplorerProviders, "project", true),
        (UiSlot::TestResultActions, "project", false),
        (UiSlot::TestCoverageItems, "project", true),
        (UiSlot::MarketCategoryProviders, "device", true),
        (UiSlot::MarketPluginActions, "device", false),
        (UiSlot::MarketDetailsSections, "device", true),
        (UiSlot::MarketReviewItems, "device", true),
        (UiSlot::MarketInstallProviders, "device", true),
        (UiSlot::WorkspaceProfileActions, "device", false),
        (UiSlot::WorkspaceCommandProviders, "device", true),
    ] {
        assert!(slot.is_outlet() && slot.is_contextual() && slot.supports_live_items());
        assert_eq!(slot.supports_component(), component);
        for scope in ["device", "project", "session", "sessionMaybe"] {
            let panel = ui("panel", "inspector.tabs", json!({"scope":scope}));
            let action = ui(
                "entry",
                slot.wire_name(),
                json!({"scope":scope,"action":{"type":"openPanel","target":"panel"}}),
            );
            assert_eq!(
                manifest(2, vec![panel, action]).validate(HOST).is_ok(),
                scope == only,
                "{slot:?} {scope}"
            );
        }
    }
}

#[test]
fn message_cards_are_static_role_scoped_and_keep_legacy_templates() {
    let example = include_bytes!("../../../../examples/work-plugin-message-cards/plugin.json");
    let mut builder = tar::Builder::new(Vec::new());
    let mut header = tar::Header::new_ustar();
    header.set_size(example.len() as u64);
    header.set_mode(0o644);
    builder
        .append_data(&mut header, "plugin.json", &example[..])
        .unwrap();
    let bytes = builder.into_inner().unwrap();
    let archive = work_plugin_api::Archive::parse(&bytes, "0.1.94").unwrap();
    assert_eq!(archive.manifest().contributions.len(), 4);
    assert!(work_plugin_api::Archive::parse(&bytes, "0.1.93").is_err());
    assert!(!UiSlot::MessageRenderer.supports_live_items());
    let valid = |details: Value| {
        manifest(
            2,
            vec![
                ui("card", "conversation.message.renderer", details),
                ui("panel", "inspector.tabs", json!({"scope":"session"})),
            ],
        )
        .validate(HOST)
        .is_ok()
    };
    let panel = json!({"type":"openPanel","target":"panel"});
    assert!(valid(
        json!({"scope":"session","text":"{{text}}","action":panel})
    ));
    let card =
        json!({"scope":"session","tool":"user","component":{"kind":"list","items":["{{text}}"]}});
    assert!(valid(card.clone()));
    for field in [
        json!({"tool":null}),
        json!({"tool":"system"}),
        json!({"scope":"project"}),
        json!({"text":"{{json.secret}}"}),
        json!({"metric":"inputTokens"}),
        json!({"action":panel}),
        json!({"action":{"type":"insertDraft","text":"do it"}}),
        json!({"action":{"type":"runAction","target":"panel"}}),
        json!({"component":{"kind":"tablePreview","columns":["A"],"rows":[["x"]]}}),
        json!({"component":{"kind":"buttons","items":[{"label":"Approve","target":"panel"}]}}),
        json!({"component":{"kind":"checkbox","id":"approve","label":"Approve"}}),
        json!({"component":{"kind":"list","items":vec!["x";25]}}),
        json!({"component":{"kind":"chart","label":"X","style":"bar","values":[1e13]}}),
        json!({"component":{"kind":"table","columns":["A"],"rows":[["x","y"]]}}),
    ] {
        let mut attempt = card.clone();
        attempt
            .as_object_mut()
            .unwrap()
            .extend(field.as_object().unwrap().clone());
        assert!(!valid(attempt), "{field}");
    }
    for injected in [
        json!({"kind":"list","items":["a"],"onClick":"send"}),
        json!({"kind":"tree","items":[{"depth":0,"label":"x","action":"approve"}]}),
        json!({"kind":"table","columns":["a"],"rows":[["x"]],"html":true}),
    ] {
        assert!(serde_json::from_value::<work_plugin_api::UiComponent>(injected).is_err());
    }
}
