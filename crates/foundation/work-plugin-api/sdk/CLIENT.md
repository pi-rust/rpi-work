# Panel and device SDK helpers

[简体中文](CLIENT.zh-CN.md) · [Types](work.d.mts) · [Panel protocol](README.md) · [Background grants](background.md) · [Workspace and collections](../../../../examples/work-plugin-board/README.md)

Keep [work.mjs](work.mjs) and your panel entry in one ES module. The existing `work-ready` event supplies `event.detail` as `panel`. A protocol 1 panel can keep using `call`, `onEvent` and scopes unchanged. Bundle device code separately into `background/main.js`. None of these helpers adds a capability.

## Language and theme

```js
const labels = panel.i18n({
  en: {saved:'Saved {count}'}, 'zh-CN': {saved:'已保存 {count} 项'}
})
const stop = panel.theme.subscribe(({mode, values}) => {
  const root = document.documentElement
  root.lang = labels.locale
  root.style.colorScheme = mode ?? 'normal'
  root.style.setProperty('--accent', values['--accent'] ?? '')
  document.querySelector('output').textContent = labels.tr('saved', {count:3})
})
// Call stop() on unmount, or register it with scope.effect(() => stop).
```

`subscribe` immediately reports `getSnapshot()` and follows `theme` messages on this port. Missing `id`, `mode` and `locale` are `null`. The immutable palette accepts only six or eight digit hex values for `--bg`, `--card`, `--fg`, `--muted`, `--line`, `--accent`, `--red`, `--green` and `--gold`. Each message replaces the palette. Closing the panel clears subscriptions.

The SDK checks the host locale, then the second argument of `panel.i18n` (default `en`), then the key. Older hosts can omit `locale`. A missing `{name}` stays visible. Render results as plain text. No browser settings, remote translations or other plugins are consulted.

## Performance and diagnostic export

`panel.metrics()` reports settled calls, errors, total and peak elapsed milliseconds since opening or `panel.clearDiagnostics()`. This includes scope calls. Outcomes are `success`, `rejected`, `timeout`, `busy` and `transport`. Host error strings stay opaque. A timeout leaves the operation's outcome unknown.

On an explicit export action, display `panel.exportDiagnostics()` for local review. It returns schema 1 JSON with those totals and at most 64 recent sequence numbers, outcomes and rounded durations. It omits action names, IDs from the host, input, results, errors, events, URLs and worker logs. It invokes no file, clipboard or network APIs. Closing clears the report. Sharing requires a separate user decision. For host-side timings the existing `desktop.runtime.metrics` action still requires its own grant.

## Upgrade project data

For an archive upgrade, first use the desktop's **Import previous project data** command after checking the source. This host operation needs user confirmation and an empty destination. The SDK cannot open another digest, restore a package, transfer grants or recover secrets. Grant the two local project actions `read` (`desktop.state.get`) and `commit` (`desktop.state.transaction`) in this example.

```js
import {migrateState} from './work.mjs'
const receipt = await migrateState(panel, {get:'read', transaction:'commit'}, {
  keys:['entry','entries'], versionKey:'schema',
  steps:[draft => {
    if (typeof draft.entry !== 'string' || Object.hasOwn(draft,'entries')) throw Error('invalidEntry')
    draft.entries = [draft.entry]
    delete draft.entry
  }],
  verify: saved => Array.isArray(saved.entries) && saved.entries.length === 1
})
```

Use a dedicated schema key. Missing schema means version zero. Each step mutates only the draft, returns nothing and advances one version. Keep earlier steps and append new ones. At least one data key must exist before and after migration. The helper reads the declared keys at one revision, skips completed steps and refuses downgrades. It checks both transaction sizes before writing. Allow up to 31 data keys plus the schema key, 96 UTF-8 bytes per key and 16 KiB per transaction. Use plain JSON with safe integers and at most 64 nested containers. Use only side-effect-free steps and verification.

