# Job Center

[简体中文](README.zh-CN.md) · [Desktop job contract](../../crates/foundation/work-plugin-api/sdk/background.md)

`example.job-center` runs a local sum from 1 through N in its own on-demand worker. It targets WorkrPi Desktop `>=0.1.94, <0.2.0` with interactive panels and background support. Use a local project. The inspector and the **Check job receipts** item in Notifications open the same panel. The bell provides a shortcut. The plugin sends no system notifications.

## Build and grant access

From the repository root, use Python 3 and the checked-in panel SDK. The packer writes deterministic USTAR bytes to stdout. The archive is self-contained.

```sh
out=$(mktemp -d "${TMPDIR%/}/job-center.XXXXXX")
python3 examples/work-plugin-job-center/pack.py > "$out/job-center.tar"
```

Import the TAR into Desktop, enable it and review each grant. For a CLI installation into a test profile, the equivalent grants are

```sh
rpi-work install "$out/job-center.tar" --grant-background background.run \
  --grant-panel desktop.jobs.list --grant-panel desktop.jobs.get \
  --grant-panel desktop.jobs.create --grant-panel desktop.jobs.resume \
  --grant-panel desktop.jobs.pause --grant-panel desktop.jobs.cancel
```

`list` and `get` read this plugin's receipts and details. Each change has a separate local permission and native confirmation. `background.run` lets the host dispatch calculation steps. The manifest denies all command suites with `limits.commands: []`. The worker needs no files, accounts, external programs, network, models or additional plugins. The panel never retries, archives or deletes jobs. Opening it makes no calls.

## Run and verify

1. Open **Job Center** and click **Refresh receipts**. Check **Needs review** for stopped jobs. A single job may run at once in this project and archive scope. Updates are manual. Switch language with **中文** or **English**.
2. Choose an integer from 1 to 120 (default 100), click **Create job** and review the host prompt. Each creation gets a fresh request ID. Acceptance only reserves the job. Select its receipt and use **Refresh details** to see progress. The completed sum for 100 is 5050.
3. To test recovery, use 120 and click **Pause** while running. **Cancel** also stops a running job. Check details again after the request. The job may finish before the request takes effect. Both operations address the job ID only. The panel checks the attempt before the host prompt, so avoid changing the same job from another window during confirmation.
4. Closing the panel leaves accepted jobs running. After reopening or restarting, refresh and select the original receipt. Verify its ID, attempt, input and last saved sum. **Resume** is available for paused, interrupted, cancelled, failed or timed-out jobs unless archived. Confirm to continue the same job with the next attempt. Each non-final term stores a prefix checkpoint. The final term produces the result. A repeated unsaved step has no external effect.

The host stores job data locally by project, root and archive digest. It retains up to 128 details and can compact old completed or archived records on creation. Missing records do not prove that a request failed. A denied, expired, malformed or missing reply can leave a write unconfirmed. Keep its displayed creation request ID, refresh and open the matching receipt. An explicit acknowledgment after review only unlocks controls. It does not establish the outcome. Do not resend an uncertain operation. The panel keeps pending references in memory until closed. Check host grants and project binding after a read failure. There is no remote fallback, background polling or automatic recovery.

## Offline check

Run `node tests/e2e/job-center.cjs` with the repository's Playwright and Chromium already installed. It checks packaging, both languages, permissions, stale responses, timeout handling and checkpoint recovery using the actual JavaScript bridges, synthetic replies and fresh Node VM contexts. Native confirmation, permission enforcement, QuickJS execution and persistence across process restarts require separate desktop testing.
