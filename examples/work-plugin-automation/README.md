# Automation · offline workflow panel

[简体中文](README.zh-CN.md) · [Workflow SDK](../../crates/foundation/work-plugin-api/sdk/WORKFLOW.md)

Build from the repository root using Python 3. The deterministic archive contains the two manifests and a single HTML panel with the local SDK embedded. No runtime build tool, network, model or background worker is involved.

```sh
python3 examples/work-plugin-automation/pack.py > automation.tar
```

Import the archive in desktop plugin settings. Check the local project scope, enable the plugin and open **Automation** from the project menu or inspector. Hosts in `>=0.1.94, <0.2.0` must support protocol 1 and the declared capabilities. Review grants for `desktop.events.files` (metadata in the local `docs/` directory only), `desktop.events.unsubscribe` and `desktop.notify` (local workbench notice). A missing grant may prevent mounting or cause a request to fail. The plugin never reads file contents. It stores no drafts or results on disk.

1. Choose **Manual**. Toggle breakpoints on the graph before starting. Click **Start**, then **Send event**. The two first nodes run in one batch. **Single step** runs the next node. **Continue** resumes until a breakpoint, decision or completion. Check the per-node results. The sample's `single` branch requires exactly one nonblank input line.
2. A notice requires checking the exact preview and clicking **Approve once**. **Reject** fails this run and retracts its local results. Notifications have a single-line 256-byte limit and a four-second host cooldown. The host may decline. Never assume that stopping can undo a notice already submitted.
3. **Cancel run** leaves the trigger armed. **Stop** discards progress and releases a file subscription. Wait for the receipt. **Files** requires an existing `docs/` folder. Start listening explicitly, then edit a non-sensitive test file there. A reset or subscription failure stops processing. Check grants and reopen the panel if release is uncertain.
4. **Timer** runs a pure plan every ten seconds while the panel stays active. Stop before changing a plan. In **Edit plan**, modify the JSON and choose **Validate & apply**. The draft never runs on its own. Changing example replaces the draft. The panel accepts manual, timer and file triggers and only the notice effect. Additional integrations use the independent SDK.

## Offline checks

```sh
node --test crates/foundation/work-plugin-api/sdk/workflow.test.mjs
node tests/e2e/automation.cjs
```

The second command uses the repository's existing Playwright and Chromium. It checks the packed panel in the actual desktop bridge sandbox with simulated native receipts. Native installation, OS file watching, grant UI and real notice delivery require separate desktop verification.
