# Manually sync mobile plugin visibility

[简体中文](mobile-sync.zh-CN.md)

Connect both devices to the same node as authorized owners. Invited and restricted connections cannot sync. The control appears only when the node has granted mobile entries. Opening management, changing sessions and hiding items never initiate a sync.

1. On the first device, open **Settings → Node connection → Manage mobile plugins**. Hide or restore entries as needed.
2. Select **Read node visibility** to review the current snapshot. Leave the differences unchecked and select **Upload all visibility preferences**. This replaces the single temporary snapshot with visibility for all granted entries on this device. Other authorized owners of this node can read it.
3. On the second device, select **Read node visibility**. Each row shows the device state on the left and the node state on the right. Check individual differences and select **Recheck and apply selected**. The app reads and verifies the snapshot again before applying the selected changes locally. Unchecked entries keep their current state. Cancelling leaves preferences unchanged.

The snapshot contains the catalog generation, snapshot revision and each entry's plugin ID, entry ID, package digest and visibility boolean. It excludes form contents, arbitrary settings, accounts, messages and drafts. Hiding changes local display only. Restoring visibility grants no permissions.

The node keeps one snapshot in memory. When the publishing login expires or is revoked, the snapshot becomes unavailable and is cleared on the next read. Restarting the node or changing the catalog generation clears it, including installation, removal, identical reinstallation and grant changes. Local choices last only for the current connection and catalog generation. Signing out on the publishing device leaves locally confirmed choices on other devices untouched.

On conflict, read again and review the differences. If the upload outcome is unknown, read manually to verify it. Upgrade a node that reports sync as unsupported. The client never switches nodes or falls back to another endpoint.

## Protocol and compatibility

Under existing owner authentication, `POST /api/v1/components/mobile/visibility/read` accepts only `generation` and returns `generation`, `revision` and `items`. An empty array means there is no live snapshot. `POST /api/v1/components/mobile/visibility/publish` accepts a complete snapshot in that shape. Each item accepts only `plugin`, `id`, `sha256` and the boolean `visible`. Success returns a new revision. Both endpoints reject query parameters and limit bodies to 24 KiB. Invalid shapes return 400, expired or denied access returns 401 or 403, and stale versions or mismatched granted identities return 409. Existing catalog and invocation contracts are unchanged.
