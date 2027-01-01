# Manage mobile plugins

[简体中文](mobile-management.zh-CN.md)

With an authorized connection, open **Settings → Node connection → Manage mobile plugins**. An empty [mobile catalog](mobile-plugins.md) adds no controls to the main screen. You can still request an installation here. Delegated devices and offline connections cannot manage plugins.

## Check a grant and hide an item

Each package shows its ID, SHA-256 digest and the node's granted items. Each entry lists its `node.mobile.<id>` capability, location and operation. **View content** checks the pinned entry on the node. Opening the list does not invoke entries. The management preview cannot append text to a draft.

**Hide locally** removes one item from this device's surfaces. The item stays in management as **Hidden · Restore**. Restore it before opening its content again. Hiding leaves the node's grants unchanged. Hidden entries still count as granted when you request a reduction.

## Ask the owner to make a change

- To request installation, enter only the plugin ID, such as `example.id`. The owner chooses a local package and reviews its grants. The phone cannot upload a file or send a URL.
- To reduce grants, select **Request revocation** on each item to remove, then **Request fewer grants**. Check both the retained and revoked IDs. Selecting every item requests zero mobile grants. You cannot expand grants here.
- To uninstall a listed plugin, choose **Request removal**. Check the ID and digest. This affects the installation on the node.

Choose **Submit for review** to queue the request. Only the owner on the node can apply it. If the catalog changes before confirmation, reopen the action and check the new list.

## Check a receipt

**Refresh receipt** reads the status manually. Pending means the node has queued the request. Approved, rejected and expired are final. Available actions always come from the current catalog. Approval alone cannot add a local action. The page keeps one receipt per plugin in memory, up to 32 plugins. Finish checking pending requests before submitting another for that plugin.

Backgrounding, reconnecting or losing access can clear local visibility choices and receipts. Closing the page does not cancel a submitted request. If the result is unknown, a receipt is missing or the node lacks review support, check with the node owner before requesting again. There is no automatic resubmission or fallback to remote installation.
