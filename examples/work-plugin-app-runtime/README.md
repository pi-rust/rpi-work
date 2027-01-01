# Cloud atlas

[简体中文](README.zh-CN.md) · [Panel app SDK](../../crates/foundation/work-plugin-api/sdk/APPS.md)

A bilingual, offline guide to three cloud types. Compare illustrations, track studied tabs and recover two independent desks in a local project. The example uses the central panel and command palette on desktop `>=0.1.94, <0.2.0`, protocol 1.

## Package and test

Run from the checkout root. `pack.py` is required to embed the SDK and panel code. The browser test uses the repository’s Playwright and Chromium with the production sandbox bridge and simulated local replies.

```sh
out=$(mktemp -d "${TMPDIR%/}/atlas.XXXXXX")
python3 examples/work-plugin-app-runtime/pack.py > "$out/atlas.tar"
node --test crates/foundation/work-plugin-api/sdk/app-runtime.test.mjs
node tests/e2e/app-runtime.cjs
```

Import the TAR in desktop plugin management. Review the local `desktop.data.get` and `desktop.data.commit` grants separately. Open **Cloud atlas** in a local project. Reading the bundled guide needs no data calls. The plugin has no worker, external requests, file access or model calls.

1. Choose **Restore** on Desk A. The first read keeps the current layout if the main record is absent. A saved record replaces unsaved changes. Use **Restore backup** for the separate local copy.
2. Open **Cumulus**, mark it as studied, pin it and choose **Split**. Open `/cloud?kind=cirrus` in the second group. Compare the two pages, switch between stacked and side-by-side views, or merge the groups. Narrow panels stack automatically. Choose tabs to target a group. Pins and recent links reopen fresh tabs. Desk B has its own tabs and marks.
3. Select **Review save** or **Review backup**, check the desk, version and target, then confirm or cancel. Reopen the panel and restore the same desk and slot. Only confirmed saves persist. The backup shares the local project and archive lifetime. Saving another desk advances the shared partition version. Restore before saving again.
4. **Alt+F** toggles panel focus and **Esc** exits it. This leaves native windows unchanged. The language switch overrides the desktop locale until the panel closes.

On denial, invalid data, conflict or uncertain completion, the affected desk returns to the index. Switching while a request is pending also clears that view. Restore explicitly and check the result before another save. No automatic read, write or retry occurs.

## Move tabs between devices

Expand **Transfer tabs and study marks by hand** and choose **Show layout code**. Review the public layout and transfer the exact string to another device with the same sample. Paste into the destination desk, choose **Review layout code**, verify the groups, active arrow and study marks, then choose **Replace in memory**. This replaces unsaved tabs. Cancel to keep them. The plain text excludes pins, recent links, projects, identity and grants. There is no automatic sync. To save, restore the destination desk before importing, then review and confirm a separate save afterward.
