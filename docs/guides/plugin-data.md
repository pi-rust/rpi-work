# Private plugin records and scoped settings

[简体中文](plugin-data.zh-CN.md) · [SDK types](../../crates/foundation/work-plugin-api/sdk/scoped-data.d.mts)

Use these panel actions for small, **non-sensitive** local values. Each action needs a separate grant for the installed archive. Declare `localOnly: true` in each component action. The host selects the current local project or project and session pair. A panel cannot choose another target, request SQL or supply a file path. Refuse the call when the binding is stale or remote. Older hosts without these actions cannot load a component that requires them. Existing `desktop.storage.*` data stays separate.

The host uses a private SQLite file per plugin. Archive digest, settings directory, project, optional session and partition identify the data. A different archive starts empty. Uninstalling leaves the data on disk. Reinstalling the same bytes with a fresh grant can reopen it. Old panel instances cannot use the new grant. A session never inherits project values. Store credentials through the dedicated credential service. SQLite stores these JSON values in plaintext. Checks for common credential names and formats cannot detect every secret.

## Clear one partition on this device

Connect to the local node and select the project or session. In **Settings → Integrations → Plugin management**, find the enabled plugin and look for **Clear local data**. Choose one scope and one category. Check the plugin ID, archive SHA-256, project and optional session IDs, item count and partition version. **Clear permanently** deletes all stored items in that partition. Cancel to keep them. An empty partition requires no confirmation and stays unchanged.

| Category | Required existing grant | Effect |
| --- | --- | --- |
| Records | `desktop.data.commit` | Remove the selected scope’s ordinary records. |
| Setting overrides | `desktop.scopedConfig.commit` | Restore manifest defaults by removing saved overrides. |
| Encrypted document | `desktop.vault.clear` | Delete the SQLite ciphertext without decrypting it or accessing the system credential store. |

Controls require a matching local panel scope and grant. They are unavailable for development plugins and in safe mode. This desktop action adds no panel capability. It leaves other scopes, archive versions, plugins, tasks, devices, `desktop.storage.*`, backups and credentials untouched. It does not uninstall the plugin or revoke permissions. The plugin can write new data after reading the new version.

The host rechecks the registration, grants, panel digest, database identity and preview. It removes the selected rows, advances the retained version and verifies the result in a single transaction. Older writes fail. If the selection changes or verification fails, review the current data again before deciding whether to retry.

## Read and commit

For example, declare these actions in the component's `actions` object.

```json
{
  "readMode": {"capability":"desktop.scopedConfig.get","localOnly":true},
  "setMode": {"capability":"desktop.scopedConfig.commit","localOnly":true}
}
```

Declare the corresponding `configuration` field in the schema 2 plugin manifest.

```json
{"mode":{"type":"choice","label":"View","options":["full","compact"],"default":"full"}}
```

Only `toggle` and `choice` settings are supported here. A successful batch increments the version once, including when deleting a missing key. All keys in one partition share a version, initially `0`. Records and settings have independent versions. Read the current version before making changes.

```js
const current = await panel.call('readMode', {key: 'mode'});
await panel.call('setMode', {
  expectedVersion: current.version,
  changes: [{key: 'mode', value: 'compact'}]
});
```

| Capability | Request | Result |
| --- | --- | --- |
| `desktop.data.get` | `{key}` | `{version,found,value}`. A missing record returns `false` and `null`. A stored JSON `null` returns `true`. |
| `desktop.data.list` | `{after?,limit?}` | `{version,keys,next}` in binary key order. Pass `next` as the exclusive `after` cursor until `null`. Default 32, range 1–64. Restart if the version changes. |
| `desktop.data.commit` | `{expectedVersion,changes}` | `{version}` after all puts and deletes succeed. |
| `desktop.scopedConfig.get` | `{key}` | `{version,found,value}`. Missing overrides return `false` and the manifest default. |
| `desktop.scopedConfig.commit` | `{expectedVersion,changes}` | `{version}`. A delete resets the field to its default. |
| `desktop.scopedConfig.export` | `{keys}` | `{version,backup}` containing only selected effective values. |
| `desktop.scopedConfig.import` | `{expectedVersion,keys,backup}` | `{version}` after restoring exactly the selected subset. |

