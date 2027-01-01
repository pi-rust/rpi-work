# Offline workflows for WorkrPi panels

[Local node checkpoints and six independent grants](../../../../examples/work-plugin-checkpoints/README.md)

[简体中文](WORKFLOW.zh-CN.md) · [Types](workflow.d.mts) · [Automation panel](../../../../examples/work-plugin-automation/README.md) · [Agent Graph](../../../../examples/work-plugin-agent-graph/README.md)

`workflow.mjs` is an optional ES module for trusted plugin code. It adds no host command, storage, dependencies or grants. A panel can embed the module at build time as the example does. Existing `work.mjs` clients and Agent Graph plans stay compatible. Add `trigger: 'manual'` to an Agent Graph **plan** to run its offline tasks here. The assignment message is empty. Roles and executors retain their text semantics. Checkpoints, handoffs and event logs remain specific to Agent Graph.

```js
import {createWorkflow} from './workflow.mjs'
const lifetime = new AbortController()
const runner = createWorkflow({
  trigger:'manual', parallel:2, vars:{}, executors:{clean:['trim','unique','sort']},
  roles:{editor:{executor:'clean',template:'{{input}}'}},
  tasks:[{id:'list',role:'editor',needs:[],input:'{{event.text}}'}]
}, {signal:lifetime.signal, isCurrent:()=>!lifetime.signal.aborted})
const activation = runner.start() // call from an explicit Start control
const result = await activation.emit(1,{kind:'manual',text:'Zinc\nCopper\nZinc'})
console.log(result.nodes[0].output) // Copper, then Zinc on separate lines
activation.stop()
lifetime.abort()
```

## Editor and execution

`inspectWorkflow(jsonOrPlan)` returns a frozen `{plan,layers}`. Render the layers and `needs` edges, then use `onChange(state)` or `getSnapshot()` to display node status and final outputs. Keep the editable draft separate. Unknown fields, unsafe keys, getters, invalid references, missing dependencies, duplicate IDs or edges and cycles in **any** component fail before activation. Treat every label and result as plain text. Accept JSON data only from untrusted producers. Executable objects and JS proxies belong outside this trust boundary.

- A plan has one trigger, `parallel` from 1 to 4, up to 16 string `vars`, 10 `executors`, 10 `roles` and 20 `tasks`. Each task has `id`, `role`, `needs` (up to six IDs) and `input`. IDs start with an ASCII letter, followed by up to 31 letters, digits or underscores. Object prototype names are reserved. The source limit is 32,768 UTF-16 units. Depth is at most 12 and each JSON tree has at most 512 values. Variables and templates allow 2,048 units, intermediate text 4,096.
- Inputs expand `{{event.kind}}`, fields of that trigger such as `{{event.text}}`, `{{var.x}}`, `{{out.directDependency}}` and `{{message}}` once. Non-string fields use JSON. Role templates expand `{{task}}`, `{{input}}`, `{{upstream}}` (joined with newlines) and `{{message}}`. Branch with `when:{from:'directDependency',equals:'text'}`. Skips propagate. Join results through multiple direct references.
- Pipelines contain one to eight operations. `trim`, `upper`, `lower`, `json`, `unique`, `sort` and `count` operate on text. The last three trim and discard blank lines first. Use `{op:'pick',key:'x'}` for an own JSON field, `{op:'wrap',key:'x'}` to build an object, `{op:'replace',find:'x',with:'y'}` for literal replacement or `{op:'add',by:1}` for safe integers. `repeat` feeds each result back up to eight times. An unmet optional `until` fails. `contains` and exact `schema` (up to 12 fields) validate nonblank output.
- Ready nodes run by layer and declaration order. Concurrent waits share the panel event loop. Each batch commits together. `delayMs` and `timeoutMs` range from 1 to 60,000 ms. The default 60 s deadline includes delay, review and delivery. `breakpoint:true` pauses before dispatch without starting the deadline. Pass the live `state.pause` reference to `activation.resume(ticket,'step')` or `activation.resume(ticket,'continue')`. A step runs one node. An expired ticket cannot release another pause.
- `emit(seq,event)` requires a positive, increasing safe integer from the trusted producer. An invalid or stale event rejects. One run is active per runner. Busy events consume their sequence and reject with `busy`. No backlog or automatic retries. Accepted runs resolve with `completed`, `failed` or `cancelled`. A failed batch stops the run. `rollback:true` retracts committed in-memory results in reverse order on failure or cancellation. `cancel()` cancels this run. The trigger stays armed until `stop()`. Stop clears results, timers and pending reviews and invalidates this activation. `dispose()` and aborting the mount signal are permanent.

## Event sources

