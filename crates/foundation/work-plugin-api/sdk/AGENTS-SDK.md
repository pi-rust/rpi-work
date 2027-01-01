# Local agent registry and queue

[简体中文](AGENTS-SDK.zh-CN.md) · [Declarations](agents.d.mts) · [Standalone example](../../../../examples/work-plugin-agent-queue/README.md)

Import `agents.mjs` directly. Protocol 1 shares typed, versioned registrations among components of one trusted plugin instance. The host API, plugin manifest and permissions stay unchanged. A panel can embed the module at packaging time. There is no service discovery across frames, plugins, nodes or devices.

## Register and compose

```js
import {createAgentQueue} from './agents.mjs'

// The owner supplies its binding, synchronous policy predicates and UI callback.
function createPipeline(binding, isCurrent, allow, changed) {
  const queue = createAgentQueue({binding, isCurrent, allow, changed,
    parallel:2, budget:30, roles:{team:2, writer:{parent:'team',limit:1}, reviewer:{parent:'team',limit:1}}})
  const text = {text:'string'}
  const base = {protocol:1, version:'1.0.0', units:1, input:text}
  const trim = queue.register({...base, id:'trim', role:'writer', description:'Trim text',
    approval:false, output:text}, x => ({text:x.text.trim()}))
  queue.register({...base, id:'count', role:'reviewer', description:'Count code units',
    approval:true, output:{length:'integer'}}, x => ({length:x.text.length}))
  const count = queue.lookup('count','1.0.0',text,{length:'integer'})
  const job = queue.plan(trim).pipe(count).enqueue({text:'  sample  '},{priority:5,budget:2})
  return {queue, job}
}
```

When `changed` fires, call `job.read()`. In `approval`, show `input` to the user. On an explicit approval call `job.approve(snapshot.step)` with the displayed zero-based step, or `job.cancel()` to reject. The final `result` is `{length:6}`. In TypeScript 5+, keep schema literals narrow with `as const` when storing them in variables. `pipe` checks adjacent shapes and `supply` takes a step/output tuple. Every boundary repeats validation at runtime.

## Ownership and policy

- The owner supplies nonempty `node`, `project`, `session`, `plugin`, `instance`, `connection` and `grant` strings. Use fresh instance and generation identifiers after remount, reconnect or grant changes. `isCurrent(binding)` must check **all** of them against current authority. `allow(binding, agent, action)` decides `discover`, `execute`, `approve`, `takeOver` and `rate` independently. Both predicates must be pure, synchronous and return literal `true` to allow. Exceptions deny access.
- Bind and register from trusted code. Keep queue and job handles private to the owner. Only the owner can pass them to another component. `discover()` returns frozen descriptions, with no executors. `lookup` requires the exact version and both schemas. Planning needs a live registration from the same queue. Copies and stale registrations fail. `unregister(handle)` revokes dependent jobs even after completion. Registering the same version again creates a distinct identity.
- Revoke immediately with `close()` on teardown or a binding change. The queue also checks authority at use, dispatch and settlement. A stale binding permanently closes the queue. A denied step invalidates its job. A late resolution or rejection cannot resume a revoked, cancelled or replaced run. Already copied snapshots remain with their recipient. Clear UI and references on teardown.
- An executor receives frozen input, the registered description, an `AbortSignal` and `memory.read()/write(string)`. Only successful steps commit scratch text, keyed by job and role. Completion clears it. Explicit output is the only handoff between roles. Trusted functions share a JavaScript realm and must avoid captured privileged objects, queue re-entry and external effects. There is no script language, JSON dispatcher, model selector, tool adapter, durable storage, OS sandbox or cross-device resume.

## Scheduling and limits

`agentLimits` exports the numeric ceilings. Use 1–10 roles, 1–4 simultaneous invocations and per-role limits between one and `parallel`. A child uses a slot on each ancestor. Cycles and unknown parents fail. Permissions and memory remain independent. `plan(first).pipe(next)` builds an immutable sequence of up to eight distinct agent IDs. Repeating an ID even at another version fails. An executor cannot synchronously enqueue into its own queue. Asynchronous closures remain trusted code. Up to ten registrations and twenty retained jobs fit in one queue. A terminal job's `release()` drops its output and frees its slot.

IDs and field names start with an ASCII letter, followed by up to 31 letters, digits, underscores or hyphens. Object prototype keys are reserved. Use exact `major.minor.patch` with one to six digits per component and no redundant leading zeros. Descriptions and binding tokens have a 320 UTF-16 code unit limit. Each schema declares 1–12 required fields on a plain record. Acceptable values are `string` (up to 4096 code units, also the scratch limit), `integer` (safe integer) and `boolean`. Extra fields, getters, nested values, unsupported controls and directional formatting are rejected.

The queue starts active. `pause()` stops new dispatches while existing work settles. `resume()` resumes the same queue. Ready steps run by descending integer priority (0–100), then submission order, skipping saturated groups. `status()` exposes running and retained counts, pause/close flags, spend and reservations. There is no preemption for priority changes or guarantee against starvation. Cancellation signals abort. Even an executor that ignores abort occupies a permit until it settles.

Every step declares a positive integer cost. Job and queue budgets range from 0 to 1,000,000,000 units. Enqueue reserves the entire chain against both caps or throws `budget` without starting work. Dispatch or manual replacement charges once. Cancellation and failure release unused reservations. Removing a job never refunds spend. These units have no billing effect.

`takeOver(step)` requires a queued or running step and its own authorization. It cannot skip approval. `supply(step, output)` validates the manual result before advancing. A terminal success accepts `rate(0…100)` once. `read().events` records step, agent ID, version, role, transition, charge and cumulative spend for inspection without re-executing operations. Synchronous misuse throws stable codes such as `denied`, `recursive`, `expired`, `input` or `schema`. Executor errors become `failed` with `executor` or `output`, without exception text.

## Existing contracts and checks

[Agent Graph](../../../../examples/work-plugin-agent-graph/README.md) owns its workflow language, review barriers and vault checkpoints. [Agent Team](../../../../examples/work-plugin-agent-team/panels/component.json) uses separately granted model capabilities. [Tool Lab](../../../../examples/work-plugin-tool-lab/panels/component.json) uses the [session tool contract](work.d.mts), including a handle, generation, schema ID, native approval and call receipt. Local queue approval grants none of these rights. Older hosts need no new agent command. Use the example's supported engine range for mounting.

From the repository root run `node --test crates/foundation/work-plugin-api/sdk/agents.test.mjs` and `node tests/e2e/agent-queue.cjs`. The latter mounts the packed HTML in the desktop bridge with an offline Chromium page. It checks real local output and absence of network and business calls. Native installation and live host authorization are outside this test.
