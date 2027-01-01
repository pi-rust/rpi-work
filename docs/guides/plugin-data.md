# Private plugin records and scoped settings

[简体中文](plugin-data.zh-CN.md) · [SDK types](../../crates/foundation/work-plugin-api/sdk/scoped-data.d.mts)

Use these panel actions for small, **non-sensitive** local values. Each action needs a separate grant for the installed archive. Declare `localOnly: true` in each component action. The host selects the current local project or project and session pair. A panel cannot choose another target, request SQL or supply a file path. Refuse the call when the binding is stale or remote. Older hosts without these actions cannot load a component that requires them. Existing `desktop.storage.*` data stays separate.

The host uses a private SQLite file per plugin. Archive digest, settings directory, project, optional session and partition identify the data. A different archive starts empty. Uninstalling leaves the data on disk. Reinstalling the same bytes with a fresh grant can reopen it. Old panel instances cannot use the new grant. A session never inherits project values. Store credentials through the dedicated credential service. SQLite stores these JSON values in plaintext. Checks for common credential names and formats cannot detect every secret.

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