| Trigger | Source and input |
| --- | --- |
| `manual`, `timer` | Supply `{kind:'manual',text}`. A timer uses `intervalMs` from 1,000 to 86,400,000 and generates `tick` internally. |
| `files`, `git` | `watchProject` consumes protocol-1 `projectEvent` from the current subscription. File changes carry `change` and up to eight relative `paths`. Git snapshots carry `head`, `branch`, `dirty`, `revision`. The first snapshot is a baseline. A HEAD change alone cannot establish a new commit. |
| `agent.settled`, `tool.completed` | `await watchSession(activation,scope,handle)` opens a child `PanelScope`. Declare local `runs` → `desktop.events.subscribe` or `tools` → `desktop.events.tools`, and `release` → `desktop.events.unsubscribe`. Use a current host handle. `failed` reflects the host error flag. Tool events include `name` and preserve unknown errors as `null`. |
| `session.opened`, `session.closed`, `workspace.idle`, `network.restored` | Supply `kind` only from a trusted adapter. |
| `pr.status`, `test.finished`, `build.finished`, `budget.exceeded`, `data.changed`, `service.failed` | Supply the typed `status`, `spent` and `budget`, `key` and `value`, or `name` projection in [workflow.d.mts](workflow.d.mts). The application provides these feeds. |

```js
import {watchProject} from './workflow.mjs'
// Bind the directory in trusted code and restrict limits.readRoots to docs.
const feed = watchProject(activationForFiles, {
  directory:'docs', onEvent:fn=>panel.onEvent(fn),
  files:directory=>panel.call('docs',{directory}),
  unsubscribe:subscription=>panel.call('release',{subscription})
})
if (!await feed.ready) throw Error('subscription')
// On explicit stop
activationForFiles.stop()
if (!await feed.closed) throw Error('release')
```

Declare local aliases for `desktop.events.files` and `desktop.events.unsubscribe`. Git uses a separately granted `git:()=>panel.call('git',{})` bound to `desktop.events.git`, which requires unrestricted repository visibility. Subscribe only on explicit user start. Keep the original client available for releasing late subscription receipts. A reset, overflow or invalid matching feed stops the activation. Session delivery checks handle, subscription and cursor. Project events have no host cursor. The adapter assigns a local sequence per subscription and cannot detect identical repeated deliveries. Use a fresh activation on reconnect. No webhook listener, internet access, mobile approval or background scheduling is included.

## Authority and review

Bind the lifetime to one plugin instance, node, project, session, grant version and connection generation. Abort immediately on change or revocation and implement `isCurrent()` using the trusted mount. A false or throwing check terminates the runner. Never expose activation methods to event data. The host remains responsible for checking every real capability, binding, version and grant. Missing permissions must fail closed.

`review:true` and **every** effect require a trusted `approve(request,signal)` that displays the exact task, run, target and text and waits for a fresh user gesture. Only literal `true` proceeds. The only effect slots are `notify`, `saveReport`, `checkTool`, `reviewAgent` and `publishRecord`. Bind each separately as `{target,invoke(text,signal)}` to one fixed local operation. Missing bindings reject the plan. The example binds only `notify` with the desktop single-line 256-byte limit. Other slots are integration hooks. Never interpret the text as a path, action, script, endpoint or credentials. Never bypass the host's separate confirmations. Require a verified completion before returning `true`.

Effects and reviews run individually. Callback signals end at task settlement. A timeout, cancellation or revocation prevents late success from being published. An already submitted operation can still complete. Inspect its receipt before any new attempt. Compensation only clears local results. This SDK does not roll back host actions or restore work after panel closure.

## Local lifecycle events

[Project signals](../../../../examples/work-plugin-signals/README.md) demonstrates `watchLifecycle(activation, adapter)` for `session.opened`, `session.closed` and `workspace.idle`. Dedicate a fresh panel and adapter to the feed. Call only after a trusted start. Implement `onEvent(listener)` with a synchronous disposer and bind `observe(subscribe)` only to a local `desktop.observeLifecycle` action with `{subscribe}`. Use a bounded request deadline and retire the mount on uncertain delivery. Do not mix correlated subscriptions or replace the stream. Protocol 1 has no subscription ID for these frames.

`ready` resolves true after confirmation. Only consecutive sequence numbers starting at one are accepted, including unrelated kinds. Matching kinds queue in order up to 64 pending entries. Invalid frames, gaps, dropped events or overflow stop the activation. `activation.stop()` detaches and releases the subscription even after a late success. `closed` resolves false on lost continuity or an unconfirmed release. Reopen for the next subscription. The adapter passes only `{kind}` to the runner and grants no execution authority.
