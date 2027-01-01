# Device agent services

[简体中文](AGENT-SERVICES.zh-CN.md) · [Types](agent-services.d.mts) · [Three installable plugins](../../../../examples/work-plugin-agent-services/README.md) · [Host contracts](CLIENT.md)

`agent-services.mjs` adapts existing `work.services.register` and `resolve` bindings in `background/main.js`. Bundle the module into the single QuickJS script at build time as in the example. The panel has no service API. It calls only its own approved device worker. Existing plugins, the in-process [Agent SDK](AGENTS-SDK.md), permissions and service signatures are unchanged. A host without typed service resolution cannot run this adapter. There is no legacy fallback.

## Publish and find a capability

The provider registers on activation. The service name identifies the capability. The host supplies the real caller and validates the exact service version and signature. Retain the returned function to withdraw the registration while the worker is live.

```js
work.on('activate', () => {
  registerAgent(work, {name:'text.words', version:'1.0.0', input:'string', output:'number'},
    text => (text.match(/\S+/gu) ?? []).length)
})
```

The consumer owns a reviewed list of candidates. Resolve it only on an explicit action. Each side needs `background.run` and `background.connect.<peer>`. Providers need `background.services.provide` and `background.services.bind`. Consumers need `background.services.call` and `background.services.resolve`. The host can wake approved peers during discovery. No payload is sent until `step()`.

```js
const directory = resolveAgents(work, [
  {provider:'example.agent-clean', name:'text.clean', versions:'^1.1', input:'string', output:'string'},
  {provider:'example.agent-count', name:'text.words', versions:'^1', input:'string', output:'number'}
])
const visible = directory.search('text')
const counter = directory.lookup('example.agent-count', 'text.words')
const run = directory.plan([
  {id:'clean', name:'text.clean'},
  {id:'words', name:'text.words', from:'clean'}
], '  two   words  ', 2)
// Invoke only on each explicit confirmation. Close on completion or cancellation.
function confirmStep() { return run.step() }
function dispose() { directory.close() }
```

- A batch contains 1–16 unique provider/name pairs. Use host identifiers, exact registered SemVer and a Rust SemVer requirement up to 128 ASCII characters. `optional:true` omits a missing or incompatible service on an authorized peer. A denial, missing peer or required mismatch fails discovery. No installed-plugin scan, remote catalog, subscription or implicit refresh occurs.
- `search` filters the provider/name snapshot. `lookup` returns a descriptor or `null`. Descriptors expose no handles. Metadata remains a snapshot until closed. The host checks the precise registration and both grants on every call and before returning its result. Replacement, retirement or revocation can invalidate a previously visible service.
- Input and output are synchronous booleans, finite numbers or valid Unicode strings up to 4096 UTF-16 units. A template has 1–16 unique task IDs. Each step gets the root value or one earlier output named by `from`. Agree on capability semantics across providers. Pin `provider` where needed. Otherwise the least assigned compatible provider wins, with candidate order breaking ties. The integer budget of 1–16 reserves one call per task before execution. It measures calls only.
- Calls are serial. Each `step()` returns metadata in `receipt` and a value only on success. `run.receipts` contains no inputs, outputs or host errors. An uncertain or rejected call stops the run as `failed`. Check its actual outcome before starting a new plan. No retry or rebind is automatic. `cancel()` discards pending work and ignores late results. `close()` cancels all remaining plans. Neither can interrupt or undo an already dispatched synchronous call.
- `directory.review(provider,name)` binds one string-to-boolean registration to the [workflow](WORKFLOW.md) `reviewAgent` effect in an integration that can run both SDKs. The workflow owner must verify the active context and approve the exact text and versioned target. Only a live signal and literal `true` succeed. The Node test exercises this integration. The example desktop panel does not run the workflow engine or receive a worker handle.

## Verification and limits

The example README covers packaging, permissions and tests. OCP-01 and SEC-01 through SEC-04 use the existing host binding path. DAT-01 and DAT-02 limit inputs and receipts to the current interaction. QA-01 through QA-04 separate SDK and browser tests from the real `plugin_workers` process test. GOV-01 and GOV-02 are covered by the paired guides and the verification commands. There is no model, shared memory, persistent job recovery, remote execution or background delivery.
