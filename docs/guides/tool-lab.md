# Tool Lab

[简体中文](tool-lab.zh-CN.md) · [Plugin files](../../examples/work-plugin-tool-lab/)

Tool Lab reviews a single local `read` or a queue of reads. It submits each request separately. Its checks apply to requests from this panel only. It cannot intercept requests from the agent or other plugins. Simulations and suites use text you supply. No model, message, shell, network or storage action is declared.

## Install and open

Build an uncompressed archive from the repository root. Use a fresh output directory so an existing archive stays intact.

```sh
out=$(mktemp -d "${TMPDIR%/}/tool-lab.XXXXXX")
COPYFILE_DISABLE=1 tar --format=ustar -cf "$out/example.tool-lab-1.0.0.tar" \
  -C examples/work-plugin-tool-lab plugin.json panels/component.json panels/lab.html
printf '%s\n' "$out/example.tool-lab-1.0.0.tar"
```

Use a local desktop build with the 0.1.94 tool outlets. Import the archive under **Settings → Integrations → Resource catalog → Installed → Plugins**. Check the package and five local capabilities before granting access. Enable the plugin and select a local session. Open **Tool Lab** in the inspector, **Review read** in the project menu, or **Tool Lab** in the editor context menu. All three open the same project panel. Opening it does not bind or read anything.

## Try it offline

1. Choose **Fill example → Review simulation**. Check the arguments, source and expected output. Tick the box and choose **Run offline**. The second line is a JSON object containing `amber`. Switch among raw text, formatted JSON and line numbers. The simulator splits on LF or CRLF and slices the provided lines. It does not emulate filesystem errors or runtime decorations.
2. Change the expected substring or paste another sample. Select a passed local call as a prerequisite. The graph shows the order as arrows. Select any node to inspect its checks, neighbours and result. For a JSON object or array, select one of the first 64 top-level fields or items to view its value. A dependency never passes output into the next call.
3. Expand **Offline test suite → Fill four cases → Review suite**, then approve. Expect two passes, one missing substring and one blocked descendant. Change `Draft` to `Final` in the sample and review again for four passes. Each execution adds a new group to this panel's history.
4. Enter a USD rate per KiB to estimate the cost of returned data. The panel separates live, simulated and suite attempts. It multiplies the rate by the UTF-8 bytes received divided by 1024. Unseen bytes and blocked cases add no cost. Elapsed time includes the native prompt and any manual wait for a receipt. Billing and token usage are unavailable.

A suite is a JSON array with 1–16 cases, at most 24,576 UTF-8 bytes in total. Supply a unique `id` starting with an ASCII letter and up to 23 more ASCII letters, digits, `_` or `-`, a `path` from the selector and `source` up to 8192 UTF-8 bytes. Optional `after` lists other case IDs. The panel rejects duplicate IDs, invalid references, cycles and unknown fields before running any case. It orders cases by dependency. For example, these cases both pass.

```json
[
  {"id":"head","path":"README.md","source":"Guide\nMore","offset":1,"limit":1,"contains":"Guide"},
  {"id":"list","path":"LICENSE","source":"[1,2]","format":"array","after":["head"]}
]
```

## Review a local read

Only use a trusted session with the built-in `read` enabled. Check the working directory, the tool implementation and the target file first. Pick an ordinary, non-sensitive file. A relative name alone cannot rule out symlinks or a substituted tool. Decline native approval if anything differs from your review.

| User action | Local capability | Scope |
| --- | --- | --- |
| Bind & list read | `desktop.sessions.open` | Ask to bind the selected local session |
| Same gesture after binding | `desktop.tools.list` | Retrieve only the declared `read` definition |
| Request native review | `desktop.tools.call` | Submit one reviewed `read` for separate native approval |
| Check receipt | `desktop.tools.status` | Query the original request UUID on this handle |
| Verify & show saved result | `desktop.tools.list` and `desktop.tools.status` | Check the current definition and original receipt before showing a saved result |
| Release & clear | `desktop.sessions.release` | Drop this handle and clear the panel |

