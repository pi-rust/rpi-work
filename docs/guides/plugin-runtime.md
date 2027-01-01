# Device worker lifecycle and limits

[简体中文](plugin-runtime.zh-CN.md) · [Plugin specification](work-plugin-spec.md)

Package `background/main.js` with a schema 2 manifest. The following `background` field permits an explicit signal from the native host. Merely installing this example leaves the worker asleep.

```json
{
  "background": {
    "activation": "onDemand",
    "permissions": ["background.run", "background.activation.signal"]
  }
}
```

```js
let signals = 0
work.on('signal', () => { signals += 1 })
work.on('message', () => ({ signals }))
```

Each additional grant requires declaration and approval for the archive. These grants apply to device workers only. They give no access to projects, sessions, files, network or native commands. Hosts that do not recognize a permission reject that manifest. Manifests without `background.recovery.bounded` keep their activation and retry policies.

| Permission | Effect |
| --- | --- |
| `background.activation.signal` | Only for `onDemand`. An explicit native action can wake the worker and call `signal` with zero arguments. A stopped worker must be started first. |
| `background.lifecycle.observe` | Allows installation and update notifications to wake the approved worker. `work.on('lifecycle', phase => {})` receives a phase name without user data. |
| `background.recovery.bounded` | Allows up to two automatic restarts following failures, including for `onDemand`. The worker starts fresh after the existing exponential cooldown. Failed requests, events and timers are never replayed by recovery. |
| `background.runtime.quota` | Limits bridge operations to 128 in each 60-second window, including logging, failed calls and operations during activation. Excess operations throw before reaching the destination. |

## Native host contract

Use `Client::invoke` with the target ID, current store revision and exact archive digest. Only the native host can issue `Command::Signal` or `Command::Lifecycle`. Panel commands and ordinary message bodies cannot synthesize either notification. A host must bind the signal to an explicit user action. Lifecycle delivery depends on the host invoking the corresponding registration command.

| Native event | Script order and conditions |
| --- | --- |
| New process | `activate`, then `started` for lifecycle subscribers. |
| `Lifecycle::Installed` or `Lifecycle::Updated` | Send after commit with the new registration. `installed` or `updated` follows startup if a launch was needed. The supervisor accepts one post-commit notification per live registration. |
| `Lifecycle::BeforeDisable` or `Lifecycle::BeforeUninstall` | Send after confirmation while the old registration is still authorized. Only a running worker receives `beforeDisable` or `beforeUninstall`, followed by normal shutdown. Dormant workers stay asleep. |
| Normal shutdown | `stopping` for subscribers, then `deactivate` and `dispose`. Only log and registration removal requests are accepted during shutdown. |

Treat notifications as best effort. Never make revocation depend on cleanup. Revocation, safe mode, process failure and forced termination may skip cleanup entirely. A stale revision, replacement registration or safe-mode transition invalidates delivery. Never retry an uncertain operation automatically.

## Resource use and isolation

`startup` launches an enabled, approved worker at supervisor startup. `onDemand` waits for an authorized trigger and sleeps after 60 seconds without use when no timer is pending. QuickJS runs in a separate child process with a 16 MiB JavaScript heap limit and a 384 KiB stack limit. The existing 64 KiB frame limit, 64-operation budget per supervisor action and three-second action deadline still apply. An unresponsive worker loses its process and live registrations.

`Command::Metrics` retains aggregate counts, durations and up to 64 recent operations. With the quota grant, `resourceUsage` adds `windowSeconds`, `bridgeLimit`, `bridgeUsed` and cumulative `rejected`. With bounded recovery, `recovery` reports `attempts`, `limit`, `pending` and `exhausted`. Restart and quota counters live in the supervisor for the current authorization lifetime. Reloading a process preserves them. Replacing the registration, changing safe mode or restarting the supervisor clears them. Metrics omit arguments, results and exception text. Keep sensitive information out of `work.log`.

The native debugger's `Client::invoke` call with `Command::Metrics` also returns `processUsage` for the current device worker. The supervisor checks `background.run`, registration identity, device policy and safe mode. It samples only its own running child on request. It never wakes a worker, extends the idle period, polls for usage or accepts a PID. The panel action `desktop.runtime.metrics` maps to `Command::PanelMetrics` and keeps its existing response. Plugins receive no process data. Native clients should allow older hosts to omit `processUsage`.

| `processUsage.status` | Meaning |
| --- | --- |
| `Ready` | `cpuTimeUs` is cumulative user and kernel CPU time in microseconds since this child started. `residentBytes` is current resident memory on macOS and Linux or the working set on Windows. A replacement process starts its own counters. |
| `NotRunning` | Dormant, stopped or exited. No counters are returned. |
| `Unavailable` | The OS could not provide a complete sample. No prior values are reused. |
| `Unsupported` | The platform has no sampler. |

With `background.recovery.bounded`, `exhausted` becomes true when the second restart is attempted. That process may continue running. If it fails, the supervisor clears its live registrations and sets `Command::Status.stopped` to true for that worker alone. Messages and signals cannot wake it even after cooldown. An authorized explicit `Start` or `Reload` can resume it after cooldown with the same remaining budget. The installed plugin and other workers keep their existing settings.

Cross-plugin services and events continue to require reciprocal `background.connect.<peer>` grants and the relevant service or event grants. `work.services.call` checks the requested version and input/output signature. `work.events.publish` targets live subscribers. For offline delivery use `enqueue`, `receive` and `ack` with their own grants. A new registration cannot consume the prior installation's mailbox.

Run `cargo test --locked -p work-host --features background --test plugin_workers` for the offline suite. Append `-- --idle` to test the 60-second idle period and reactivation separately with a temporary registry and a real worker process.

## Existing persistent tasks and credentials

For a local project, `desktop.jobs.create` requires a user-reviewed worker task and a unique `requestId`. The host stores the task, attempts and checkpoints in the project plugin store. Use non-sensitive test input. After a restart, query `desktop.jobs.list` and `desktop.jobs.get` first. Check the original task and attempt before confirming `desktop.jobs.resume`. Resume retains the checkpoint. A confirmed `desktop.jobs.retry` starts a new attempt without the old checkpoint. Never automatically resubmit a write with an unknown outcome. Request progress, pause, cancellation and subscriptions separately. [Three-process recovery test](../../tests/e2e/plugin-jobs.py).

For an HTTPS bearer credential, declare allowed domains and independently request `desktop.secrets.request`, `desktop.secrets.use` or `desktop.secrets.revoke`. The native picker supplies the file and the OS credential store binds the credential to the approved archive, project, root, alias and endpoint. Use returns only HTTP status. The encrypted document API is for plugin data and does not export these credentials. [Storage and endpoint checks](../../apps/work-desktop/src/data/plugin_sessions/secrets.rs).

## Conditional one-shot timers

Use the on-demand grants above. After the user signals the worker from the debugger, it waits at least 300 ms before checking the condition. A new signal replaces the pending timer. A message cannot impersonate the signal and `disarm` only clears the condition. `work.after` takes an integer from 100 to 86,400,000 milliseconds, with up to 64 pending timers per process. Timers live only in this process and are never replayed after stopping or revocation. The example only increments an in-memory counter.

```js
let pending = null, armed = false, completed = 0
work.on('signal', () => {
  if (pending !== null) work.cancel(pending)
  armed = true
  pending = work.after(300, () => {
    pending = null
    if (armed) completed += 1
    armed = false
  })
})
work.on('message', action => {
  if (action === 'disarm') armed = false
  return { pending: pending !== null, completed }
})
```
