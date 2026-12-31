use super::*;
#[path = "../../../../../../tests/fixtures/provider_vault.rs"]
mod provider_vault;
use crate::workspace::test_tempdir as tempdir;
use work_node_api::api::ProviderApi;

fn mutate(store: &Store, request: &ProviderMutation) -> Result<ProviderReceipt, WorkspaceError> {
    super::mutate(store, request, &[], true)
}

#[test]
fn provider_contract_rejects_writes_the_probe_cannot_use() {
    let temp = tempdir();
    let store = store(temp.path());
    let before = snapshot(&store).unwrap().revision;
    for address in [
        "http:fixture.invalid",
        "https:///fixture.invalid",
        "https://@fixture.invalid",
        r"https://fixture.invalid\other",
    ] {
        let mut definition = def();
        definition.base_url = address.into();
        assert!(crate::provider_probe::endpoint(definition.api, address, "models").is_err());
        assert!(
            change(&store, ProviderAction::Upsert { definition }).is_err(),
            "{address}"
        );
        assert_eq!(snapshot(&store).unwrap().revision, before);
    }
}

#[test]
fn previously_saved_noncanonical_urls_can_be_corrected_without_losing_fields() {
    let old = json!({
        "baseUrl": "https:///fixture.invalid",
        "api": "openai-responses",
        "models": [],
        "extra": {"keep": true}
    });
    let original = project_definition(Path::new("."), "fixture", &old, &Value::Null).unwrap();
    let mut d = original.clone();
    assert!(validate(&d).is_err());
    d.base_url = "HTTPS://fixture.invalid/v1".into();
    validate(&d).unwrap();
    let fixed = merge_definition(Some(&old), &d, Some(&original), true);
    assert_eq!(fixed["extra"], old["extra"]);
    assert_eq!(fixed["baseUrl"], d.base_url);
    assert_eq!(
        project_definition(Path::new("."), "fixture", &fixed, &Value::Null),
        Some(d)
    );
}

#[test]
fn model_provider_table_reports_each_runtime_provider_once() {
    let output = "provider    model       context  max-out  thinking  images\r\n\
                  custom-api  model one   200K     16K      yes       no\r\n\
                  anthropic   claude      200K     16K      yes       yes\r\n\
                  custom-api  model two   32K      8K       no        no\r\n";
    assert_eq!(
        model_provider_ids(output),
        Some(vec!["anthropic".into(), "custom-api".into()]),
    );
    assert_eq!(model_provider_ids("No models available."), Some(vec![]));
    assert_eq!(model_provider_ids("unexpected output"), None);
    assert_eq!(
        model_provider_ids(&output.replace("custom-api", "bad/id")),
        None
    );
}

#[test]
fn settings_can_select_a_builtin_model_without_a_saved_definition() {
    let temp = tempdir();
    let store = store(temp.path());
    let provider = "built-in";
    let model = "shared/model";
    let request = ProviderMutation {
        expected_revision: snapshot(&store).unwrap().revision,
        action: ProviderAction::SetDefaultModel {
            thinking_level: None,
            id: provider.into(),
            model: model.into(),
        },
    };
    assert!(mutate(&store, &request).is_err());
    let options = model_table(
        "provider  model         context  max-out  thinking  images\n\
                              built-in  shared/model  32K      8K       no        no\n",
    )
    .unwrap();
    let saved = super::mutate(&store, &request, &options, true).unwrap();
    let defaults = saved.catalog.defaults.unwrap();
    assert_eq!(defaults.provider.as_deref(), Some(provider));
    assert_eq!(defaults.model.as_deref(), Some(model));
}

fn store(root: &Path) -> Store {
    provider_vault::install();
    Store {
        model_scan: Mutex::default(),
        root: Some(root.join("agent")),
        salt: [41; 32],
        gate: Arc::new(tokio::sync::Mutex::new(())),
        login: tokio::sync::Mutex::new(None),
    }
}
fn def() -> ProviderDefinition {
    ProviderDefinition {
        id: "isolated-gateway".into(),
        name: "Test gateway".into(),
        api: ProviderApi::OpenaiCompletions,
        base_url: "https://example.invalid/v1".into(),
        models: vec![ProviderModel {
            id: "test/model".into(),
            name: "Test".into(),
            reasoning: Some(true),
            supported_thinking_levels: None,
            input: None,
            context_window: Some(32768),
            max_tokens: Some(2048),
        }],
    }
}
fn change(s: &Store, action: ProviderAction) -> Result<ProviderReceipt, WorkspaceError> {
    let expected_revision = snapshot(s)?.revision;
    mutate(
        s,
        &ProviderMutation {
            expected_revision,
            action,
        },
    )
}
fn raw(s: &Store, name: &str) -> Value {
    document(read(s.root().unwrap(), name).unwrap().as_deref()).unwrap()
}
#[test]
fn remembers_default_thinking_in_native_settings() {
    let temp = tempdir();
    let store = store(temp.path());
    store.save_default_thinking("medium").unwrap();
    assert_eq!(
        raw(&store, "settings.json")["defaultThinkingLevel"],
        "medium"
    );

    let path = store.root().unwrap().join("settings.json");
    std::fs::write(
        &path,
        r#"{
        // Native settings permit line comments.
        "defaultThinkingLevel": "medium", "futureSetting": [true, "https://example.invalid"]
    }"#,
    )
    .unwrap();
    store.save_default_thinking("high").unwrap();
    assert_eq!(
        raw(&store, "settings.json"),
        json!({"defaultThinkingLevel": "high", "futureSetting": [true, "https://example.invalid"]})
    );

    std::fs::write(&path, "{ malformed").unwrap();
    assert!(store.save_default_thinking("low").is_err());
    assert_eq!(std::fs::read_to_string(path).unwrap(), "{ malformed");
}

