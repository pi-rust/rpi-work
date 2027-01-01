# Mobile plugin links and offline directory

[简体中文](mobile-links.zh-CN.md)

Open **Settings → Node connection → Plugin links and offline directory**. The page is available when the connected node supports catalog change notifications and at least one granted entry is visible. For hidden entries, see [Manage mobile plugins](mobile-management.md). Older nodes with a one-time list keep their existing controls.

## Locate an entry

1. Tap **Copy plugin link** beside an entry. The system clipboard can expose the plugin and entry IDs and package digest to other apps or devices. Copy only if you want to share those identifiers with the clipboard.
2. On the same connection, project and conversation, choose **Check link from clipboard**. WorkrPi reads the clipboard only on this request. Check the IDs, location and SHA-256 digest. Choose **Cancel** to stop.
3. Choose **Go to this entry** to open a list containing just that entry. Only a separate tap on the entry requests its content from the node. This path offers no draft insertion.

WorkrPi compares the entire input with links for currently visible grants. The only format is `workrpi://mobile/v1/<node-scope>/<plugin-id>/<entry-id>/<sha256>`. The node scope is a randomized, in-memory fingerprint that changes with the connection, project, conversation or catalog binding. Links contain no credentials, node address, message or command. They cannot open external URLs, select another node, grant access or launch the app. Extra parameters, fragments and encoded alternatives are rejected. After a catalog change, reinstall, visibility change, backgrounding or reconnect, copy a fresh link. Expiration does not erase the system clipboard.

## Show or scan a plugin QR code

1. Tap **Show plugin QR code** beside a visible entry. Anyone who sees the code can read the plugin ID, entry ID and package digest. It encodes the same scoped link as **Copy plugin link**, without the node ID or login ticket. Go back to hide it.
2. To read a copy from another screen, tap **Open camera to scan plugin QR** in the original app connection. Allow camera access if prompted. Keep just one QR code in view. Go back to cancel. If the permission prompt interrupts the app and invalidates the directory, reopen it and generate a fresh code.
3. Check the IDs, location and digest. Tap **Cancel** or **Go to this entry**. The latter selects the entry. Tap the entry separately to request content.

Scanning does not use the clipboard. A different device or login cannot use this code, even on the same node. The scanner rejects pairing codes, web addresses and anything that differs from a currently visible, granted link. Switching conversations, reconnecting, losing access or reinstalling the plugin invalidates pending scans and confirmations.

## Keep a directory during a network outage

While connected, turn on **Keep a read-only directory if offline** and leave the page open. The switch starts off. For up to five minutes from selection, the page keeps only the visible plugin IDs, entry IDs and locations in memory. It saves no titles, plugin output, form values or messages to the snapshot or to disk.

Each snapshot uses a fresh temporary AES-256-GCM key and authenticates the random page identity. The offline view decrypts the list for display. Expiry or clearing destroys the key. If encryption or authentication fails, the directory stays unavailable. The encrypted snapshot and key share the app process. A compromised device could still read memory or capture the screen.

When the device reports an offline network, the open page becomes a read-only list. It offers no plugin actions, QR or clipboard controls. Offline devices cannot receive new revocations, so this list may be outdated. A known denial or revocation clears it. Turning off the switch, closing the page, leaving the foreground, switching project or conversation, replacing the catalog or starting a reconnect also clears it. Return online and select it again to create a new snapshot.
