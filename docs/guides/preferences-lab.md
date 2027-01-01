# Preferences Lab

[简体中文](preferences-lab.zh-CN.md) · [Plugin source](../../examples/work-plugin-preferences-lab/) · [Plugin specification](work-plugin-spec.md)

This standalone example changes only the appearance of its two panels. Open a local project and choose **Panel preferences** or **Restore preferences** from the plugin settings menu or the workspace bottom panels. Both start without storage access. Click **Read current / refresh** to load a device snapshot. Refresh the other panel manually. The theme follows the host by default. Spacing and corners use the plugin stylesheet. Choose **Inherit** to remove an override.

## Package and install

From the repository root, use Python 3 to build two USTAR archives with the same ID. Only the second command is needed for normal use.

```sh
python3 examples/work-plugin-preferences-lab/pack.py --legacy > preferences-1.tar
python3 examples/work-plugin-preferences-lab/pack.py > preferences-2.tar
```

Use a local WorkrPi desktop with interactive panels (`>=0.1.94, <0.2.0`). Verify the source, import the TAR in plugin settings and enable it. Review each local grant when installing or updating. The CLI rejects an incomplete set. Every call requires a current grant for the installed archive.

| Independent capability | User action |
| --- | --- |
| `desktop.storage.get` | Read current values or copies, inspect a copy destination, recheck source and destination and verify the result on confirmation |
| `desktop.storage.set` | Confirm a single-key replacement to save, migrate, back up, hand off or restore |
| `desktop.storage.delete` | Review and confirm deletion of the current record or the selected copy, leaving other keys intact |

## Try an upgrade and restore

1. Install `1.0.0`, open **Panel preferences** and read the current preferences. Choose **Dark** and **Compact**, then **Review save / migration**. Inspect the before and after JSON and click **Confirm, recheck and verify**. Select the current JSON to copy it manually. Keep an external copy before upgrading.
2. Choose **Read and review backup target** and **Read and review handoff target** separately. Confirm each and wait for verified readback. Each destination holds one explicitly saved copy. Save any desired edits first. Copies use saved values only.
3. Update to `2.0.0`, review grants again and read the current preferences. The initial mapping is in memory. Review and save directly, or first switch to **Light**, **Spacious** and **Square** to produce differences. Cancelling review leaves the original record intact.
4. Open **Restore preferences**, read current values and choose **Read handoff**. Select the theme, check the result and confirm. Only the theme returns to dark. Read the backup and restore just spacing. Square corners remain. Refresh **Panel preferences** to see the changes. The handoff remains until separately reviewed and deleted or replaced.
5. Alternatively, paste exported JSON into **Restore preferences** and click **Check and compare JSON**. Select individual differences and review before confirming. Identical values cause no write. For a schema-only upgrade use **Review save / migration** in **Panel preferences**. Clearing the view leaves device data intact.

## Format and boundaries

```json
{"schema":1,"values":{"mode":"night","spacing":"tight"}}
```

```json
{"schema":2,"values":{"theme":"dark","density":"compact","corners":"square"}}
```

`mode` maps `day/night` to `theme` values `light/dark`. `spacing` maps `tight/wide` to `density` values `compact/spacious`. Schema 2 adds `corners` values `square/round`. The required `values` object may be empty. An omitted field supported by the source schema means inheritance. Selecting that difference clears the override. Schema 1 has no corners field, so restoring it preserves target corners. Unselected fields retain their values. Version 1 rejects schema 2. Paste accepts up to 1024 UTF-8 bytes and rejects duplicate or unknown keys, unsupported versions, wrong types and invalid values. Never paste secrets.

`appearance.current`, `appearance.backup` and `appearance.handoff` hold current preferences, backup and update handoff respectively. The [host admission check](../../crates/host/work-host/src/plugins/store.rs) verifies the archive digest. [Device storage](../../crates/host/work-host/src/plugins/storage.rs) addresses data by plugin ID and key within the same settings directory. Panels, projects, nodes and versions share these records. Changing versions does not automatically migrate data or transfer grants. Grant access only to a trusted replacement with the same ID. For another device, directory, ID or missing local data, import previously exported JSON explicitly.

Only non-sensitive appearance enums can be transferred. No project or session content, credentials, permissions, process state or pending tasks are transferred. There are no background workers, network, file or clipboard calls. Confirmation rereads the relevant device keys and stops on changes. Only a single write is atomic. A concurrent writer can still intervene between recheck and write. Use one writer at a time. Revocation, timeout, closing a view or failed verification can leave an accepted write in effect. Reopen and read before deciding to retry. No automatic retry or rollback occurs.

## Offline verification

Use Python 3, tar, Node.js and the existing Playwright and Chromium installation for `tools` from the repository root.

```sh
node tests/e2e/preferences-lab.cjs
node tests/e2e/preferences-lab.cjs target/debug/rpi-work
```

The optional second command requires an existing CLI compatible with the target host version. It also checks missing-grant rejection, installation, upgrade, removal and reinstallation in a temporary registry. Chromium runs both packaged versions with the desktop sandbox bridge and simulated native grants and storage. Native WebView behavior, system input methods and actual cross-version device I/O remain unverified.
