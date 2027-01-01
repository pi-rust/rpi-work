use std::io;
use work_plugin_api::{Archive, Contribution};

const EXAMPLE: &[u8] = include_bytes!("../../../../examples/work-plugin/plugin.json");
const PACKAGE: &[u8] =
    include_bytes!("../../../../examples/work-plugin/resources/review-kit/prompts/system.md");
const SKILL: &[u8] =
    include_bytes!("../../../../examples/work-plugin/resources/review-checklist/SKILL.md");
const HOST: &str = "0.1.34";

fn tar(extra: impl FnOnce(&mut tar::Builder<Vec<u8>>)) -> Vec<u8> {
    tar_with_manifest(EXAMPLE, extra)
}

fn tar_with_manifest(manifest: &[u8], extra: impl FnOnce(&mut tar::Builder<Vec<u8>>)) -> Vec<u8> {
    let mut archive = tar::Builder::new(Vec::new());
    add(&mut archive, "plugin.json", manifest);
    add(
        &mut archive,
        "resources/review-kit/prompts/system.md",
        PACKAGE,
    );
    add(&mut archive, "resources/review-checklist/SKILL.md", SKILL);
    extra(&mut archive);
    archive.into_inner().unwrap()
}

fn add(archive: &mut tar::Builder<Vec<u8>>, path: &str, contents: &[u8]) {
    let mut header = tar::Header::new_ustar();
    header.set_mode(0o644);
    header.set_size(contents.len() as u64);
    archive.append_data(&mut header, path, contents).unwrap();
}

#[test]
fn documented_archive_is_portable_and_selects_the_expected_files() {
    let bytes = tar(|_| {});
    let archive = Archive::parse(&bytes, HOST).unwrap();
    assert_eq!(archive.manifest().id, "example.review-workbench");
    assert_eq!(archive.manifest().resources.len(), 2);
    assert!(matches!(
        archive.manifest().contributions[1],
        Contribution::SettingsPanel { .. }
    ));
    assert_eq!(
        archive
            .files_under("resources/review-kit")
            .collect::<Vec<_>>(),
        [("prompts/system.md", PACKAGE)]
    );
    assert!(Archive::parse(&bytes, "0.1.33").is_err());
}

#[test]
fn desktop_ui_example_is_an_installable_archive_with_every_outlet() {
    use work_plugin_api::UiSlot;
    let mut builder = tar::Builder::new(Vec::new());
    add(
        &mut builder,
        "plugin.json",
        include_bytes!("../../../../examples/work-plugin-ui/plugin.json"),
    );
    let bytes = builder.into_inner().unwrap();
    let archive = Archive::parse(&bytes, "0.1.37").unwrap();
    assert_eq!(archive.manifest().schema_version, 2);
    let slots: std::collections::HashSet<_> = archive
        .manifest()
        .contributions
        .iter()
        .filter_map(|item| match item {
            Contribution::Ui { slot, .. } => Some(*slot),
            _ => None,
        })
        .collect();
    assert_eq!(
        slots,
        std::collections::HashSet::from([
            UiSlot::HomeCards,
            UiSlot::SidebarEntries,
            UiSlot::SidebarFooterActions,
            UiSlot::ConversationMessageActions,
            UiSlot::ConversationTurnAfter,
            UiSlot::ConversationToolResult,
            UiSlot::InspectorTabs,
            UiSlot::ComposerActions,
            UiSlot::ComposerFooterItems,
            UiSlot::SettingsMenuItems,
            UiSlot::SettingsSections,
            UiSlot::SessionRowMenu,
            UiSlot::SessionTitleView,
            UiSlot::InspectorMenu,
            UiSlot::ComposerControls,
            UiSlot::MarkdownCodeAfter,
            UiSlot::NestedComponents,
        ])
    );
}

