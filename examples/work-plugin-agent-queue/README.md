# Agent Queue

[简体中文](README.zh-CN.md) · [Local agents SDK](../../crates/foundation/work-plugin-api/sdk/AGENTS-SDK.md)

Build from the repository root with Python 3. `pack.py` embeds the SDK in the HTML module and writes a standalone USTAR with the two manifests and panel. Package the generated archive, since the source HTML alone lacks the SDK.

```sh
python3 examples/work-plugin-agent-queue/pack.py > agent-queue.tar
```

Import and enable it in desktop plugin settings. Open **Agent Queue** from a local project's menu or inspector. No model, tool, storage or network grant is requested. The sandbox receives theme and language messages. Only pasted text is processed. Closing the panel clears the queue.

1. Start paused. Enqueue `Jade`, `Jade`, `Amber` on separate lines at priority 1 with `1.0.0`. Repeat at priority 100 using `2.0.0`. Choose **Resume**. The higher priority runs first. Only the second version removes duplicates.
2. Inspect each normalized input. Select **Approve input** to run the numbering step, or **Cancel** to discard it. To supply a result yourself, pause before approving, then choose **Take over** and **Submit replacement**. Review the step history and rate a finished job.
3. Each job reserves three local units, one for editing and two for review. A job budget of two fails before dispatch. Removing a finished task frees a slot without refunding spent units. Each mount has sixty units. There is no real charge, session access or cross-device state.

Run `node tests/e2e/agent-queue.cjs` with the project's existing Playwright and Chromium setup. It uses the packed bytes in an offline sandbox.
