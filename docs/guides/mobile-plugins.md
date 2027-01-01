# Mobile component actions

[简体中文](mobile-plugins.zh-CN.md)

The node owner can review individual actions during local component installation. An authorized mobile client previews plain text or a limited native view when the owner taps a granted item. Invitations, restricted shares and expired or revoked access cannot use these actions. Nodes and clients without mobile component support cannot display the items. Hide unsupported entries and never fall back to a generic component call or another node.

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

- `show` previews the declared `text` as plain text by default. A version marker can enable the native views described below.
- `context` is allowed only in `mobile.composer.context.items`. Preview the declared `text` first. Append it only after explicit confirmation while the session and draft are unchanged. Never send it automatically.
- `health` omits `text`. The node supplies the installed version and the number of granted mobile items for that component.
- `board` permits only `tasks.board` in `mobile.workspace.cards` and omits `text`. Grant `node.mobile.tasks.board` separately. See the [task board](mobile-tasks.md).

Supported slots are `mobile.composer.actions`, `mobile.composer.context.items`, `mobile.message.actions`, `mobile.message.footer`, `mobile.session.actions`, `mobile.session.decorations`, `mobile.workspace.cards`, `mobile.notification.items`, `mobile.settings.sections` and `mobile.bottom.sheet`.

Component and item IDs use 1–96 ASCII letters, digits, dots, underscores or hyphens, excluding `.` and `..`. Titles and text must contain non-whitespace content. Titles allow up to 120 UTF-8 bytes and text up to 4096. Both reject bidirectional controls and control characters, except LF and tab in text. Unknown fields are rejected. A bundle still allows 32 actions total and 2 MiB serialized. Installation fails if it would exceed 64 granted mobile items across the node.

## Native views and local confirmation

Use the local installation procedure above with the [native example](../../examples/mobile-actions/native.json). Run this command at the repository root. Omit any `--allow` and its item name to withhold that grant.

```sh
rpi-work mobile-install demo.views 1.0.0 examples/mobile-actions/native.json --allow overview --allow preferences --allow notice
```

Reconnect and open **Workspace plugins**, **Plugin settings** or **Plugin notifications** from the phone session list or pinned tablet sidebar. Only granted destinations appear. Tap an item to fetch its content. Plugin notifications mark viewed items as read. Metrics and notices are static declarations. They provide no live task tracking or system push delivery.

Only `show` supports the `workrpi-view/1` prefix followed by one LF and a JSON array in `text`. The entire `text`, including the prefix, must fit in 4096 UTF-8 bytes. Existing v1 nodes pass this string through and older v1 clients display plain text. Other versions, ordinary text, `context` and `health` retain plain text behavior. A malformed view with the recognized prefix fails in full.

The array holds 1–16 blocks. Each block uses one of the exact array shapes below. Decoded strings must meet the title rules, except that the details body follows the text rules. Unknown blocks, extra arguments, script callbacks and nested controls are invalid. All strings render literally.

| Example block | Constraints and behavior |
| --- | --- |
| `["stat","Reviewed","3 / 4",75]` | Optional final integer from 0 to 100 adds a bar |
| `["list","Next steps",["Review docs"]]` | 1–16 rows |
| `["table","Checks",["Name","State"],[["UI","Ready"]]]` | 1–6 columns and 1–16 rows, each matching the header width |
| `["details","About","Static data"]` | Tap to expand or collapse the body |
| `["input","Label"]` | Required single line with up to 120 Unicode scalar values |
| `["toggle","Include notes",false]` | Boolean default |
| `["choice","Layout",["Compact","Full"]]` | 1–8 distinct options with the first selected by default |
| `["confirm","Read the changes"]` | Local acknowledgment through the host dialog |

Form and acknowledgment labels must be unique within the view. Tap **Review values** to inspect your local entries. Canceling makes no request. **Confirm locally** resends only the original catalog item to verify access and an identical reply. Input stays out of node requests, other plugins and drafts. Confirmation grants no permissions. Avoid entering sensitive information.

Only confirmed settings survive closing the view. They stay in memory for the current session, isolated by plugin, item and exact reply. Closing other views discards their input. Switching sessions, backgrounding the app, connection or authorization changes and catalog replacement clear temporary settings and read markers and invalidate pending confirmations. There is no cross-device sync or offline copy.

## Owner API

`GET /api/v1/components/mobile` returns `Catalog { schemaVersion, items }` with schema version 1. Each `(plugin, id)` pair occurs once. Send exactly the selected object with `plugin`, `id`, `slot`, `title`, `sha256`, `generation` and `operation` to `POST /api/v1/components/mobile/invoke`. The response contains the same `item` and plain `text`. Never attach project, session, message, draft or other client data. No plugin scripts run on this path.

The transport must verify the current owner on each request before calling `Host::mobile_catalog` or `Host::mobile_invoke`. Both `sha256` and `generation` are 64 lowercase hexadecimal characters. Generation tracks freshness and changes on installation, removal, reinstallation or restart. After a stale click, refresh the catalog and require a new selection. Discard replies after an access, connection or session change.

## Catalog changes

The v1 catalog JSON remains compatible. Nodes with change notifications return `x-work-mobile-revision` even for empty lists. A foreground online workspace keeps at most one directory request outstanding with `?after=<revision>`. Installation, removal, reinstallation or grant changes return a new snapshot. After 12 seconds without changes the node returns `{"unchanged":true}`. Responses contain only the revision and authorized entries. They omit project and session data.

Older nodes omit the header and retain manual refresh. Authorization expiry, backgrounding and disconnects cancel the wait. A new snapshot retires open menus and confirmations. Errors never replay writes.

## Management and collaboration

- [Management requests](mobile-management.md) · [Local owner review](mobile-owner.md)
- [Installation audit, status subscription and cancellation](mobile-tasks.md)
- [Manual visibility sync](mobile-sync.md) · [Restricted links and the offline directory](mobile-links.md)