#[test]
fn navigation_icons_are_validated_in_the_plugin_and_bundled_package() {
    use serde_json::json;
    use work_node_api::api::NavigationIcon;

    let mut manifest: serde_json::Value = serde_json::from_slice(EXAMPLE).unwrap();
    manifest["schemaVersion"] = json!(2);
    manifest["navigationIcons"] = json!({"project":"blocks", "session":"git-branch"});
    let build = |manifest: &serde_json::Value, icons: &[u8]| {
        tar_with_manifest(&serde_json::to_vec(manifest).unwrap(), |tar| {
            add(tar, "resources/review-kit/workrpi-icons.json", icons);
        })
    };
    let valid = br#"{"session":"goal"}"#;
    let bytes = build(&manifest, valid);
    let archive = Archive::parse(&bytes, HOST).unwrap();
    assert_eq!(
        archive.manifest().navigation_icons.unwrap().project,
        Some(NavigationIcon::Blocks)
    );
    assert_eq!(
        archive.file("resources/review-kit/workrpi-icons.json"),
        Some(valid.as_slice())
    );
    assert!(Archive::parse(&build(&manifest, br#"{"session":"external.svg"}"#), HOST).is_err());
    manifest["navigationIcons"] = json!({"project":"external.svg"});
    assert!(Archive::parse(&build(&manifest, valid), HOST).is_err());
}

#[test]
fn accepts_a_short_plugin_id_in_the_archive() {
    let mut manifest: serde_json::Value = serde_json::from_slice(EXAMPLE).unwrap();
    manifest["id"] = "review-workbench".into();
    let bytes = tar_with_manifest(&serde_json::to_vec(&manifest).unwrap(), |_| {});
    assert_eq!(
        Archive::parse(&bytes, HOST).unwrap().manifest().id,
        "review-workbench"
    );
    for invalid in [
        "review/workbench",
        "Review-workbench",
        "review-workbench-",
        ".review-workbench",
    ] {
        manifest["id"] = invalid.into();
        let bytes = tar_with_manifest(&serde_json::to_vec(&manifest).unwrap(), |_| {});
        assert!(Archive::parse(&bytes, HOST).is_err(), "accepted {invalid}");
    }
}

#[test]
fn rejects_links_unclaimed_files_case_collisions_traversal_and_concatenation() {
    let cases = [
        tar(|archive| {
            let mut link = tar::Header::new_ustar();
            link.set_entry_type(tar::EntryType::Symlink);
            link.set_size(0);
            link.set_link_name("/outside").unwrap();
            archive
                .append_data(&mut link, "resources/link", io::empty())
                .unwrap();
        }),
        tar(|archive| add(archive, "unclaimed.txt", b"outside resources")),
        tar(|archive| {
            add(
                archive,
                "resources/Review-Kit/prompts/other.md",
                b"case conflict",
            )
        }),
        tar(|archive| {
            let mut header = tar::Header::new_ustar();
            header.as_mut_bytes()[..12].copy_from_slice(b"../escape.md");
            header.set_size(0);
            header.set_cksum();
            archive.append(&header, io::empty()).unwrap();
        }),
    ];
    for bytes in cases {
        assert!(Archive::parse(&bytes, HOST).is_err());
    }
    let mut valid = tar(|_| {});
    valid.extend(tar(|_| {}));
    assert!(Archive::parse(&valid, HOST).is_err());
}

#[test]
fn desktop_inspector_bundle_is_bound_to_the_archive_and_only_claims_its_entries() {
    let plugin = include_bytes!("../../../../examples/work-plugin-rich-panel/plugin.json");
    let component =
        include_bytes!("../../../../examples/work-plugin-rich-panel/panels/component.json");
    let html = include_bytes!("../../../../examples/work-plugin-rich-panel/panels/guide.html");
    let build = |plugin: &[u8], component: &[u8], html: &[u8], extra: bool| {
        let mut builder = tar::Builder::new(Vec::new());
        add(&mut builder, "plugin.json", plugin);
        add(&mut builder, "panels/component.json", component);
        add(&mut builder, "panels/guide.html", html);
        if extra {
            add(&mut builder, "panels/extra.html", b"unused");
        }
        builder.into_inner().unwrap()
    };
    let host = "0.1.37";
    let mut metrics: serde_json::Value = serde_json::from_slice(component).unwrap();
    for local in [true, false] {
        metrics["actions"] = serde_json::json!({
            "usage": {"capability":"desktop.readToolDefinitionUsage", "localOnly":local}
        });
        let bytes = build(plugin, &serde_json::to_vec(&metrics).unwrap(), html, false);
        assert_eq!(Archive::parse(&bytes, host).is_ok(), local);
    }
    let mut provider: serde_json::Value = serde_json::from_slice(component).unwrap();
    provider["actions"] = serde_json::json!({
        "launch": {"capability":work_plugin_api::LAUNCH_WORKSPACE,"localOnly":true}
    });
    let workspace = |manifest: &[u8], spec: &serde_json::Value| {
        Archive::parse(
            &build(manifest, &serde_json::to_vec(spec).unwrap(), html, false),
            "0.1.94",
        )
    };
    workspace(plugin, &provider).unwrap();
    let mut controls = provider.clone();
    controls["actions"]["read"] =
        serde_json::json!({"capability":"desktop.storage.get","localOnly":true});
    assert!(workspace(plugin, &controls).is_err());
    controls["actions"]["write"] =
        serde_json::json!({"capability":"desktop.storage.set","localOnly":true});
    controls["actions"]["draft"] =
        serde_json::json!({"capability":"desktop.insertDraft","localOnly":true});
    workspace(plugin, &controls).unwrap();
    controls["actions"]["draft"]["localOnly"] = false.into();
    assert!(workspace(plugin, &controls).is_err());
    controls["actions"]["draft"]["capability"] = "desktop.observeChat".into();
    controls["actions"]["draft"]["localOnly"] = true.into();
    assert!(workspace(plugin, &controls).is_err());
    let mut recovery = provider.clone();
    recovery["actions"]["recovery"] =
        serde_json::json!({"capability":work_plugin_api::WORKSPACE_RECOVERY,"localOnly":true});
    workspace(plugin, &recovery).unwrap();
    recovery["actions"]["recovery"]["localOnly"] = false.into();
    assert!(workspace(plugin, &recovery).is_err());
    recovery["actions"]["recovery"]["localOnly"] = true.into();
    recovery["actions"]
        .as_object_mut()
        .unwrap()
        .remove("launch");
    assert!(workspace(plugin, &recovery).is_err());
    let mut context = provider.clone();
    context["actions"]["context"] =
        serde_json::json!({"capability":work_plugin_api::WORKSPACE_CONTEXT,"localOnly":true});
    workspace(plugin, &context).unwrap();
    context["actions"]["context"]["localOnly"] = false.into();
    assert!(workspace(plugin, &context).is_err());
    context["actions"]["context"]["localOnly"] = true.into();
    context["actions"].as_object_mut().unwrap().remove("launch");
    assert!(workspace(plugin, &context).is_err());
    let mut review = provider.clone();
    review["actions"]["review"] =
        serde_json::json!({"capability":work_plugin_api::WORKSPACE_REVIEW,"localOnly":true});
    workspace(plugin, &review).unwrap();
    review["actions"]["review"]["localOnly"] = false.into();
    assert!(workspace(plugin, &review).is_err());
    review["actions"]["review"]["localOnly"] = true.into();
    review["actions"].as_object_mut().unwrap().remove("launch");
    assert!(workspace(plugin, &review).is_err());
    let mut follow = provider.clone();
    follow["actions"]["follow"] =
        serde_json::json!({"capability":work_plugin_api::WORKSPACE_FOLLOW,"localOnly":true});
    workspace(plugin, &follow).unwrap();
    follow["actions"]["follow"]["localOnly"] = false.into();
    assert!(workspace(plugin, &follow).is_err());
    follow["actions"]["follow"]["localOnly"] = true.into();
    follow["actions"].as_object_mut().unwrap().remove("launch");
    assert!(workspace(plugin, &follow).is_err());
    let mut terminal = provider.clone();
    terminal["actions"]["terminal"] =
        serde_json::json!({"capability":work_plugin_api::WORKSPACE_TERMINAL,"localOnly":true});
    workspace(plugin, &terminal).unwrap();
    terminal["actions"]["terminal"]["localOnly"] = false.into();
    assert!(workspace(plugin, &terminal).is_err());
    terminal["actions"]["terminal"]["localOnly"] = true.into();
    terminal["actions"]
        .as_object_mut()
        .unwrap()
        .remove("launch");
    assert!(workspace(plugin, &terminal).is_err());
    provider["actions"]["launch"]["localOnly"] = false.into();
    assert!(workspace(plugin, &provider).is_err());
    provider["actions"]["launch"]["localOnly"] = true.into();
    let mut device: serde_json::Value = serde_json::from_slice(plugin).unwrap();
    device["contributions"][1]["scope"] = "device".into();
    assert!(workspace(&serde_json::to_vec(&device).unwrap(), &provider).is_err());
    provider["actions"]["other"] = serde_json::json!({"capability":"desktop.notify"});
    assert!(workspace(plugin, &provider).is_err());
    let mut snapshots: serde_json::Value = serde_json::from_slice(component).unwrap();
    snapshots["actions"] = serde_json::json!({
        "read": {"capability":"desktop.readExtensionSnapshot", "localOnly":true},
        "window": {"capability":"desktop.observeContext"}
    });
    let check = |manifest: &[u8], config: &serde_json::Value| {
        Archive::parse(
            &build(manifest, &serde_json::to_vec(config).unwrap(), html, false),
            host,
        )
    };
    assert!(check(plugin, &snapshots).is_err());
    let mut declared: serde_json::Value = serde_json::from_slice(plugin).unwrap();
    declared["dependencies"] =
        serde_json::json!([{"kind":"extension", "name":"sample", "version":"^1.0"}]);
    let declared = serde_json::to_vec(&declared).unwrap();
    check(&declared, &snapshots).unwrap();
    snapshots["actions"]["read"]["localOnly"] = serde_json::json!(false);
    assert!(check(&declared, &snapshots).is_err());
    let mut left: serde_json::Value = serde_json::from_slice(plugin).unwrap();
    left["contributions"][0]["slot"] = serde_json::json!("sidebar.rail.actions");
    left["contributions"][0]["icon"] = serde_json::json!("clock");
    left["contributions"][1]["slot"] = serde_json::json!("sidebar.tabs");
    let left = serde_json::to_vec(&left).unwrap();
    let mut left_component: serde_json::Value = serde_json::from_slice(component).unwrap();
    left_component["panels"][0]["slot"] = serde_json::json!("sidebar.tabs");
    let left_component = serde_json::to_vec(&left_component).unwrap();
    assert!(Archive::parse(&build(&left, &left_component, html, false), host).is_ok());
    assert!(Archive::parse(&build(plugin, &left_component, html, false), host).is_err());
    assert!(Archive::parse(&build(&left, component, html, false), host).is_err());
    for slot in [
        "workspace.center.tabs",
        "workspace.editor.tabs",
        "workspace.bottom.panels",
        "workspace.floating.panel",
    ] {
        let mut manifest: serde_json::Value = serde_json::from_slice(plugin).unwrap();
        manifest["contributions"][1]["slot"] = slot.into();
        let mut panel: serde_json::Value = serde_json::from_slice(component).unwrap();
        panel["panels"][0]["slot"] = slot.into();
        let entry = serde_json::to_vec(&manifest).unwrap();
        let matching = serde_json::to_vec(&panel).unwrap();
        assert!(Archive::parse(&build(&entry, &matching, html, false), host).is_ok());
        assert!(Archive::parse(&build(&entry, component, html, false), host).is_err());
    }
    let bytes = build(plugin, component, html, false);
    let archive = Archive::parse(&bytes, host).unwrap();
    assert!(archive.manifest().resources.is_empty());
    assert_eq!(
        archive
            .inspector_bundle()
            .unwrap()
            .html("review-guide")
            .unwrap()
            .as_bytes(),
        html
    );
    let inspector = archive.inspector_bundle().unwrap();
    assert!(inspector.actions().is_empty());
    let stored = inspector.to_stored().unwrap();
    let mut changed: serde_json::Value = serde_json::from_slice(&stored).unwrap();
    changed["files"]["guide.html"] = serde_json::json!("<h2>Tampered</h2>");
    assert!(
        work_plugin_api::InspectorBundle::from_stored(
            &serde_json::to_vec(&changed).unwrap(),
            archive.manifest()
        )
        .is_err()
    );

    let mut project_only: serde_json::Value = serde_json::from_slice(component).unwrap();
    project_only["actions"] = serde_json::json!({
        "read": {"capability": "desktop.files.read", "localOnly": true}
    });
    let project_only = serde_json::to_vec(&project_only).unwrap();
    let archive = Archive::parse(&build(plugin, &project_only, html, false), host).unwrap();
    let stored = archive.inspector_bundle().unwrap().to_stored().unwrap();
    let mut wrong_scope: serde_json::Value = serde_json::from_slice(plugin).unwrap();
    wrong_scope["contributions"][1]["scope"] = serde_json::json!("device");
    let wrong_scope = serde_json::to_vec(&wrong_scope).unwrap();
    assert!(Archive::parse(&build(&wrong_scope, &project_only, html, false), host).is_err());
    assert!(
        work_plugin_api::InspectorBundle::from_stored(
            &stored,
            &serde_json::from_slice(&wrong_scope).unwrap()
        )
        .is_err()
    );

    for capability in work_plugin_api::SESSION_OPERATIONS {
        let mut panel: serde_json::Value = serde_json::from_slice(component).unwrap();
        panel["actions"] = serde_json::json!({"action":{"capability":capability,"localOnly":true}});
        let panel = serde_json::to_vec(&panel).unwrap();
        let mut declared: serde_json::Value = serde_json::from_slice(plugin).unwrap();
        let mut wrong: serde_json::Value = serde_json::from_slice(&wrong_scope).unwrap();
        if capability.starts_with("desktop.secrets.") {
            assert!(Archive::parse(&build(plugin, &panel, html, false), host).is_err());
            declared["limits"] = serde_json::json!({"domains":["api.example.org"]});
            wrong["limits"] = declared["limits"].clone();
        }
        assert!(
            Archive::parse(
                &build(&serde_json::to_vec(&declared).unwrap(), &panel, html, false),
                host
            )
            .is_ok()
        );
        assert!(
            Archive::parse(
                &build(&serde_json::to_vec(&wrong).unwrap(), &panel, html, false),
                host
            )
            .is_err()
        );
    }

    let mut with_actions: serde_json::Value = serde_json::from_slice(component).unwrap();
    with_actions["actions"] = serde_json::json!({
        "draft": {"capability": "desktop.insertDraft"},
        "read": {"capability": "node.read", "localOnly": true}
    });
    let bytes = build(
        plugin,
        &serde_json::to_vec(&with_actions).unwrap(),
        html,
        false,
    );
    let archive = Archive::parse(&bytes, host).unwrap();
    let inspector = archive.inspector_bundle().unwrap();
    let draft: &work_plugin_api::InspectorAction = &inspector.actions()["draft"];
    assert_eq!(draft.capability, "desktop.insertDraft");
    assert!(!draft.local_only);
    assert_eq!(inspector.actions()["read"].capability, "node.read");
    assert!(inspector.actions()["read"].local_only);
    let reloaded = work_plugin_api::InspectorBundle::from_stored(
        &inspector.to_stored().unwrap(),
        archive.manifest(),
    )
    .unwrap();
    assert_eq!(reloaded.actions(), inspector.actions());
    assert_eq!(reloaded.sha256(), inspector.sha256());

    let mut device_plugin: serde_json::Value = serde_json::from_slice(plugin).unwrap();
    device_plugin["contributions"][1]["scope"] = serde_json::json!("device");
    let bytes = build(
        &serde_json::to_vec(&device_plugin).unwrap(),
        &serde_json::to_vec(&with_actions).unwrap(),
        html,
        false,
    );
    let global = Archive::parse(&bytes, host).unwrap();
    assert!(
        global
            .inspector_bundle()
            .unwrap()
            .actions()
            .contains_key("draft")
    );

    for (field, value) in [
        ("id", serde_json::json!("another-plugin")),
        ("version", serde_json::json!("2.0.0")),
        (
            "runtime",
            serde_json::json!({"entryFlag": "run", "artifacts": {}}),
        ),
        (
            "actions",
            serde_json::json!({"call": {"capability":"desktop.unknown"}}),
        ),
    ] {
        let mut invalid: serde_json::Value = serde_json::from_slice(component).unwrap();
        invalid[field] = value;
        let bytes = build(plugin, &serde_json::to_vec(&invalid).unwrap(), html, false);
        assert!(Archive::parse(&bytes, host).is_err(), "accepted {field}");
    }
    for (field, value) in [
        ("id", serde_json::json!("missing-tab")),
        ("slot", serde_json::json!("settings")),
        ("protocol", serde_json::json!(2)),
        ("entry", serde_json::json!("other.html")),
    ] {
        let mut invalid: serde_json::Value = serde_json::from_slice(component).unwrap();
        invalid["panels"][0][field] = value;
        let bytes = build(plugin, &serde_json::to_vec(&invalid).unwrap(), html, false);
        assert!(
            Archive::parse(&bytes, host).is_err(),
            "accepted panel {field}"
        );
    }
    assert!(Archive::parse(&build(plugin, component, &[0xff], false), host).is_err());
    assert!(Archive::parse(&build(plugin, component, &vec![b'a'; 65_537], false), host).is_err());
    assert!(Archive::parse(&build(plugin, component, html, true), host).is_err());
}

#[test]
fn token_dashboard_contains_a_bounded_sandbox_module_and_packaged_asset() {
    use work_plugin_api::InspectorBundle;

    let bytes =
        include_bytes!("../../../../examples/work-plugin-token-usage/token-usage-1.0.1.tar");
    let archive = Archive::parse(bytes, "0.1.37").unwrap();
    let bundle = archive.inspector_bundle().unwrap();
    assert!(bundle.is_interactive("token-usage"));
    assert!(
        bundle
            .actions()
            .values()
            .any(|action| action.capability == "desktop.queryUsage")
    );
    let html = bundle.html("token-usage").unwrap();
    assert!(html.contains("module.type = 'module'"));
    assert!(html.contains("No recorded usage was returned"));
    assert_eq!(html.matches("<script").count(), 1);
    let stored =
        InspectorBundle::from_stored(&bundle.to_stored().unwrap(), archive.manifest()).unwrap();
    assert_eq!(stored.sha256(), bundle.sha256());
    assert_eq!(stored.html("token-usage"), Some(html));
}

#[test]
fn client_module_rejects_unclaimed_resources_and_escapes_html_delimiters() {
    let plugin = include_bytes!("../../../../examples/work-plugin-token-usage/plugin.json");
    let component =
        include_bytes!("../../../../examples/work-plugin-token-usage/panels/component.json");
    let build = |manifest: &[u8]| {
        let mut tar = tar::Builder::new(Vec::new());
        add(&mut tar, "plugin.json", plugin);
        add(&mut tar, "panels/component.json", component);
        add(&mut tar, "panels/usage.html", b"<h1>Usage</h1>");
        add(&mut tar, "panels/client.json", manifest);
        add(
            &mut tar,
            "panels/client/usage.mjs",
            b"console.log('</script><script>');",
        );
        add(&mut tar, "panels/client/message.txt", b"</script>");
        tar.into_inner().unwrap()
    };
    let bytes = build(br#"{"usage.html":{"module":"client/usage.mjs","assets":{"message":"client/message.txt"}}}"#);
    let archive = Archive::parse(&bytes, "0.1.37").unwrap();
    let html = archive
        .inspector_bundle()
        .unwrap()
        .html("token-usage")
        .unwrap();
    assert_eq!(html.matches("</script>").count(), 1);
    assert_eq!(html.matches("<script").count(), 1);
    for manifest in [
        br#"{"usage.html":{"module":"client/usage.mjs"}}"#.as_slice(),
        br#"{"missing.html":{"module":"client/usage.mjs"}}"#,
        br#"{"usage.html":{"module":"client/../usage.mjs"}}"#,
        br#"{"usage.html":{"module":"client/usage.mjs","assets":{"message":"client/absent.txt"}}}"#,
    ] {
        assert!(Archive::parse(&build(manifest), "0.1.37").is_err());
    }
}

#[test]
fn composer_completion_example_accepts_only_visible_single_line_tokens() {
    let plugin = include_bytes!("../../../../examples/work-plugin-completions/plugin.json");
    let component =
        include_bytes!("../../../../examples/work-plugin-completions/panels/component.json");
    let html = include_bytes!("../../../../examples/work-plugin-completions/panels/choices.html");
    let mut tar = tar::Builder::new(Vec::new());
    add(&mut tar, "plugin.json", plugin);
    add(&mut tar, "panels/component.json", component);
    add(&mut tar, "panels/choices.html", html);
    let archive = Archive::parse(&tar.into_inner().unwrap(), "0.1.59").unwrap();
    let panel = archive.inspector_bundle().unwrap();
    assert_eq!(
        panel.actions()["update"].capability,
        "desktop.setComposerCompletions"
    );
    let mut manifest = archive.manifest().clone();
    for token in [
        "",
        "@",
        "#",
        "@a b",
        "@dir/file",
        "#/absolute",
        "#../escape",
        "#dir/./file",
        "#dir//file",
        "#file:///local",
        "#C:/file",
        "#dir/file name",
        "#dir/\\file",
        "#dir/",
        "#a\nb",
        "/",
        "/foo  bar",
        "abc",
        "@a\u{202e}",
    ] {
        let Contribution::Ui { title, .. } = &mut manifest.contributions[0] else {
            unreachable!()
        };
        *title = token.into();
        assert!(manifest.validate("0.1.59").is_err(), "{token:?}");
    }
    let Contribution::Ui { title, action, .. } = &mut manifest.contributions[0] else {
        unreachable!()
    };
    *title = "@开发".into();
    *action = Some(work_plugin_api::UiAction::InsertDraft {
        text: "different".into(),
    });
    assert!(manifest.validate("0.1.59").is_err());
}

#[test]
fn project_worker_controls_require_a_project_panel_and_separate_grants() {
    use serde_json::json;
    let validate = |scope: &str, capability: &str, local: bool, with_entry: bool| {
        let mut archive = tar::Builder::new(Vec::new());
        let plugin = json!({"schemaVersion":2,"name":"Example","id":"worker-test","version":"1.0.0","engines":{"work":"*"},
            "contributions":[{"type":"ui","id":"panel","slot":"inspector.tabs","title":"Panel","scope":scope}],
            "background":{"activation":"project","permissions":["background.run","background.host.state.get"]}});
        let component = json!({"schemaVersion":1,"id":"worker-test","version":"1.0.0","title":"Worker","description":"Project worker",
            "panels":[{"id":"panel","title":"Panel","entry":"index.html","slot":"inspector.tabs","protocol":1}],
            "actions":{"test":{"capability":capability,"localOnly":local}}});
        add(&mut archive, "plugin.json", plugin.to_string().as_bytes());
        add(
            &mut archive,
            "panels/component.json",
            component.to_string().as_bytes(),
        );
        add(&mut archive, "panels/index.html", b"<p>worker</p>");
        if with_entry {
            add(
                &mut archive,
                "background/project.js",
                b"work.on('activate',()=>{})",
            );
        }
        Archive::parse(&archive.into_inner().unwrap(), HOST).is_ok()
    };
    for name in work_plugin_api::PROJECT_WORKER_CONTROLS {
        assert!(validate("project", name, true, true));
        assert!(!validate("project", name, false, true));
        assert!(!validate("device", name, true, true));
        assert!(!validate("project", name, true, false));
    }
    assert!(!validate("project", "desktop.runtime.start", true, true));
    assert!(!validate(
        "project",
        "background.host.state.get",
        true,
        true
    ));
}

#[test]
fn command_archive_requires_a_matching_interactive_target_and_explicit_permission() {
    let plugin = include_bytes!("../../../../examples/work-plugin-commands/plugin.json");
    let component = include_str!("../../../../examples/work-plugin-commands/panels/component.json");
    let html = include_bytes!("../../../../examples/work-plugin-commands/panels/tools.html");
    let parse = |component: Option<&str>| {
        let mut tar = tar::Builder::new(Vec::new());
        add(&mut tar, "plugin.json", plugin);
        if let Some(component) = component {
            add(&mut tar, "panels/component.json", component.as_bytes());
            add(&mut tar, "panels/tools.html", html);
        }
        Archive::parse(&tar.into_inner().unwrap(), "0.1.91")
    };
    assert!(parse(None).is_err());
    assert!(
        parse(Some(
            &component.replace("desktop.takeSlashCommand", "desktop.notify")
        ))
        .is_err()
    );
    let archive = parse(Some(component)).unwrap();
    assert!(archive.inspector_bundle().unwrap().is_interactive("tools"));
}

#[test]
fn contextual_action_archive_requires_the_actual_target_and_its_own_permission() {
    use serde_json::json;
    use work_plugin_api::{TAKE_SLASH_COMMAND, TAKE_UI_ACTION};
    let parse = |slot: &str, panel: &str, permission: Option<&str>| {
        let mut tar = tar::Builder::new(Vec::new());
        let plugin = json!({"schemaVersion":2,"name":"Review","id":"review","version":"1.0.0","engines":{"work":"*"},
        "contributions":[
            {"type":"ui","id":"review","slot":"editor.toolbar","title":"Review","scope":"project","action":{"type":"runAction","target":"view"}},
            {"type":"ui","id":"view","slot":slot,"title":"View","scope":"project"},
            {"type":"ui","id":"other","slot":slot,"title":"Other","scope":"project"}
        ]});
        add(&mut tar, "plugin.json", plugin.to_string().as_bytes());
        if let Some(permission) = permission {
            let component = json!({"schemaVersion":1,"id":"review","version":"1.0.0","title":"Review","description":"Review changes",
                "panels":[{"id":panel,"title":"View","entry":"index.html","slot":slot,"protocol":1}],
                "actions":{"take":{"capability":permission,"localOnly":true}}});
            add(
                &mut tar,
                "panels/component.json",
                component.to_string().as_bytes(),
            );
            add(&mut tar, "panels/index.html", b"<p>Review</p>");
        }
        Archive::parse(&tar.into_inner().unwrap(), HOST)
    };
    for slot in [
        "inspector.tabs",
        "workspace.center.tabs",
        "workspace.editor.tabs",
        "workspace.bottom.panels",
        "workspace.floating.panel",
    ] {
        let archive = parse(slot, "view", Some(TAKE_UI_ACTION)).unwrap();
        assert!(archive.inspector_bundle().unwrap().is_interactive("view"));
        for (panel, permission) in [
            ("view", None),
            ("view", Some(TAKE_SLASH_COMMAND)),
            ("other", Some(TAKE_UI_ACTION)),
        ] {
            assert!(
                parse(slot, panel, permission)
                    .err()
                    .unwrap()
                    .contains(TAKE_UI_ACTION)
            );
        }
    }
}

#[test]
fn selection_example_uses_bounded_actions_in_distinct_scopes() {
    let mut tar = tar::Builder::new(Vec::new());
    for (name, data) in [
        (
            "plugin.json",
            include_bytes!("../../../../examples/work-plugin-context/plugin.json").as_slice(),
        ),
        (
            "panels/component.json",
            include_bytes!("../../../../examples/work-plugin-context/panels/component.json")
                .as_slice(),
        ),
        (
            "panels/count.html",
            include_bytes!("../../../../examples/work-plugin-context/panels/count.html").as_slice(),
        ),
    ] {
        add(&mut tar, name, data);
    }
    let data = tar.into_inner().unwrap();
    assert!(Archive::parse(&data, "0.1.93").is_err());
    let archive = Archive::parse(&data, "0.1.94").unwrap();
    let bundle = archive.inspector_bundle().unwrap();
    assert!(bundle.is_interactive("chat") && bundle.is_interactive("editor"));
    assert_eq!(bundle.actions().len(), 1);
    assert_eq!(
        bundle.actions()["take"].capability,
        work_plugin_api::TAKE_UI_ACTION
    );
}

#[test]
fn quick_tools_example_covers_all_twelve_new_locations() {
    let mut tar = tar::Builder::new(Vec::new());
    for (name, data) in [
        (
            "plugin.json",
            include_bytes!("../../../../examples/work-plugin-quick-tools/plugin.json").as_slice(),
        ),
        (
            "panels/component.json",
            include_bytes!("../../../../examples/work-plugin-quick-tools/panels/component.json")
                .as_slice(),
        ),
        (
            "panels/preview.html",
            include_bytes!("../../../../examples/work-plugin-quick-tools/panels/preview.html")
                .as_slice(),
        ),
        (
            "panels/start.html",
            include_bytes!("../../../../examples/work-plugin-quick-tools/panels/start.html")
                .as_slice(),
        ),
    ] {
        add(&mut tar, name, data);
    }
    let data = tar.into_inner().unwrap();
    assert!(Archive::parse(&data, "0.1.93").is_err());
    let archive = Archive::parse(&data, "0.1.94").unwrap();
    let slots = archive
        .manifest()
        .contributions
        .iter()
        .filter_map(|c| match c {
            Contribution::Ui { slot, .. } => Some(slot),
            _ => None,
        })
        .collect::<std::collections::HashSet<_>>();
    assert_eq!(slots.len(), 12);
    let panel = archive.inspector_bundle().unwrap();
    assert!(panel.is_interactive("preview"));
    assert_eq!(
        panel.actions()["publish"].capability,
        work_plugin_api::SET_UI_ITEMS
    );
}

#[test]
fn panel_control_example_only_requests_its_button_grant() {
    let mut tar = tar::Builder::new(Vec::new());
    macro_rules! example {
        ($file:literal) => {
            include_bytes!(concat!("../../../../examples/work-plugin-controls/", $file))
        };
    }
    add(&mut tar, "plugin.json", example!("plugin.json"));
    add(
        &mut tar,
        "panels/component.json",
        example!("panels/component.json"),
    );
    add(
        &mut tar,
        "panels/client.json",
        example!("panels/client.json"),
    );
    add(
        &mut tar,
        "panels/counter.html",
        example!("panels/counter.html"),
    );
    let module = [
        include_bytes!("../sdk/work.mjs").as_slice(),
        b"\n",
        example!("counter.mjs"),
    ]
    .concat();
    add(&mut tar, "panels/client/counter.mjs", &module);
    let archive = Archive::parse(&tar.into_inner().unwrap(), "0.1.93").unwrap();
    let panel = archive.inspector_bundle().unwrap();
    assert_eq!(panel.actions().len(), 1);
    let publish = &panel.actions()["publish"];
    assert!(publish.local_only);
    assert_eq!(publish.capability, work_plugin_api::SET_UI_CONTROLS);
    assert!(panel.html("counter").unwrap().contains("registerUiButtons"));
}

#[test]
fn workbench_example_exercises_eighteen_slots_and_minimal_event_grants() {
    let mut tar = tar::Builder::new(Vec::new());
    macro_rules! file {
        ($path:literal) => {
            add(
                &mut tar,
                $path,
                include_bytes!(concat!(
                    "../../../../examples/work-plugin-workbench/",
                    $path
                )),
            )
        };
    }
    file!("plugin.json");
    file!("panels/component.json");
    file!("panels/project.html");
    file!("panels/session.html");
    let bytes = tar.into_inner().unwrap();
    assert!(Archive::parse(&bytes, "0.1.93").is_err());
    let archive = Archive::parse(&bytes, "0.1.94").unwrap();
    let slots = archive
        .manifest()
        .contributions
        .iter()
        .filter_map(|c| match c {
            Contribution::Ui { slot, .. } if !slot.is_panel() => Some(slot),
            _ => None,
        })
        .collect::<std::collections::HashSet<_>>();
    assert_eq!(slots.len(), 18);
    let bundle = archive.inspector_bundle().unwrap();
    assert_eq!(bundle.actions().len(), 2);
    assert!(bundle.actions()["events"].local_only);
    assert_eq!(
        bundle.actions()["events"].capability,
        work_plugin_api::OBSERVE_LIFECYCLE
    );
    assert_eq!(
        bundle.actions()["take"].capability,
        work_plugin_api::TAKE_UI_ACTION
    );
}

#[test]
fn outlets_example_round_trips_all_new_native_component_kinds() {
    let mut tar = tar::Builder::new(Vec::new());
    macro_rules! file {
        ($p:literal) => {
            add(
                &mut tar,
                $p,
                include_bytes!(concat!("../../../../examples/work-plugin-outlets/", $p)),
            )
        };
    }
    file!("plugin.json");
    file!("panels/component.json");
    file!("panels/receipt.html");
    let bytes = tar.into_inner().unwrap();
    assert!(Archive::parse(&bytes, "0.1.93").is_err());
    let archive = Archive::parse(&bytes, "0.1.94").unwrap();
    let components = archive
        .manifest()
        .contributions
        .iter()
        .filter_map(|item| match item {
            Contribution::Ui {
                component: Some(view),
                ..
            } => Some(
                serde_json::to_value(view).unwrap()["kind"]
                    .as_str()
                    .unwrap()
                    .to_string(),
            ),
            _ => None,
        })
        .collect::<std::collections::HashSet<_>>();
    assert_eq!(components.len(), 12);
    let panel = archive.inspector_bundle().unwrap();
    assert!(panel.is_interactive("device-receipt"));
    assert!(panel.is_interactive("project-receipt"));
    assert_eq!(panel.actions().len(), 1);
}

#[test]
fn checkpoint_actions_are_local_only_and_project_scoped() {
    use serde_json::{Value, json};
    let validate = |scope: &str, local: bool, host: &str| {
        let mut plugin: Value = serde_json::from_str(include_str!(
            "../../../../examples/work-plugin-checkpoints/plugin.json"
        ))
        .unwrap();
        let mut component: Value = serde_json::from_str(include_str!(
            "../../../../examples/work-plugin-checkpoints/panels/component.json"
        ))
        .unwrap();
        plugin["contributions"][0]["scope"] = json!(scope);
        component["actions"]["confirm"]["localOnly"] = json!(local);
        let mut archive = tar::Builder::new(Vec::new());
        add(&mut archive, "plugin.json", plugin.to_string().as_bytes());
        add(
            &mut archive,
            "panels/component.json",
            component.to_string().as_bytes(),
        );
        add(&mut archive, "panels/flow.html", b"<p>fixture</p>");
        Archive::parse(&archive.into_inner().unwrap(), host).is_ok()
    };
    assert!(validate("project", true, "0.1.94"));
    assert!(!validate("project", false, "0.1.94"));
    assert!(!validate("project", true, "0.1.93"));
    for scope in ["session", "device"] {
        assert!(!validate(scope, true, "0.1.94"));
    }
}

#[test]
fn live_cards_require_a_local_claim_renderer_and_session_panel() {
    use serde_json::{Value, json};
    let validate = |mutation: &str| {
        let mut plugin: Value = serde_json::from_str(include_str!(
            "../../../../examples/work-plugin-live-card/plugin.json"
        ))
        .unwrap();
        let mut bundle: Value = serde_json::from_str(include_str!(
            "../../../../examples/work-plugin-live-card/panels/component.json"
        ))
        .unwrap();
        match mutation {
            "remote" => bundle["actions"]["publish"]["localOnly"] = json!(false),
            "remote claim" => bundle["actions"]["claim"]["localOnly"] = json!(false),
            "no gesture" => {
                plugin["contributions"].as_array_mut().unwrap().remove(1);
            }
            "no renderer" => plugin["contributions"].as_array_mut().unwrap().truncate(2),
            "project" => {
                for i in 0..2 {
                    plugin["contributions"][i]["scope"] = json!("project");
                }
            }
            "ok" => (),
            _ => unreachable!(),
        }
        let mut archive = tar::Builder::new(Vec::new());
        add(&mut archive, "plugin.json", plugin.to_string().as_bytes());
        add(
            &mut archive,
            "panels/component.json",
            bundle.to_string().as_bytes(),
        );
        add(&mut archive, "panels/review.html", b"<p>fixture</p>");
        Archive::parse(&archive.into_inner().unwrap(), "0.1.94").map(|_| ())
    };
    validate("ok").unwrap();
    for invalid in [
        "remote",
        "remote claim",
        "no gesture",
        "no renderer",
        "project",
    ] {
        assert!(validate(invalid).is_err(), "{invalid}");
    }
}