1. Choose **Bind & list read** and inspect **Session definition**. Unsupported runtimes, incomplete catalogs or incompatible schemas leave live reads disabled. The host still checks grants, generation and schema when a call is submitted.
2. Choose `README.md`, `LICENSE` or `CHANGELOG.md`. Optional first line and count are 1–100000 and 1–500 respectively, subject to the listed schema. The form disables missing line fields and unavailable file names. It marks required values and shows numeric bounds or allowed choices. The panel checks the built-in schema subset (`type`, `required`, `enum`, `minimum`, `maximum`) and disables live reads for unsupported constraints on these fields. Blank optional fields use runtime defaults. A live prerequisite must be a verified live call. Only file and supplied line fields are tool arguments. Simulation source, checks and prices stay in the panel.
3. Require nonblank text, a JSON object or a JSON array and optionally a case-sensitive substring. Set a wait limit from 1 to 180 seconds. Choose **Review live read**. Editing the input or waiting 60 seconds invalidates the review. Escape rejects it. Check the box and choose **Request native review**, then verify the native prompt for this one call.
4. Submission only gives a call ID. Results must match the session handle and call ID. Empty, errored or truncated output cannot pass. The host limits text to 8192 bytes. If the wait expires, use **Check receipt**. This requests status only. Timeout, unknown outcome and missing receipt cannot establish failure. New reads and release remain disabled while unresolved. If a receipt cannot be recovered, check the session before closing. The panel never retries the read.

### Review several reads

Choose **Add to queue** for each of up to three distinct argument sets. The queue keeps a snapshot of each input, check, prerequisite and wait limit. You can remove individual entries or clear the queue. Choose **Review queue**, inspect the whole list, tick the box and select **Approve list only**. This step sends nothing. Use **Next read · request native review** for the first item and check the native prompt. After a verified result, press the button again for the next item. Only one request can be outstanding.

The review lasts 60 seconds from opening the list. Editing the form, rejecting, expiry, cancellation, a failed check, an error, a rate limit or an uncertain outcome ends approval for the remaining items. Review them again before continuing. Already submitted calls keep their original receipts. Check the graph for timeouts and use **Check receipt** to resolve the original request. No item starts automatically.

### Limits and trace

The panel admits up to three live reads in a rolling 30-second window, including submissions awaiting approval. After three consecutive tool errors or failed output checks, investigate and choose **Reset after investigation**. A verified live result clears the failure count. Cancellation and unresolved outcomes do not count as failures. Manual reset preserves the rate limit. These counters apply to this mount across releases. Simulations, suites and receipt checks consume no read slots.

Select a graph node to inspect **Call trace**, elapsed times, input checks and the final verdict. `chain` groups calls from one review locally. Each live call has its own `requestId` and, once acknowledged, `callId`. The panel sends neither the chain ID nor previous output to the tool.

### Live output and memory

By default, live text disappears when you leave its node or after 60 seconds. Only metadata stays in the graph. To retain a verified result when switching nodes, enable **Remember the next verified live result in this panel** before submitting. Only one result is held in memory for up to 60 seconds from settlement. **Verify & show saved result** checks the same handle, generation, schema, request, call ID, completed receipt and matching validated text. Missing, denied, changed or malformed replies prevent display. Verification never invokes `read` or refreshes the deadline.

**Erase live output** clears displayed and saved text, including any pending verification. Turning off the option, starting another live call, release, access loss reported by the host or closing the panel also clears it. No data is written to storage. Use release to remove inputs and history as well.

History holds up to 64 nodes per mount. Use **Clear local data** offline or **Release & clear** when bound. Revocation, navigation and closing can invalidate the handle and discard pending results. A new mount starts offline with empty history.

## Verify

With the repository's Playwright and Chromium installed, run `node tests/e2e/tool-lab.cjs` from the root. It drives the shipped desktop bridge in offline Chromium using synthetic inputs and simulated native replies. It covers queue approval, schema and result checks, rate limits, failure recovery, traces, cache expiry, revocation and late replies. Native installation, OS approval windows and actual file access require separate host validation.