#[test]
fn default_model_and_thinking_are_one_revision_checked_change() {
    let temp = tempdir();
    let store = store(temp.path());
    let mut definition = def();
    definition.models[0].supported_thinking_levels = Some(vec!["low".into(), "high".into()]);
    let set = |level: &str| ProviderAction::SetDefaultModel {
        id: "isolated-gateway".into(),
        model: "test/model".into(),
        thinking_level: Some(level.into()),
    };
    change(&store, ProviderAction::Upsert { definition }).unwrap();
    store.save_default_thinking("low").unwrap();
    let previous = snapshot(&store).unwrap().revision;
    assert!(change(&store, set("unknown")).is_err());
    assert_eq!(
        raw(&store, "settings.json"),
        json!({"defaultThinkingLevel":"low"})
    );
    let receipt = change(&store, set("high")).unwrap();
    assert_eq!(
        receipt.catalog.defaults.unwrap().thinking_level.as_deref(),
        Some("high")
    );
    assert_eq!(raw(&store, "settings.json")["defaultModel"], "test/model");
    assert_ne!(previous, receipt.catalog.revision);
    store.save_default_thinking("low").unwrap();
    assert!(
        mutate(
            &store,
            &ProviderMutation {
                expected_revision: receipt.catalog.revision,
                action: set("high")
            }
        )
        .is_err()
    );
    assert_eq!(raw(&store, "settings.json")["defaultThinkingLevel"], "low");
}

