# Project signals

[简体中文](README.zh-CN.md) · [Workflow SDK](../../crates/foundation/work-plugin-api/sdk/WORKFLOW.md)

This project inspector runs fixed local workflows. It keeps the last 24 results in memory and flags failed or timed-out builds, failed tests, service failures and budget overruns for review. It never approves actions, executes tools, sends messages or contacts providers.

```sh
out=$(mktemp -d "${TMPDIR%/}/signals.XXXXXX")
python3 examples/work-plugin-signals/pack.py > "$out/signals.tar"
node tests/e2e/signals.cjs
```

Use a compatible installer and desktop (`>=0.1.94, <0.2.0`). Review the local `desktop.observeLifecycle` permission. Open **Signals** in the project inspector or **Review CI sample** in Git history. No history or file data is provided by that entry.

## Manual samples

Choose a source, click **Fill example**, edit the JSON and click **Run locally**. Input is limited to 2048 UTF-8 bytes. Extra fields are rejected. Enter only the fields shown, never a full webhook or private data. A manual sample records the supplied claim, without verifying its origin.

- GitHub and Gitea use a simplified pull request with `state`, `merged` and `draft`. GitLab uses `state`. GitHub Actions uses `conclusion` and Jenkins uses `result`. The adapters map supported terminal build results to workflow status values.
- Use passed and failed test counts, integer spending exceeding a budget, a public record key and revision, a three-part release version, a service alias or an offline-to-online transition. These are local examples without remote API calls, background monitoring or upload.

## Local lifecycle

Choose **Session opened**, **Session closed** or **Workspace idle** and click **Start listening**. This sends one local subscription request. Only matching kinds enter the workflow. The panel drops arguments and receives no text or paths. Stop before closing to see the cancellation receipt. Reopen for a new subscription. Refusal, missing sequence numbers and dropped events interrupt the feed. Recheck the host before trying again. **Clear** removes the in-memory history and input. The offline browser test uses the production sandbox with simulated host replies.

## Numeric checks in 1.1.0

Select a source and use **Fill example** to see the exact JSON shape. These adapters accept nonnegative safe integers only. They never accept a provider URL, request headers, traces with content, stack traces or prompts. Use a manually prepared projection, not an export file.

| Sample | Local result and review condition |
| --- | --- |
| Docker | Running / (running + exited). Review if any container exited. A planned exit can be normal. |
| Kubernetes | Ready / observed replicas. Review if fewer are ready. Zero replicas can be intentional. |
| HTTP | Status and elapsed milliseconds. Flag 4xx or 5xx. No request is made. |
| Coverage | Covered / total as a percentage. Compare the unrounded fraction with the supplied minimum. |
| Error counts | Change between two equal observation periods. Flag increases. |
| Langfuse | Nearest-rank p95 for 1–64 durations in milliseconds. Flag any errors. No trace identifiers are used. |
| Gateway quota | Input plus output tokens compared with the supplied limit. No live metering or routing. |
