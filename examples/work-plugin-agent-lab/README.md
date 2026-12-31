# Agent Lab

[简体中文](README.zh-CN.md)

Agent Lab is a project-scoped workflow board for WorkrPi Desktop. You assign roles, provide input and decide what passes review. The panel runs only fixed local text and JSON operations. It never invokes a model, starts a process, runs tools, reads existing conversations or contacts a network service.

## Install and open

Build the archive from the repository root. Only the manifests and panel belong in the archive.

```sh
COPYFILE_DISABLE=1 tar --format=ustar -cf agent-lab.tar \
  -C examples/work-plugin-agent-lab plugin.json panels
```

Import the archive through desktop plugin settings and review its single local capability, `desktop.openProjectSession`. Open a local project's context menu and choose **Agent Lab · 工作流**, or select its inspector tab. Hosts may fall back to static text if the plugin lacks permission. A mounted panel with no bridge disables draft requests. Closing, replacing or remounting the panel loses its graph, inputs, checkpoints and history. There is no disk storage or background runner.

## Run the example

1. Select **Load 3-task example**. The writer and analyst are ready. The editor depends on both.
2. Start the writer. Try **Test offline** to inspect the result without committing it. Enter a note and use **Save checkpoint & pause**. Resume and optionally hand off to another role with a note. Submit, inspect the input and output, check the review box and approve. Rejection requires a note and allows a manual retry.
3. Start the analyst. The offline test shows the first invalid JSON candidate. Submitting tries the second line after the first fails. Check the result before approval. A failed or unreviewed parent keeps the editor blocked.
4. Start the editor and submit to merge the approved lines. Inspect the result before approval. Open **History & replay** and choose an event to step through earlier graphs. **Return to live graph** restores the current view. Replay never runs actions or alters the queue.

## Build a workflow

- Add an agent with a unique role and a reusable plain-text instruction template. For example, `Review {task} using {input}. Evidence: {upstream}. Notes: {handoff}`. Placeholders expand once. Upstream text comes from approved direct dependencies. The handoff field contains the latest transfer note.
- Queue a task with an owner, instructions, earlier dependencies, operation and validation rule. Only earlier tasks can be parents. Select a node or **Next ready task** and start it manually. An active handoff carries the input to the new owner. A paused task retains its checkpoint.
- Manual results use your own text. Merge combines upstream outputs and your input, trims each line and keeps the first occurrence. JSON formatting uses the browser's JSON parser and numeric precision. Use strings for exact large identifiers. Each line is a separate candidate. Set 0–2 automatic local retries, default 0. Only the JSON operation advances to another supplied line after parsing or validation fails. Each attempt is recorded. Manual retry lets you edit the input.
- Choose non-empty text, a case-sensitive literal substring or valid JSON. Passing validation always requires a separate human approval. The panel supports up to 12 roles, 24 tasks, 4,096 input and 8,192 output UTF-16 code units per task, and 96 recent changes. Use Tab and Enter or Space for controls and arrow keys on the replay slider. The language button overrides the host locale.

## Optional conversation draft

While a task is running, select **Preview project draft** and inspect the entire expanded role template. This may include approved results and the handoff note. Unsubmitted input and review notes are excluded. Drafts above 8,192 UTF-8 bytes are refused. **Request native approval** asks the host to open a local conversation keyed to this panel instance and task, with `tools: "none"` and `onlyIfEmpty: true`. The native dialog requires separate approval. Sending remains manual. Opening a conversation may remount the panel, so finish any work you need to keep first.

The panel distinguishes a confirmed insertion from a conversation opened without insertion. A denied or unknown result never advances the workflow. After a timeout, switch or interruption, check the sidebar and draft before another request. No host operation is retried automatically. Every new request is subject to the current host grant.

## Offline browser verification

With the repository's Playwright and Chromium installed, run `node tests/e2e/agent-lab.cjs`. The test mounts the actual panel inside the desktop bridge's sandbox and simulates the native approval endpoint. It covers task transitions, keyboard input, replay, permissions, malformed and late responses, remounting, localization, compact layout and injection attempts. Native dialogs and archive installation require desktop verification.
