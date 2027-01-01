# Agent Graph · Project workflows

[简体中文](README.zh-CN.md) · [Local encrypted documents](../../docs/guides/plugin-data.md)

This standalone WorkrPi plugin targets local desktop projects on `>=0.1.94, <0.2.0`. It adds an entry only when installed. Roles combine templates and deterministic text or JSON pipelines. The panel never invokes a model, sends data over the network, makes paid calls, reads conversations, executes arbitrary scripts or commands, or runs in the background.

## Installation

From the repository root, package just the two manifests and the panel.

```sh
COPYFILE_DISABLE=1 tar --format=ustar -cf agent-graph.tar \
  -C examples/work-plugin-agent-graph plugin.json panels/component.json panels/graph.html
```

Import and enable the archive in desktop plugin settings. Review the independent local grants for `desktop.vault.get` and `desktop.vault.set`. Choose **Agent Graph · 项目工作流** from a local project's context menu or inspector tabs. Older hosts may reject these capabilities. Without grants the host may show only a static hint. A mounted panel without a bridge supports in-memory work only.

## Try the example

1. The example starts idle. Choose **Test locally** on `colors` to preview sorted, distinct uppercase lines without publishing. Choose **One batch** to run `colors` and `count` concurrently. The counter increments to its target on iteration three. The condition on `alternate` skips that branch.
2. **Resume** and inspect the input and JSON output for `report`. Its child `publish` waits for approval. Check the review box, approve, then resume. Expand the timeline to inspect variables and published results. Choose an event for read-only replay and **Back to live** to exit.
3. Reset the run and try rejecting with a reason. Execution errors, validation failures, missed loop targets and rejections stop subsequent batches. Confirm **Compensate** to withdraw all published results in reverse order and cancel unfinished tasks. History and failure evidence remain available. Compensation affects in-memory results only. To run again, explicitly reset or apply another plan.

## Build a workflow

Expand **Workflow editor → Add to the plan**. **Start empty** keeps a `copy` executor and an `editor` role. Add variables, executors, roles and tasks in the form or edit the JSON below it. The form updates a draft. **Validate & apply** creates a fresh graph. Pause and save any progress you want to retain before changing the plan. Only the applied plan and committed events enter checkpoints.

- Names start with an ASCII letter and contain up to 32 ASCII letters, digits and underscores. Prototype names are reserved. Set `parallel` to 1–4. Each batch takes ready tasks in declaration order. The sandbox prohibits workers, so concurrent pipelines take turns on a single event loop. Results commit in declaration order at the batch boundary. Pause drains the current batch. Approval, failure and pause all block further dispatch.
- `vars` holds strings. Each array in `executors` defines a reusable pipeline. Operations include `trim`, `upper`, `lower`, `unique`, `sort`, `count` and `json`. The three line operations trim lines and omit empty ones. `json` uses browser parsing and formatting. Use strings for long identifiers that need exact precision.
- Parameterized steps compose too. For example, `[{"op":"replace","find":"apple","with":"pear"},{"op":"wrap","key":"fruit"}]` replaces literal text and wraps the value in a JSON object. `{"op":"pick","key":"fruit"}` reads an own property. `{"op":"add","by":1}` adds safe integers.
- Each entry in `roles` has an `executor` and `template`. Role templates accept `{{task}}`, `{{input}}`, `{{upstream}}` and `{{message}}`. While idle or paused, select a waiting or ready node, choose a different role, enter a note and select **Hand off**. The new role takes over processing. The latest message can affect computation and earlier handoffs remain in the timeline.
- Tasks require `id`, `role`, `needs` and `input`. Dependencies must precede their consumers. Inputs accept `{{var.name}}`, `{{out.id}}` for direct dependencies and `{{message}}`. Each template expands once. Skips propagate to descendants. `when` compares the direct dependency named by `from` with `equals` using exact string equality.
- `repeat` feeds each result into the next iteration up to eight times. With `until`, reaching the target string stops early and exhausting the bound fails. All outputs must be nonempty. Use `contains` for a case-sensitive substring and `schema` for the exact fields and types of a JSON object. Types include `string`, `integer`, `number`, `boolean`, `null`, `array` and `object`. Use `review:true` for human approval.
- Limits are 20 tasks with 6 dependencies each, 10 roles, 10 executors of 8 steps each, 16 variables, 12 schema fields and 24 handoffs. Plan source, template or variable, step result and note limits are respectively 32768, 2048, 4096 and 320 UTF-16 code units. JSON depth and item counts are bounded. Unknown fields, unsafe keys, disallowed controls, bidirectional overrides and excessive data are rejected.

## Save and restore across sessions

One encrypted document is shared within the same local profile, archive digest and project. Keep credentials out of the workflow. The plugin never reads, writes or retries automatically.

1. Click **Read**, confirm in the panel and confirm again with the host. The panel validates the plan, checks event transitions and verifies results with pure functions. Confirm the preview to replace local work. Cancelling keeps your local work and the version just read. An empty document leaves your plan intact.
2. Between batches, click **Save**, inspect the preview and version, confirm replacement and approve the native prompt. The entire compact JSON request must fit in 15 KiB of UTF-8. Larger requests remain local without truncation. Read again to verify a saved checkpoint.
3. In another session of the same project, open the panel, read and explicitly accept the preview. Restoring never starts execution. Pending approvals still require review. **Clear view** resets to the example and leaves the stored document intact. Remounting loses unsaved work. Changing the archive digest isolates previous documents. Reinstalling the same archive requires fresh grants.
4. Read again after denial, a conflict or an invalid reply. Timeouts disconnect and clear the view. An outstanding save could still complete, so reopen and read to verify. The host owns project binding, authorization, confirmation, encryption and revocation.

## Offline verification

With the repository's existing Playwright and Chromium, run `node tests/e2e/agent-graph.cjs` from the root. The suite mounts the real desktop bridge and sandbox with a simulated native approval and versioned document endpoint. It covers the builder, scheduling, approvals, replay, compensation, hostile input, project and archive separation, cross-session restore, reinstall, revocation, lost replies, timeouts and missing bridge. Desktop installation, native dialogs, the system key store and actual persistence still require host verification.
