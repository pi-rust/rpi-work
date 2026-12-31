# Mobile component actions

[简体中文](mobile-plugins.zh-CN.md)

The node owner can review individual actions during local component installation. An authorized mobile client previews plain text when the owner taps a granted item. Invitations, restricted shares and expired or revoked access cannot use these actions. Older nodes do not support the mobile manifest or endpoints. Older clients cannot display the items. Hide unsupported entries and never fall back to a generic component call or another node.

## Install on the owner device

Save the JSON below as `mobile.json`. Close the local node that owns the data directory, then grant individual actions using the local CLI. This command builds a data-only component. The input limit is 256 KiB. Scripts and extra fields are rejected.

```sh
rpi-work mobile-install demo 1.0.0 mobile.json --allow hello --allow info
rpi-work mobile-list
```

Start the node again and connect the mobile client. Only explicitly approved items appear. To revoke them, close the node and run `rpi-work mobile-remove demo SHA256`, replacing `SHA256` with the current digest shown at installation or by the list command. Remove and reinstall to change grants. Remote targets and mismatched digests are rejected.

The [ten-slot example](../../examples/mobile-actions/mobile.json) can be used directly with `mobile-install`. For example, `--allow workspace.cards --allow composer.context.items` grants just workspace cards and composer context. Pass the `rpi-work` and `rpi` executable paths to `tests/e2e/mobile-components.py` to check installation, revocation, reinstallation and wrong digests in a temporary directory. Build the fixtures as described in the [mobile tests](../../apps/work-mobile/README.md). Flutter integration tests invoke all ten items through both the pairing bridge and direct TLS.

The generic remote component API also denies removal of a package with mobile declarations, even when no item is granted. Only the local owner of the data directory may remove it. Existing management rules for ordinary components are unchanged.

## Package and grant an action

Keep the schema 1 `settings` HTML panel, for example `index.html`. Add `mobile.json` as a **string** in `Bundle.files`. The decoded file for a component named `demo` could contain the following JSON.

```json
{
  "schemaVersion": 1,
  "items": [
    {"id":"hello","slot":"mobile.composer.actions","title":"Hello","operation":"show","text":"Welcome"},
    {"id":"note","slot":"mobile.composer.context.items","title":"Note","operation":"context","text":"Check the tests."},
    {"id":"info","slot":"mobile.settings.sections","title":"Info","operation":"health"}
  ]
}
```

Use the matching `manifest.actions` object below. Each key must match exactly one item ID. Leave `localOnly` false or omitted. The dedicated mobile route checks owner access.

```json
{
  "hello": {"capability":"node.mobile.hello"},
  "note": {"capability":"node.mobile.note"},
  "info": {"capability":"node.mobile.info"}
}
```

Build with `Bundle::new` so the digest covers the manifest and all files. The digest checks integrity only. Review the publisher separately. Panels cannot reference `mobile.json`. Desktop inspector packages cannot include it.

For example, `InstallRequest.grants` set to `["node.mobile.hello","node.mobile.info"]` permits only Hello and Info. The Note item is absent and cannot be invoked. Existing permissions never grant new items. To revoke, remove the component. To change grants, reinstall with a newly reviewed list. The `node.mobile.` prefix is reserved. The host rejects external handlers, automatic built-in grants and generic calls for these capabilities.

## Operations and bounds

- `show` previews the declared `text` as plain text.
- `context` is allowed only in `mobile.composer.context.items`. Preview the declared `text` first. Append it only after explicit confirmation while the session and draft are unchanged. Never send it automatically.
- `health` omits `text`. The node supplies the installed version and the number of granted mobile items for that component.

Supported slots are `mobile.composer.actions`, `mobile.composer.context.items`, `mobile.message.actions`, `mobile.message.footer`, `mobile.session.actions`, `mobile.session.decorations`, `mobile.workspace.cards`, `mobile.notification.items`, `mobile.settings.sections` and `mobile.bottom.sheet`.

Component and item IDs use 1–96 ASCII letters, digits, dots, underscores or hyphens, excluding `.` and `..`. Titles and text must contain non-whitespace content. Titles allow up to 120 UTF-8 bytes and text up to 4096. Both reject bidirectional controls and control characters, except LF and tab in text. Unknown fields are rejected. A bundle still allows 32 actions total and 2 MiB serialized. Installation fails if it would exceed 64 granted mobile items across the node.

## Owner API

`GET /api/v1/components/mobile` returns `Catalog { schemaVersion, items }` with schema version 1. Each `(plugin, id)` pair occurs once. Send exactly the selected object with `plugin`, `id`, `slot`, `title`, `sha256`, `generation` and `operation` to `POST /api/v1/components/mobile/invoke`. The response contains the same `item` and plain `text`. Never attach project, session, message, draft or other client data. No plugin scripts run on this path.

The transport must verify the current owner on each request before calling `Host::mobile_catalog` or `Host::mobile_invoke`. Both `sha256` and `generation` are 64 lowercase hexadecimal characters. Generation tracks freshness and changes on installation, removal, reinstallation or restart. After a stale click, refresh the catalog and require a new selection. Discard replies after an access, connection or session change.

## Catalog changes

The v1 catalog JSON remains compatible. Nodes with change notifications return `x-work-mobile-revision` even for empty lists. A foreground online workspace keeps at most one directory request outstanding with `?after=<revision>`. Installation, removal, reinstallation or grant changes return a new snapshot. After 12 seconds without changes the node returns `{"unchanged":true}`. Responses contain only the revision and authorized entries. They omit project and session data.

Older nodes omit the header and retain manual refresh. Authorization expiry, backgrounding and disconnects cancel the wait. A new snapshot retires open menus and confirmations. Errors never replay writes.
