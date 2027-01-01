# Manually sync mobile plugin visibility

[简体中文](mobile-sync.zh-CN.md)

Connect both devices to the same node as authorized owners. Invited and restricted connections cannot sync. The control appears only when the node has granted mobile entries. Opening management, changing sessions and hiding items never initiate a sync.

1. On the first device, open **Settings → Node connection → Manage mobile plugins**. Hide or restore entries as needed.
2. Select **Read node visibility** to review the current snapshot. Leave the differences unchecked and select **Upload all visibility preferences**. This replaces the single temporary snapshot with visibility for all granted entries on this device. Other authorized owners of this node can read it.
3. On the second device, select **Read node visibility**. Each row shows the device state on the left and the node state on the right. Check individual differences and select **Recheck and apply selected**. The app reads and verifies the snapshot again before applying the selected changes locally. Unchecked entries keep their current state. Cancelling leaves preferences unchanged.

The snapshot contains the catalog generation, snapshot revision and each entry's plugin ID, entry ID, package digest and visibility boolean. It excludes form contents, arbitrary settings, accounts, messages and drafts. Hiding changes local display only. Restoring visibility grants no permissions.

The node keeps one snapshot in memory. When the publishing login expires or is revoked, the snapshot becomes unavailable and is cleared on the next read. Restarting the node or changing the catalog generation clears it, including installation, removal, identical reinstallation and grant changes. Local choices last only for the current connection and catalog generation. Signing out on the publishing device leaves locally confirmed choices on other devices untouched.

On conflict, read again and review the differences. If the upload outcome is unknown, read manually to verify it. Upgrade a node that reports sync as unsupported. The client never switches nodes or falls back to another endpoint.

## Arrange entries and compare two views

In **Manage mobile plugins → Plugin display preferences**, use **Move earlier** and **Move later** to arrange entries. This order also applies within plugin menus. Turn on **Use two columns when space allows** for the preferences list and multi-entry menus. The default is one column. Narrow panels keep a single column. Changes stay in memory for this connection and catalog generation. These controls require a node that tracks catalog changes and at least one granted entry.

On a wide screen with at least two visible `show` entries, select **View plugins side by side**. Choose a different entry on each side, check the plugin ID, entry ID and package digest, then select **Confirm read-only view** separately on each side. Choosing an entry alone sends no request. Each side scrolls independently. Forms, native task controls, draft actions and installation checks are unavailable here. **Choose another** discards that pane. Losing access, receiving a new catalog, changing conversation or narrowing the window clears both panes. Late replies cannot restore them.

## Transfer selected display preferences

Node visibility sync above still handles visibility alone. For a manual transfer between devices on the same live catalog, use **Plugin display preferences**.

1. Select **Export to clipboard**. Check entries in the preview and optionally **Include layout**. Check the displayed order, visibility and package digests. **Copy selected** writes to the system clipboard only after confirmation. Other apps may read the clipboard.
2. On the receiving device, select **Import from clipboard** to read the clipboard once. Verify the source, review the preview and check at least one entry. The layout choice is separate and initially unchecked. **Apply selected** updates local visibility and places checked entries in their relative order, keeping unchecked positions fixed. Cancelling leaves local choices unchanged.

The `workrpi-display/1` text is limited to 24 KiB. It contains a catalog generation, optional two-column flag and an ordered list of plugin IDs, entry IDs, SHA-256 package digests and visibility flags. Its checksum detects corruption and cannot authenticate the sender. Duplicate, extra, malformed, ungranted or outdated entries invalidate the entire transfer, including after a reinstall. No form values, permissions, session data or plugin output are copied. The app never reads or writes the clipboard automatically for preferences.

## Protocol and compatibility

Under existing owner authentication, `POST /api/v1/components/mobile/visibility/read` accepts only `generation` and returns `generation`, `revision` and `items`. An empty array means there is no live snapshot. `POST /api/v1/components/mobile/visibility/publish` accepts a complete snapshot in that shape. Each item accepts only `plugin`, `id`, `sha256` and the boolean `visible`. Success returns a new revision. Both endpoints reject query parameters and limit bodies to 24 KiB. Invalid shapes return 400, expired or denied access returns 401 or 403, and stale versions or mismatched granted identities return 409. Existing catalog and invocation contracts are unchanged.