#[test]
fn saved_model_default_preserves_native_settings_and_confirms_on_readback() {
    let temp = tempdir();
    let s = store(temp.path());
    let definition = def();
    let provider = definition.id.clone();
    let model = definition.models[0].id.clone();
    change(&s, ProviderAction::Upsert { definition }).unwrap();
    let path = s.root().unwrap().join("settings.json");
    std::fs::write(&path, r#"{"theme":"dark"}"#).unwrap();
    let previous = snapshot(&s).unwrap().revision;
    let set_model = |model: &str| ProviderAction::SetDefaultModel {
        thinking_level: None,
        id: provider.clone(),
        model: model.into(),
    };
    assert!(change(&s, set_model("not-saved")).is_err());
    assert!(!change(&s, set_model(&model)).unwrap().requires_restart);
    assert!(
        mutate(
            &s,
            &ProviderMutation {
                expected_revision: previous,
                action: set_model(&model)
            }
        )
        .is_err()
    );
    s.save_default_thinking("high").unwrap();
    change(&s, set_model(&model)).unwrap();
    assert_eq!(
        raw(&s, "settings.json"),
        json!({"theme":"dark","defaultProvider":provider,"defaultModel":model,"defaultThinkingLevel":"high"})
    );
    let reopened = catalog(&snapshot(&store(temp.path())).unwrap())
        .defaults
        .unwrap();
    assert_eq!(reopened.provider.as_ref(), Some(&provider));
    assert_eq!(reopened.model.as_ref(), Some(&model));
    std::fs::write(&path, "{ malformed").unwrap();
    assert!(catalog(&snapshot(&s).unwrap()).defaults.is_none());
    assert!(change(&s, set_model(&model)).is_err());
    assert_eq!(std::fs::read_to_string(path).unwrap(), "{ malformed");
}

#[test]
fn read_is_lazy_and_crud_is_native_single_file_cas() {
    let temp = tempdir();
    let s = store(temp.path());
    let first = snapshot(&s).unwrap();
    assert_eq!(catalog(&first).providers.len(), 0);
    assert!(!s.root().unwrap().exists());
    let saved = change(&s, ProviderAction::Upsert { definition: def() }).unwrap();
    assert!(saved.requires_restart);
    assert_eq!(saved.catalog.providers[0].definition.as_ref(), Some(&def()));
    assert!(!saved.catalog.providers[0].config_key_present);
    assert!(!s.root().unwrap().join("auth.json").exists());
    assert!(
        mutate(
            &s,
            &ProviderMutation {
                expected_revision: first.revision,
                action: ProviderAction::RemoveConfig { id: def().id }
            }
        )
        .is_err()
    );
    let key = "!do-not-run $VAR ${SECRET} $(touch marker)";
    let keyed = change(
        &s,
        ProviderAction::SetKey {
            id: def().id,
            key: key.into(),
        },
    )
    .unwrap();
    let doc = raw(&s, "auth.json");
    let reference = doc[&def().id]["key"].as_str().unwrap();
    assert!(!doc.to_string().contains("do-not-run"));
    assert_eq!(vault::resolve(reference).as_deref(), Some(key));
    assert!(vault::active(
        s.root().unwrap(),
        &snapshot(&s).unwrap(),
        reference
    ));
    assert!(!vault::active(
        temp.path(),
        &snapshot(&s).unwrap(),
        reference
    ));
    assert!(
        !serde_json::to_string(&keyed)
            .unwrap()
            .contains("do-not-run")
    );
    assert!(!format!("{keyed:?}").contains("do-not-run"));
    assert!(!temp.path().join("marker").exists());
    let removed = change(&s, ProviderAction::RemoveConfig { id: def().id }).unwrap();
    assert!(!removed.catalog.providers[0].configured);
    assert_eq!(
        removed.catalog.providers[0].stored_credential,
        StoredCredential::ApiKey
    );
    let cleared = change(
        &s,
        ProviderAction::ClearCredential {
            id: def().id,
            location: CredentialLocation::Stored,
        },
    )
    .unwrap();
    assert!(cleared.catalog.providers.is_empty());
    assert!(vault::resolve(reference).is_none());
}
#[test]
fn upsert_with_key_writes_vault_reference_and_redacts_the_receipt() {
    let temp = tempdir();
    let s = store(temp.path());
    let root = s.root().unwrap();
    std::fs::create_dir_all(root).unwrap();
    let auth = b"{\n  \"isolated-gateway\": {\"type\": \"oauth\"}\n}\n";
    std::fs::write(root.join("auth.json"), auth).unwrap();
    let models = json!({"customRoot": 17, "providers": {"other": {"custom": true}}});
    std::fs::write(
        root.join("models.json"),
        serde_json::to_vec(&models).unwrap(),
    )
    .unwrap();

    let receipt = change(
        &s,
        ProviderAction::UpsertWithKey {
            definition: def(),
            key: "!atomic-fixture-key $VAR ${TEST_ONLY}".into(),
        },
    )
    .unwrap();
    assert!(receipt.requires_restart);
    let entry = &receipt.catalog.providers[0];
    assert_eq!(entry.definition.as_ref(), Some(&def()));
    assert!(entry.config_key_present);
    assert_eq!(entry.stored_credential, StoredCredential::OAuth);
    assert!(catalog(&snapshot(&s).unwrap()).providers[0].config_key_present);
    assert!(
        !serde_json::to_string(&receipt)
            .unwrap()
            .contains("atomic-fixture-key")
    );
    assert!(!format!("{receipt:?}").contains("atomic-fixture-key"));
    assert_eq!(std::fs::read(root.join("auth.json")).unwrap(), auth);

    let saved = raw(&s, "models.json");
    assert_eq!(saved["customRoot"], models["customRoot"]);
    assert_eq!(saved["providers"]["other"], models["providers"]["other"]);
    assert!(!saved.to_string().contains("atomic-fixture-key"));
    assert_eq!(
        vault::resolve(saved["providers"][&def().id]["apiKey"].as_str().unwrap()).as_deref(),
        Some("!atomic-fixture-key $VAR ${TEST_ONLY}")
    );
}

#[test]
fn upsert_with_key_rejects_invalid_input_without_writes_or_key_echo() {
    let temp = tempdir();
    let s = store(temp.path());
    for key in [
        String::new(),
        "invalid-fixture-key\n".into(),
        "x".repeat(8193),
    ] {
        let error = change(
            &s,
            ProviderAction::UpsertWithKey {
                definition: def(),
                key: key.clone(),
            },
        )
        .unwrap_err();
        let set_error = change(&s, ProviderAction::SetKey { id: def().id, key }).unwrap_err();
        assert_eq!(error.to_string(), set_error.to_string());
        assert!(!format!("{error:?}").contains("invalid-fixture-key"));
    }
    let mut invalid = def();
    invalid.base_url = "file:///invalid".into();
    assert!(
        change(
            &s,
            ProviderAction::UpsertWithKey {
                definition: invalid,
                key: "valid-fixture-key".into(),
            },
        )
        .is_err()
    );
    assert!(!s.root().unwrap().exists());
}

#[test]
fn upsert_with_key_preserves_both_files_at_storage_limits() {
    let temp = tempdir();
    let s = store(temp.path());
    let root = s.root().unwrap();
    let path = root.join("models.json");
    std::fs::create_dir_all(root).unwrap();
    std::fs::write(root.join("auth.json"), b"{}\n").unwrap();
    let providers: Map<_, _> = (0..MAX_PROVIDERS)
        .map(|i| (format!("fixture-{i}"), json!({})))
        .collect();
    for (original, diagnostic) in [
        (json!({"providers": providers}), "exceeds 1024 providers"),
        (
            json!({"padding": "p".repeat(usize::try_from(LIMIT).unwrap() - 64)}),
            "exceeds 2 MiB",
        ),
    ] {
        let bytes = serde_json::to_vec(&original).unwrap();
        std::fs::write(&path, &bytes).unwrap();
        let error = change(
            &s,
            ProviderAction::UpsertWithKey {
                definition: def(),
                key: "size-limit-fixture-key".into(),
            },
        )
        .unwrap_err();
        assert!(error.to_string().contains(diagnostic));
        assert!(!format!("{error:?}").contains("size-limit-fixture-key"));
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        assert_eq!(std::fs::read(root.join("auth.json")).unwrap(), b"{}\n");
        assert!(pending(&s).is_none());
    }
}

#[test]
fn upsert_with_key_uses_owner_scoped_cas_over_both_raw_files() {
    let temp = tempdir();
    let s = store(temp.path());
    let mut second = store(temp.path());
    second.salt = [42; 32];
    let saved = change(
        &s,
        ProviderAction::UpsertWithKey {
            definition: def(),
            key: "initial-cas-fixture-key".into(),
        },
    )
    .unwrap();
    let root = s.root().unwrap();
    let before = std::fs::read(root.join("models.json")).unwrap();
    assert!(!root.join("auth.json").exists());

    // Only the raw spelling of auth.json changes. The catalog still looks the same.
    std::fs::write(root.join("auth.json"), b"{}").unwrap();
    let old_revision = snapshot(&s).unwrap().revision;
    std::fs::write(root.join("auth.json"), b"{}\n").unwrap();
    let current = snapshot(&s).unwrap().revision;
    let foreign = snapshot(&second).unwrap().revision;
    assert_ne!(current, old_revision);
    assert_ne!(current, foreign);

    let mut definition = def();
    definition.name = "Unsaved revision".into();
    let action = ProviderAction::UpsertWithKey {
        definition,
        key: "unsaved-cas-fixture-key".into(),
    };
    for expected_revision in [saved.catalog.revision, old_revision, foreign] {
        let error = mutate(
            &s,
            &ProviderMutation {
                expected_revision,
                action: action.clone(),
            },
        )
        .unwrap_err();
        assert!(error.to_string().contains("provider catalog changed"));
        assert!(!format!("{error:?}").contains("unsaved-cas-fixture-key"));
    }
    assert_eq!(std::fs::read(root.join("models.json")).unwrap(), before);
    assert_eq!(std::fs::read(root.join("auth.json")).unwrap(), b"{}\n");
}

#[test]
fn edits_preserve_unrelated_fields_order_and_do_not_resolve_headers() {
    let temp = tempdir();
    let s = store(temp.path());
    std::fs::create_dir_all(s.root().unwrap()).unwrap();
    let source = r#"{ // retain semantic values, never resolve commands
      "customRoot":17,"providers":{"z":{"api":"openai-completions","baseUrl":"https://example.invalid/v1","models":[]},
      "isolated-gateway":{"api":"openai-completions","baseUrl":"https://example.invalid/v1","apiKey":"secret-value","headers":{"Authorization":"!do-not-run"},"models":[{"id":"test/model","compat":{"requiresReasoningContentOnAssistantMessages":true},"headers":{"x":"secret-header"}}]},"a":{"models":[]}}}"#;
    std::fs::write(s.root().unwrap().join("models.json"), source).unwrap();
    let result = change(&s, ProviderAction::Upsert { definition: def() }).unwrap();
    let output = serde_json::to_string(&result).unwrap();
    assert!(!output.contains("secret-value"));
    assert!(!output.contains("secret-header"));
    assert!(!output.contains("do-not-run"));
    let m = raw(&s, "models.json");
    assert_eq!(m["customRoot"], 17);
    assert_eq!(
        m["providers"]
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect::<Vec<_>>(),
        ["z", "isolated-gateway", "a"]
    );
    assert_eq!(m["providers"][&def().id]["apiKey"], "secret-value");
    assert_eq!(
        m["providers"][&def().id]["headers"]["Authorization"],
        "!do-not-run"
    );
    assert_eq!(
        m["providers"][&def().id]["models"][0]["compat"]["requiresReasoningContentOnAssistantMessages"],
        true
    );
    change(
        &s,
        ProviderAction::ClearCredential {
            id: def().id,
            location: CredentialLocation::Config,
        },
    )
    .unwrap();
    assert!(
        raw(&s, "models.json")["providers"][&def().id]
            .get("apiKey")
            .is_none()
    );
}
#[test]
fn invalid_input_and_external_changes_preserve_all_bytes() {
    let temp = tempdir();
    let s = store(temp.path());
    for endpoint in [
        "file:///secret",
        "https://user:secret@example.invalid",
        "https://example.invalid?token=secret",
        "https://example.invalid/#secret",
        "https://example.invalid/\n",
    ] {
        let mut d = def();
        d.base_url = endpoint.into();
        assert!(change(&s, ProviderAction::Upsert { definition: d }).is_err());
    }
    let mut d = def();
    d.models.push(d.models[0].clone());
    assert!(change(&s, ProviderAction::Upsert { definition: d }).is_err());
    assert!(!s.root().unwrap().exists());
    change(&s, ProviderAction::Upsert { definition: def() }).unwrap();
    let before = snapshot(&s).unwrap();
    let path = s.root().unwrap().join("models.json");
    let bytes = b"{broken secret-value";
    std::fs::write(&path, bytes).unwrap();
    let error = mutate(
        &s,
        &ProviderMutation {
            expected_revision: before.revision.clone(),
            action: ProviderAction::RemoveConfig { id: def().id },
        },
    )
    .unwrap_err();
    assert!(!error.to_string().contains("secret-value"));
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    std::fs::write(&path, "{}").unwrap();
    assert!(
        mutate(
            &s,
            &ProviderMutation {
                expected_revision: before.revision,
                action: ProviderAction::RemoveConfig { id: def().id }
            }
        )
        .is_err()
    );
}
#[test]
fn clearing_absent_source_never_invents_a_null_provider() {
    let temp = tempdir();
    let s = store(temp.path());
    change(
        &s,
        ProviderAction::ClearCredential {
            id: "absent".into(),
            location: CredentialLocation::Config,
        },
    )
    .unwrap();
    assert_eq!(raw(&s, "models.json"), json!({}));
    assert!(catalog(&snapshot(&s).unwrap()).providers.is_empty());
}
#[test]
fn revision_is_owner_salted_and_replaced_files_are_private() {
    let temp = tempdir();
    let s = store(temp.path());
    let mut second = store(temp.path());
    second.salt = [42; 32];
    assert_ne!(
        snapshot(&s).unwrap().revision,
        snapshot(&second).unwrap().revision
    );
    change(
        &s,
        ProviderAction::SetKey {
            id: "openai".into(),
            key: "test-only".into(),
        },
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(s.root().unwrap().join("auth.json"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
    }
    assert_eq!(
        std::fs::read_dir(s.root().unwrap())
            .unwrap()
            .filter(|p| p
                .as_ref()
                .unwrap()
                .file_name()
                .to_string_lossy()
                .ends_with(".tmp"))
            .count(),
        0
    );
}
#[cfg(unix)]
#[test]
fn links_and_special_files_are_not_followed() {
    let temp = tempdir();
    let s = store(temp.path());
    std::fs::create_dir_all(s.root().unwrap()).unwrap();
    let outside = temp.path().join("outside");
    std::fs::write(&outside, "{}").unwrap();
    std::os::unix::fs::symlink(&outside, s.root().unwrap().join("auth.json")).unwrap();
    assert!(snapshot(&s).is_err());
    assert!(
        change(
            &s,
            ProviderAction::SetKey {
                id: "openai".into(),
                key: "test".into()
            }
        )
        .is_err()
    );
    assert_eq!(std::fs::read_to_string(&outside).unwrap(), "{}");
}

#[test]
fn duplicate_json_keys_fail_closed_without_loss_or_secret_echo() {
    for source in [
        r#"{"providers":{},"providers":{"secret-id":{}}}"#,
        r#"{"provider":{"key":"private-value","key":"other"}}"#,
    ] {
        let error = document(Some(source.as_bytes())).err().unwrap();
        assert!(!error.to_string().contains("private-value"));
    }
    assert_eq!(
        document(Some(
            b"{\"providers\":{},// comment\n\"url\":\"https://example.invalid//quoted\"}"
        ))
        .unwrap()["url"],
        "https://example.invalid//quoted"
    );
}

#[test]
fn incompatible_optional_fields_are_readonly_and_never_overwritten() {
    let temp = tempdir();
    let s = store(temp.path());
    change(&s, ProviderAction::Upsert { definition: def() }).unwrap();
    for (field, value) in [
        ("contextWindow", json!("32768")),
        ("reasoning", json!("custom")),
        ("name", json!({"advanced":true})),
        ("maxTokens", json!(-1)),
    ] {
        let mut doc = raw(&s, "models.json");
        doc["providers"][&def().id]["models"][0][field] = value;
        let bytes = serde_json::to_vec(&doc).unwrap();
        let path = s.root().unwrap().join("models.json");
        std::fs::write(&path, &bytes).unwrap();
        let entry = catalog(&snapshot(&s).unwrap()).providers.remove(0);
        assert!(entry.definition.is_none());
        let plain_error = change(&s, ProviderAction::Upsert { definition: def() }).unwrap_err();
        let keyed_error = change(
            &s,
            ProviderAction::UpsertWithKey {
                definition: def(),
                key: "conflict-fixture-key".into(),
            },
        )
        .unwrap_err();
        assert_eq!(plain_error.to_string(), keyed_error.to_string());
        assert!(!format!("{keyed_error:?}").contains("conflict-fixture-key"));
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        assert!(!s.root().unwrap().join("auth.json").exists());
        std::fs::write(&path, "{}").unwrap();
        change(&s, ProviderAction::Upsert { definition: def() }).unwrap();
    }
}
#[test]
fn unrelated_edits_preserve_absence_null_and_model_advanced_identity() {
    let temp = tempdir();
    let s = store(temp.path());
    std::fs::create_dir_all(s.root().unwrap()).unwrap();
    let original = json!({"providers":{def().id:{"api":"openai-completions","baseUrl":"https://example.invalid/v1","models":[{"id":"test/model","reasoning":null,"maxTokens":null,"input":["text","future-modality"],"supportedThinkingLevels":{"advanced":true},"compat":{"custom":true},"headers":{"x":"unchanged-secret"}}]}}});
    std::fs::write(
        s.root().unwrap().join("models.json"),
        serde_json::to_vec(&original).unwrap(),
    )
    .unwrap();
    let mut d = catalog(&snapshot(&s).unwrap()).providers[0]
        .definition
        .clone()
        .unwrap();
    assert_eq!(d.models[0].input, None);
    assert_eq!(d.models[0].supported_thinking_levels, None);
    d.name = "Only provider name changed".into();
    change(&s, ProviderAction::Upsert { definition: d }).unwrap();
    assert_eq!(
        raw(&s, "models.json")["providers"][&def().id]["models"],
        original["providers"][&def().id]["models"]
    );
}

#[test]
fn native_capabilities_round_trip_and_survive_older_upserts() {
    let temp = tempdir();
    let s = store(temp.path());
    let mut definition = def();
    let model = &mut definition.models[0];
    model.input = Some(vec!["text".into(), "image".into()]);
    let levels = [
        "Minimal",
        "low",
        "medium",
        "high",
        "xhigh",
        "ultra",
        "persistent",
    ];
    model.supported_thinking_levels = Some(levels.map(String::from).to_vec());
    model.max_tokens = None;
    change(
        &s,
        ProviderAction::Upsert {
            definition: definition.clone(),
        },
    )
    .unwrap();
    let persisted = raw(&s, "models.json");
    let entry = &persisted["providers"][&definition.id]["models"][0];
    assert_eq!(entry["input"], json!(["text", "image"]));
    assert_eq!(entry["supportedThinkingLevels"], json!(levels));
    assert_eq!(entry["contextWindow"], 32768);
    assert!(entry.get("maxTokens").is_none());
    assert_eq!(
        catalog(&snapshot(&s).unwrap()).providers[0]
            .definition
            .as_ref(),
        Some(&definition)
    );

    // Older clients omit list fields when saving an unrelated edit.
    let mut legacy = serde_json::to_value(&definition).unwrap();
    let model = legacy["models"][0].as_object_mut().unwrap();
    model.remove("input");
    model.remove("supportedThinkingLevels");
    legacy["name"] = json!("Renamed");
    change(
        &s,
        ProviderAction::Upsert {
            definition: serde_json::from_value(legacy).unwrap(),
        },
    )
    .unwrap();
    assert_eq!(
        &raw(&s, "models.json")["providers"][&definition.id]["models"][0],
        entry
    );
}

#[test]
fn custom_provider_and_model_headers_are_private_in_catalogs_and_capability_updates() {
    let temp = tempdir();
    let s = store(temp.path());
    let mut definition = def();
    let mut provider = serde_json::to_value(&definition).unwrap();
    provider["headers"] = json!({"X-Tenant":"Basic tenant$$value", "X-Empty":""});
    provider["models"][0]["headers"] = json!({"X-Region":"image"});
    provider["models"][0]["supportedThinkingLevels"] = json!(["echo-tenant$value"]);
    provider["models"][0]["input"] = json!(["text", "image"]);
    let bytes = serde_json::to_vec(&json!({"providers":{&definition.id:provider}})).unwrap();
    let path = s.root().unwrap().join("models.json");
    std::fs::create_dir_all(s.root().unwrap()).unwrap();
    std::fs::write(&path, &bytes).unwrap();
    let catalog = catalog(&snapshot(&s).unwrap());
    assert_eq!(catalog.providers[0].definition.as_ref(), Some(&definition));

    for (levels, input) in [
        (Some(vec!["echo-tenant$value".into()]), None),
        (Some(vec!["echo-tenant$$value".into()]), None),
        (None, Some(vec!["image".into()])),
    ] {
        definition.models[0].supported_thinking_levels = levels;
        definition.models[0].input = input;
        assert!(
            change(
                &s,
                ProviderAction::Upsert {
                    definition: definition.clone()
                }
            )
            .is_err()
        );
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
    }
    definition.models[0].input = Some(vec!["text".into()]);
    definition.models[0].supported_thinking_levels = Some(vec!["high".into()]);
    let receipt = change(
        &s,
        ProviderAction::Upsert {
            definition: definition.clone(),
        },
    )
    .unwrap();
    assert_eq!(
        receipt.catalog.providers[0].definition.as_ref(),
        Some(&definition)
    );
}

#[test]
fn invalid_native_efforts_stay_private_and_invalid_updates_leave_the_file_intact() {
    let temp = tempdir();
    let s = store(temp.path());
    let mut definition = def();
    change(
        &s,
        ProviderAction::UpsertWithKey {
            definition: definition.clone(),
            key: "stored$secret".into(),
        },
    )
    .unwrap();
    let original = raw(&s, "models.json");
    for invalid in [
        vec!["bad token".into()],
        vec!["a\n".into()],
        vec!["a\u{2067}".into()],
        vec!["é".repeat(33)],
        vec!["prefix-stored$secret".into()],
        vec!["prefix-stored$$secret".into()],
        vec!["dup".into(); 2],
        (0..33).map(|n| n.to_string()).collect(),
    ] {
        let mut document = original.clone();
        let provider = &mut document["providers"][&definition.id];
        provider["models"][0]["supportedThinkingLevels"] = json!(invalid);
        assert!(
            project_definition(s.root().unwrap(), &definition.id, provider, &Value::Null)
                .unwrap()
                .models[0]
                .supported_thinking_levels
                .is_none()
        );
        definition.models[0].supported_thinking_levels = Some(invalid);
        assert!(
            change(
                &s,
                ProviderAction::Upsert {
                    definition: definition.clone()
                }
            )
            .is_err()
        );
        assert_eq!(raw(&s, "models.json"), original);
    }
}

#[test]
fn key_rotation_preserves_the_prior_reference_until_publication_and_rejects_rebinding() {
    let temp = tempdir();
    let s = store(temp.path());
    let set = |key: &str| {
        change(
            &s,
            ProviderAction::SetKey {
                id: def().id,
                key: key.into(),
            },
        )
    };
    set("old-fixture").unwrap();
    let first = raw(&s, "auth.json");
    let reference = first[&def().id]["key"].as_str().unwrap();
    provider_vault::LOCKED.set(true);
    assert!(set("next-fixture").is_err());
    assert!(probe::provider_key(&snapshot(&s).unwrap(), &def().id).is_err());
    assert_eq!(raw(&s, "auth.json"), first);
    provider_vault::LOCKED.set(false);
    let mut state = snapshot(&s).unwrap();
    assert_eq!(
        probe::provider_key(&state, &def().id).unwrap().as_deref(),
        Some("old-fixture")
    );
    state.auth["malformed"] = first[&def().id].clone();
    assert!(probe::provider_key(&state, "malformed").is_err());
    assert!(vault::resolve(&format!("{reference} extra")).is_none());
    set("next-fixture").unwrap();
    assert!(vault::resolve(reference).is_none());
    assert_eq!(
        probe::provider_key(&snapshot(&s).unwrap(), &def().id)
            .unwrap()
            .as_deref(),
        Some("next-fixture")
    );
    assert!(!raw(&s, "auth.json").to_string().contains("fixture"));
}
#[test]
fn review_failed_credential_clear_can_be_retried_after_unlock() {
    let temp = tempdir();
    let s = store(temp.path());
    change(
        &s,
        ProviderAction::SetKey {
            id: def().id,
            key: "offline-fixture".into(),
        },
    )
    .unwrap();
    let prior = raw(&s, "auth.json");
    let old = prior[&def().id]["key"].as_str().unwrap();
    let clear = || {
        change(
            &s,
            ProviderAction::ClearCredential {
                id: def().id,
                location: CredentialLocation::Stored,
            },
        )
    };
    provider_vault::LOCKED.set(true);
    let failed = clear();
    provider_vault::LOCKED.set(false);
    assert!(failed.is_err());
    assert_eq!(raw(&s, "auth.json"), prior);
    assert!(vault::resolve(old).is_some());
    clear().unwrap();
    assert!(raw(&s, "auth.json").get(&def().id).is_none());
    assert!(vault::resolve(old).is_none());
}

fn pending(s: &Store) -> Option<PathBuf> {
    std::fs::read_dir(s.root().unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|p| p.extension().is_some_and(|ext| ext == "pending"))
}

fn set_fixture(s: &Store, id: &str) -> String {
    change(
        s,
        ProviderAction::SetKey {
            id: id.into(),
            key: "stored-fixture".into(),
        },
    )
    .unwrap();
    raw(s, "auth.json")[id]["key"].as_str().unwrap().to_owned()
}

#[test]
fn failed_clear_resumes_only_for_authorized_scope_after_restart() {
    let temp = tempdir();
    let s = store(temp.path());
    let id = def().id;
    let old = set_fixture(&s, &id);
    let other = set_fixture(&s, "other");
    let clear = ProviderAction::ClearCredential {
        id: id.clone(),
        location: CredentialLocation::Stored,
    };
    let revision = snapshot(&s).unwrap().revision;
    provider_vault::FAIL_DELETE.set(true);
    let failed = change(&s, clear.clone());
    provider_vault::FAIL_DELETE.set(false);
    assert!(failed.is_err());
    assert!(raw(&s, "auth.json").get(&id).is_none());
    let path = pending(&s).unwrap();
    let journal = std::fs::read_to_string(&path).unwrap();
    assert!(!journal.contains("fixture"));
    assert!(!journal.contains(other.rsplit_once(' ').unwrap().1));
    assert!(
        mutate(
            &s,
            &ProviderMutation {
                expected_revision: revision,
                action: clear.clone()
            }
        )
        .is_err()
    );
    change(
        &s,
        ProviderAction::ClearCredential {
            id: id.clone(),
            location: CredentialLocation::Config,
        },
    )
    .unwrap();
    assert!(vault::resolve(&old).is_some());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), journal);

    let mut restarted = store(temp.path());
    restarted.salt = [82; 32];
    change(&restarted, clear).unwrap();
    assert!(vault::resolve(&old).is_none());
    assert!(vault::resolve(&other).is_some());
    assert_eq!(raw(&restarted, "auth.json")["other"]["key"], other);
    assert!(!path.exists());
}

