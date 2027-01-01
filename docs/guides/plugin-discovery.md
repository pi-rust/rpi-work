# Plugin update checks and project recommendations

[简体中文](plugin-discovery.zh-CN.md)

In the plugin catalog, open **Browse releases and sources** and choose **Update checks and project recommendations**. Both features are off by default. Closing this panel, closing the release browser or leaving its settings page ends the schedule and clears recommendations. Neither feature changes permissions, downloads plugin archives or installs plugins.

## Check for updates

1. Select **Official repository** or **Choose directory**. Confirm the displayed source and channel, then select **Load releases**. Scheduled checks require a successfully loaded, nonempty list. Custom HTTPS indexes support manual loading only.
2. Choose **Check only** for an installed plugin from that source. Manual and pinned plugins and registrations without a matching source are excluded. Safe mode disables scheduling.
3. Select a 1, 6 or 24 hour interval. The first check runs after that interval. Each subsequent check waits the same interval after the previous check finishes. A failed check shows an error and retries at the next interval. There is no background service or catch-up after closing the panel.

Checks read the official HTTPS release listing or the selected local directory index. The panel lists newer versions eligible for review according to the current index. Load releases again to inspect and manually review a version. A partial list can omit releases. **Stop checks**, reloading, changing the source or channel, changing plugin preferences or changing registrations ends the current schedule. Only the existing device preferences, including the source and per-plugin policy, persist.

## Read recommendations from one trusted local project

Check the displayed project path before selecting **Trust this project and read recommendations once**. This authorizes a single read of `.workrpi-plugins.json` in the current local project root. A remote node cannot use a same-named local directory. The project cannot supply a source, URL, command or additional path.

```json
{
  "schemaVersion": 1,
  "plugins": [
    { "id": "example.editor", "version": "^1.2" },
    { "id": "example.tools", "version": "=2.0.1" }
  ]
}
```

Use a regular UTF-8 JSON file up to 16 KiB, with at most 32 unique plugin IDs and a Rust `semver` version requirement of up to 96 printable ASCII bytes per entry. Use `=1.2.3` for an exact version. Unknown fields, duplicate IDs including published aliases, invalid requirements, parent traversal and symlinks anywhere in the path invalidate the entire read. On Windows, use a local drive path without reparse points.

Each row shows the ID, version requirement and installed version match or absence. Use the catalog search field to filter locally. Recommendations initiate no network requests. Choose **Cancel and clear recommendations** to discard the result or cancel a pending read. Changing projects, connections or plugin registrations also invalidates the read. To read again, authorize a new read.