Use 1–32 distinct keys in a batch or selection. Each change is either `{key,value}` or `{key,delete:true}`. Keys are nonblank, at most 128 UTF-8 bytes, without control characters. The host accepts up to 15 KiB of compact JSON per request, 16 nesting levels including the envelope, and 8 KiB per encoded value. All scopes and archives of the same plugin share a ceiling of 2,048 records, 4 MiB of encoded keys and values, and a 16 MiB database. Unknown fields and invalid types fail the entire request.

## Back up and restore selected settings

Obtain explicit user confirmation for both operations. Show the exact selection and the values to restore. After confirmation, recheck the original panel, local binding, registry revision and capability. Discard replies to a replaced panel. An export can initialize the local database. The backup object has the form `{format:1,binding,values:[{key,value}]}`. Treat `binding` as opaque. Restore uses the current destination version and requires the same local database, archive and scope. All entries must still pass schema validation. A backup conveys no authority and includes no records, secrets or grants. Treat it as untrusted user input.

`plugin_data_conflict` requires a fresh read and a new decision. `plugin_data_invalid` indicates a malformed request, unsupported field or mismatched backup. `plugin_data_limit` indicates a size or quota violation. `plugin_data_unavailable` can indicate a busy, unsafe or damaged database. Query the current state after lost replies before deciding whether a write is needed.

## User-confirmed local encrypted document

Local project or session panels may request `desktop.vault.get`, `desktop.vault.set` and `desktop.vault.clear` independently. Each action requires `localOnly: true` and a native confirmation. Reading shares the decrypted document with the current plugin. Approve only trusted plugins. Saving replaces the document. Clearing removes only the current partition's document and retains its revision and system key. Existing plain records and configuration stay separate. Older hosts reject unknown capabilities.

| Capability | Input | Output |
|---|---|---|
| `desktop.vault.get` | `{}` | `{version,found,value}`. The initial version is 0. Missing documents return `null`. |
| `desktop.vault.set` | `{expectedVersion,value}` | `{version}`. Supply a JSON object as `value`. |
| `desktop.vault.clear` | `{expectedVersion}` | `{version}`. Stale versions and absent documents are rejected. |

Each local project or session has one document per plugin archive digest. The 15 KiB request limit, depth of 16 and total plugin quota apply. The system credential store holds the key. SQLite stores encrypted content, revision and partition metadata. AES-256-GCM authenticates the database identity, scope and revision. Verify restored data if the entire database is rolled back to an earlier snapshot. Missing keys, authentication failures and credential store denials never fall back to plain storage. Keep tokens, login credentials and private keys out of these documents. Read back an uncertain write before proceeding. Do not resend automatically.

The [Vault Notes example](../../examples/work-plugin-vault-notes/plugin.json) uses a project panel. Package `examples/work-plugin-vault-notes` with the SDK and import it on a local desktop build supporting these capabilities. Open Vault Notes in the inspector, choose Read and confirm. Enter a fictional note and save it. Clear the view and read again to verify persistence. Choose Delete saved note and confirm. Reading again should display “No saved note.” Failure or timeout clears the view, including unsaved edits. The example never retries automatically.

## Temporary grants and local activity

- **Temporary access**. Under Installed, choose **View plugin permissions**. Panels limited to local records, settings or encrypted documents can use **Limit to 15 minutes**. This immediately removes persistent grants. Only the current desktop process retains the original access. Exiting the app, entering safe mode or changing any plugin registration ends it early. Each encrypted document operation still requires confirmation. Review the archive again after expiry. Access never renews automatically.
- **Permission timeline**. Connect to the local node, open **Debug plugin** in plugin management and click **Record local panel calls**. Use the plugin in the same window, project and session, then return to the debugger. Recording lasts five minutes and keeps the latest 32 declared desktop panel calls in memory. It shows capability names, relative times, durations and result status. Calls taking 500 ms or longer, including confirmation time, are marked **Slow**. Arguments and result bodies stay out of the timeline. Choose **Stop and clear activity** or close the debugger to erase it.