#[test]
fn rotation_checks_delete_readback_and_retries_without_touching_stored_key() {
    let temp = tempdir();
    let s = store(temp.path());
    let id = def().id;
    let stored = set_fixture(&s, &id);
    let rotate = |key: &str| {
        change(
            &s,
            ProviderAction::UpsertWithKey {
                definition: def(),
                key: key.into(),
            },
        )
    };
    let selected = || {
        raw(&s, "models.json")["providers"][&id]["apiKey"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    rotate("first-fixture").unwrap();
    let old = selected();
    provider_vault::IGNORE_DELETE.set(true);
    let failed = rotate("next-fixture");
    provider_vault::IGNORE_DELETE.set(false);
    assert!(failed.is_err());
    let new = selected();
    assert_ne!(old, new);
    assert!(vault::resolve(&old).is_some());
    assert!(matches!(
        vault::resolve(&new).as_deref(),
        Some("next-fixture")
    ));
    assert!(
        !std::fs::read_to_string(pending(&s).unwrap())
            .unwrap()
            .contains("fixture")
    );
    rotate("final-fixture").unwrap();
    assert!(vault::resolve(&old).is_none());
    assert!(vault::resolve(&new).is_none());
    let last = selected();
    assert!(matches!(
        vault::resolve(&last).as_deref(),
        Some("final-fixture")
    ));
    change(&s, ProviderAction::RemoveConfig { id }).unwrap();
    assert!(vault::resolve(&last).is_none());
    assert!(vault::resolve(&stored).is_some());
    assert!(pending(&s).is_none());
}

#[test]
fn partial_vault_write_preserves_configuration_and_reclaims_unpublished_key() {
    let temp = tempdir();
    let s = store(temp.path());
    let id = def().id;
    let prior = set_fixture(&s, &id);
    let original = read(s.root().unwrap(), "auth.json").unwrap();
    provider_vault::FAIL_AFTER_SET.set(true);
    provider_vault::FAIL_DELETE.set(true);
    let failed = change(
        &s,
        ProviderAction::SetKey {
            id: id.clone(),
            key: "unpublished-fixture".into(),
        },
    );
    provider_vault::FAIL_AFTER_SET.set(false);
    provider_vault::FAIL_DELETE.set(false);
    assert!(!format!("{:?}", failed.unwrap_err()).contains("unpublished-fixture"));
    assert_eq!(read(s.root().unwrap(), "auth.json").unwrap(), original);
    let data = std::fs::read_to_string(pending(&s).unwrap()).unwrap();
    assert!(!data.contains("fixture"));
    let names: [String; 2] = serde_json::from_str(&data).unwrap();
    let orphan = prior.replace(&names[0], &names[1]);
    assert!(matches!(
        vault::resolve(&orphan).as_deref(),
        Some("unpublished-fixture")
    ));
    let saved = set_fixture(&s, &id);
    assert!(vault::resolve(&orphan).is_none());
    assert!(vault::resolve(&prior).is_none());
    assert!(vault::resolve(&saved).is_some());
    assert!(pending(&s).is_none());
}

#[test]
fn interrupted_rotation_rechecks_disk_and_rejects_forged_cleanup_records() {
    let temp = tempdir();
    let s = store(temp.path());
    let id = def().id;
    let prior = set_fixture(&s, &id);
    let foreign = set_fixture(&s, "another");
    let other_temp = tempdir();
    let other = set_fixture(&store(other_temp.path()), &id);
    change(
        &s,
        ProviderAction::UpsertWithKey {
            definition: def(),
            key: "config-fixture".into(),
        },
    )
    .unwrap();
    let config = raw(&s, "models.json")["providers"][&id]["apiKey"]
        .as_str()
        .unwrap()
        .to_owned();
    let scope = vault::Change::stored(&id);
    let before = snapshot(&s).unwrap();
    let staged = {
        let _lock = lock_provider_files(&s).unwrap();
        scope.prepare(&s, &before, "interrupted-fixture").unwrap()
    };
    let path = pending(&s).unwrap();
    let original = std::fs::read(&path).unwrap();
    let account = |raw: &str| raw.rsplit_once(' ').unwrap().1.to_owned();
    let restarted = store(temp.path());
    let _lock = lock_provider_files(&restarted).unwrap();
    for bad in [
        account(&foreign),
        account(&other),
        account(&config),
        "malformed".into(),
    ] {
        let forged = json!([account(&staged), bad]);
        std::fs::write(&path, forged.to_string()).unwrap();
        assert!(scope.recover(&restarted, &before).is_err());
        assert!(vault::resolve(&staged).is_some());
    }
    #[cfg(unix)]
    {
        let outside = temp.path().join("unrelated");
        std::fs::write(&outside, &original).unwrap();
        std::fs::remove_file(&path).unwrap();
        std::os::unix::fs::symlink(&outside, &path).unwrap();
        assert!(scope.recover(&restarted, &before).is_err());
        assert!(vault::resolve(&staged).is_some());
        assert_eq!(std::fs::read(&outside).unwrap(), original);
        std::fs::remove_file(&path).unwrap();
    }
    std::fs::write(&path, original).unwrap();
    let mut auth = before.auth.clone();
    auth[&id]["key"] = json!(staged);
    write_one(&restarted, &before, "auth.json", &auth).unwrap();
    assert!(scope.recover(&restarted, &before).is_err());
    assert!(vault::resolve(&staged).is_some());
    scope
        .recover(&restarted, &snapshot(&restarted).unwrap())
        .unwrap();
    assert!(!path.exists());
    assert!(vault::resolve(&prior).is_none());
    for kept in [&staged, &foreign, &other, &config] {
        assert!(vault::resolve(kept).is_some());
    }
}

#[test]
fn full_auth_file_rejects_new_entries_but_allows_rotation() {
    let temp = tempdir();
    let s = store(temp.path());
    let prior = set_fixture(&s, "existing");
    let mut auth = raw(&s, "auth.json");
    for i in 1..MAX_PROVIDERS {
        auth[format!("fixture-{i}")] = json!({});
    }
    std::fs::write(s.root().unwrap().join("auth.json"), auth.to_string()).unwrap();
    assert!(
        change(
            &s,
            ProviderAction::SetKey {
                id: "extra".into(),
                key: "extra-fixture".into()
            }
        )
        .is_err()
    );
    assert_eq!(raw(&s, "auth.json"), auth);
    assert!(pending(&s).is_none());
    let saved = set_fixture(&s, "existing");
    assert!(vault::resolve(&prior).is_none());
    assert!(vault::resolve(&saved).is_some());
}

#[test]
fn native_login_cleanup_can_resume_after_deletion_before_journal_removal() {
    let temp = tempdir();
    let s = store(temp.path());
    let id = def().id;
    let prior = set_fixture(&s, &id);
    let _lock = lock_provider_files(&s).unwrap();
    let scope = vault::Change::stored(&id);
    let before = snapshot(&s).unwrap();
    scope.begin(&s, &before).unwrap();
    let path = pending(&s).unwrap();
    let journal = std::fs::read(&path).unwrap();
    let mut auth = before.auth.clone();
    auth[&id] = json!({"type":"oauth", "expires":42});
    write_one(&s, &before, "auth.json", &auth).unwrap();
    let saved = snapshot(&s).unwrap();
    scope.recover(&s, &saved).unwrap();
    assert!(vault::resolve(&prior).is_none());
    std::fs::write(&path, journal).unwrap();
    scope.recover(&s, &saved).unwrap();
    assert!(!path.exists());
    assert_eq!(raw(&s, "auth.json"), auth);
}

#[test]
fn removing_or_rotating_a_moved_reader_cleans_only_its_own_account() {
    for rotate in [false, true] {
        let temp = tempdir();
        let s = store(temp.path());
        let id = def().id;
        let prior = set_fixture(&s, &id);
        let other = set_fixture(&s, "other");
        let before = snapshot(&s).unwrap();
        let mut auth = before.auth.clone();
        let reader = std::env::current_exe().unwrap();
        let moved = prior.replacen(
            reader.file_name().unwrap().to_str().unwrap(),
            "previous-reader",
            1,
        );
        assert_ne!(moved, prior);
        assert!(vault::resolve(&moved).is_none());
        auth[&id]["key"] = json!(moved);
        write_one(&s, &before, "auth.json", &auth).unwrap();
        if rotate {
            let new = set_fixture(&s, &id);
            assert!(vault::resolve(&new).is_some());
        } else {
            change(
                &s,
                ProviderAction::ClearCredential {
                    id,
                    location: CredentialLocation::Stored,
                },
            )
            .unwrap();
        }
        assert!(vault::resolve(&other).is_some());
        assert!(
            vault::resolve(&prior).is_none(),
            "obsolete account survived cleanup"
        );
        assert!(pending(&s).is_none());
    }
}

#[test]
fn catalog_redaction_does_not_open_another_providers_vault_entry() {
    let temp = tempdir();
    let s = store(temp.path());
    let reference = set_fixture(&s, "original");
    let mut state = snapshot(&s).unwrap();
    let item = json!({"api":"openai-completions","baseUrl":"https://fixture.invalid/v1","models":[{"id":"fixture"}]});
    state.models = json!({"providers":{"original":item}});
    provider_vault::READS.set(0);
    let _ = catalog(&state);
    assert_eq!(provider_vault::READS.get(), 1);
    state.models = json!({"providers":{"other":item}});
    state.auth["other"] = json!({"type":"api_key","key":reference});
    provider_vault::READS.set(0);
    let _ = catalog(&state);
    assert_eq!(provider_vault::READS.get(), 0);
    state.auth.as_object_mut().unwrap().remove("other");
    state.models = json!({"providers":{"original":item}});
    state.models["providers"]["original"]["apiKey"] = json!(reference);
    state.auth.as_object_mut().unwrap().remove("original");
    let _ = catalog(&state);
    assert_eq!(provider_vault::READS.get(), 0);
}
