# One text request from a project panel

[简体中文](INFERENCE.zh-CN.md) · [Runnable example](../../../../examples/work-plugin-inference/README.md) · [Types](inference.d.mts)

`inference.mjs` uses `work.mjs` and protocol 1. The example targets the temporary WorkrPi 0.1.94 engine. Give the **local project panel** four distinct action aliases, each with `localOnly: true`.

| SDK key | Example alias | Required capability |
| --- | --- | --- |
| `catalog` | `catalog` | `desktop.models.capabilities` |
| `stream` | `start` | `desktop.models.stream` |
| `read` | `read` | `desktop.models.read` |
| `cancel` | `cancel` | `desktop.models.cancel` |

Keep existing `limits.models` restrictions. A host without capabilities support can reject the manifest. If access is missing, leave generation disabled. There is no list fallback, worker, automatic routing, retry or network client. The host owns grants, mount isolation, approval and provider credentials. The SDK cannot authenticate clicks from plugin code.

## Call sequence

Bind once per mounted panel. Use distinct user gestures for reading the catalog, preparing the review and confirming it. The following fragments illustrate those event handlers. `selected` is the exact entry chosen from the displayed array. `draft` contains only manually entered non-sensitive text and numeric limits.

```js
import {createInference, eligibleModels, estimateMicros} from './inference.mjs'
const api = createInference(panel, {catalog:'catalog', stream:'start', read:'read', cancel:'cancel'})

// Read button
const catalog = await api.load()
const limits = {maxTotalTokens:1024, maxOutputTokens:64}
const choices = eligibleModels(catalog, limits, requireReasoning)
// Display choices without selecting one. Show catalog.truncated when true.

// Review button, after the user chooses an entry
const estimate = estimateMicros(limits, rates)
const ticket = api.prepare({...limits, model:selected, prompt:draft.prompt,
  maxCostMicros:draft.maxCostMicros, reasoning:requireReasoning, rates})
// Show ticket.request, ticket.estimate and ticket.expiresAt. Lock edits.

// Confirm button only
const receipt = await api.confirm(ticket)
if (receipt.status === 'completed') output.textContent = receipt.text
```

* `load()` reads the current permitted catalog. Unavailable or malformed replies reject with `catalogUnavailable`. Loading while busy or disposed is invalid. A new snapshot invalidates earlier selections. `eligibleModels` requires known text input and sufficient declared context and output limits. Requiring reasoning only filters metadata.
* `prepare()` validates the selected entry against that snapshot. Invalid limits, text or rates throw locally. Each new preparation invalidates the prior ticket. Show the full frozen request. Cancel the review on edits or navigation. `confirm` consumes that exact ticket and snapshot once. Review expires after 30 seconds. The host separately reviews the final prompt after any applicable hooks. The node checks the catalog revision.
* `cancel()` forgets the snapshot and pending review and signals any active stream. `dispose()` ends this instance permanently. Close it on unmount. Port closure also aborts the owned scope. One attempt has a 150-second local deadline including host approval. If the stream opens late, `streamText` requests cancellation when possible. Reject any outstanding native prompt yourself. The panel cannot dismiss it or guarantee upstream cancellation.
* `completed` includes only final plain text and `usage` (possibly `null`). `usage.costMicros` may also be `null`. Display unknowns explicitly. `stale` means the ticket was invalid. `expired` means a local deadline elapsed. `cancelled` means local observation stopped. `failed` includes denial, revision changes, invalid frames, revoked access and transport failures. Raw errors and partial output are withheld. Check usage before any further request. Results are ephemeral and carry no billing guarantee.

## Budget and prices

Require integer `maxOutputTokens` from 1 to 8192, `maxTotalTokens` up to 128000 and `maxCostMicros` from 0 to 1000000000. A zero cap is explicit. Total must cover output plus UTF-8 prompt bytes plus 256. Text is limited to 8192 bytes, with only tab and newline control characters. The serialized arguments must fit 16 KiB. The SDK also rejects bidi control characters and unpaired surrogates. Original byte cursors follow the node even if a hook transforms output. The node stream and collected display text are each bounded at 64 KiB.

For each candidate, supply optional `rates` as a pair of decimal strings `{input, output}` in USD per million tokens, from 0 to 1000000 with at most six decimal places. With total `T` and output limit `O`, `estimateMicros` rounds `max(T × input, (T − O) × input + O × output)` up to whole microdollars. For `T=1024`, `O=64`, rates `1` and `2` give 1088 µUSD. A supplied estimate above the cap blocks preparation. Omit the pair for an unknown estimate. Rates stay in the panel. Only the explicit cap goes to the node, which requires its own configured prices. Extra charges, rounding and provider metering can differ. Budget checks cannot undo charges.