A failed step writes nothing. One transaction commits the schema and values. The SDK checks its receipt and reads the same revision back. If `verify` throws or returns anything except `true`, a second transaction restores prior values and removes newly created keys **only at the committed revision**. `rolledBack` indicates verified restoration. `missingState`, `invalidState`, `readFailed`, `invalidPlan`, `stepFailed`, `transactionLimit`, `downgrade` and `conflict` stop before submission. For `commitUnconfirmed` or `rollbackUnconfirmed`, inspect current state and permissions before deciding how to proceed. No retries or unconditional overwrites occur. A crash between transactions cannot trigger automatic recovery.

## Cross-plugin discovery and faults

```js
// Bundle into the device worker only.
import {createServiceClient} from './work.mjs'
const peer = createServiceClient(work)
const catalog = peer.discover('example.provider')
if (catalog.ok && catalog.services.count === '1.0.0') {
  const result = peer.call('example.provider','count','1.0.0',[1,2])
  if (result.ok) consumeValidated(result.value)
  else showLocalFailure(result.code)
}
```

Both plugins’ device scripts need `background.run` and mutual `background.connect.<peer>` grants. The caller also needs `background.services.call`, the provider `background.services.provide`. Discovery can activate the named provider. A call always rediscovers, requires an exact SemVer match including build metadata and sends at most one invocation. Validate the returned JSON against your business contract.

Handle `unsupported`, `invalidRequest`, `invalidCatalog`, `discoveryFailed`, `missingService`, `versionMismatch` (with `available`) and `callFailed`. The bridge has no stable code distinguishing revocation, provider failure and timeout. The helper does not parse or log error text. Never replay a failed write automatically. Panels and project workers have no direct device service access.

## Bind device services by version and type

Use `work.services.resolve` only in `background/main.js`. Both plugins need `background.run` and explicit grants. In this example `dashboard` also needs `background.connect.reports`, `background.services.call` and `background.services.resolve`. Grant `reports` the permissions `background.connect.dashboard`, `background.services.provide` and `background.services.bind`. Existing grants stay unchanged. Older hosts reject unknown grants. The existing `discover` and exact-version `call` APIs retain their behavior.

The client binds two services when a message arrives and calculates a total price. The provider registers only `total`, so the client formats the number locally and returns the string `6`.

```js
// reports / background/main.js
work.on('activate', () => {
  work.services.register('total', '1.4.2', ({count, price}) => count * price,
    {input: 'object', fields: {count: 'number', price: 'number'}, output: 'number'})
})
```

```js
// dashboard / background/main.js
work.on('message', () => {
  const [total, label] = work.services.resolve([
    {provider: 'reports', name: 'total', versions: '>=1.2, <2',
     signature: {input: 'object', fields: {count: 'number', price: 'number'}, output: 'number'}},
    {provider: 'reports', name: 'label', versions: '^1', optional: true,
     signature: {input: 'number', output: 'string'}}
  ])
  const value = total.call({count: 2, price: 3})
  return label === null ? String(value) : label.call(value)
})
```

Pass 1–16 distinct provider and name pairs. The host resolves them in order and can wake explicitly authorized providers. It never downloads or installs dependencies. `versions` uses Rust `semver::VersionReq` syntax up to 128 bytes. Each service name has one active version. Specify `input` and `output` in `signature`. Object inputs support up to 32 named `fields`. Types and fields must match the registration exactly. See the [worker declarations](background.d.ts).

A required mismatch returns no handles for the batch. Providers already awake follow their existing idle policy. `optional: true` returns `null` only when an authorized provider lacks the requested service or its version or signature differs. Denials, disabled plugins, cycles, calls beyond four levels and execution failures raise errors. Each dependency consumes one worker operation. One calling process can retain 64 active bindings. Resolving the same registration reuses its binding.

Pass only business inputs when calling a handle. Unregistering a service, registering it again under the same name, retiring a process or revoking grants invalidates old handles. A replacement during execution invalidates the late reply. If a write outcome is uncertain, have the user check it before proceeding. Never resend automatically.
