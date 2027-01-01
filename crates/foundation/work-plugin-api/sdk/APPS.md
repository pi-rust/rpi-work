# Panel applications and layout recovery

[简体中文](APPS.zh-CN.md) · [Types](app-runtime.d.mts) · [Cloud atlas](../../../../examples/work-plugin-app-runtime/README.md) · [Panel scopes](CLIENT.md)

`createAppRuntime` adds local navigation and explicit layout recovery to a protocol 1 panel. Bundle `work.mjs`, `workspace.mjs` and `app-runtime.mjs` inside the archive. The [example packer](../../../../examples/work-plugin-app-runtime/pack.py) builds one inline module. This optional helper changes no host API or existing panel grants. Use a compatible desktop and installer with `>=0.1.94, <0.2.0` for the example.

## Mount and navigate

```js
import {createAppRuntime} from './app-runtime.mjs';

// Call from work-ready with the panel client and a local view function.
function start(client, mount) {
  const scope = client.scope();
  const app = createAppRuntime(scope, {
    start:'/home',
    routes:{
      '/home':{mount},
      '/cloud':{mount, params:{kind:['cirrus','stratus']}, fields:{studied:['yes']}}
    },
    read:args => scope.call('restore',args),
    write:args => scope.call('save',args)
  });
  app.activate('A','/cloud?kind=cirrus');
  return app;
}
```

- `activate(id, launch?)` creates or resumes one of eight instances. A launch link is valid only on creation. Switching disposes the visible page scopes and keeps idle layouts in memory. `close()` discards the foreground instance in memory. `dispose()` ends the runtime. Parent scope disposal ends all instances.
- Use exact internal paths. Each segment, instance, field, parameter and choice uses 1–48 ASCII letters, digits, underscores or hyphens. Prototype names are reserved. Declare every required query parameter and each optional state field with a finite list of permitted values. The runtime rejects unknown, duplicate or missing parameters, encodings, fragments, traversal and external URLs. Query order follows the declaration. The limit is 32 routes, 160 characters per link, 16 parameters and 16 fields per route, 128 choices per declaration.
- Each visible group mounts through `createWorkspace` in a new child scope. A synchronous `mount(page)` may return cleanup. Use `page.instance`, `group`, `path`, `params` and `state` to draw local content. `page.update(fields)` replaces that tab’s fields in memory without remounting. Read `app.snapshot()` after editing. Every navigation remounts the visible pages. Ignore callbacks after `page.scope.signal.aborted`. Setup errors dispose the runtime.
- `move('open',link)` adds a tab. `visit` replaces the selected tab. `select` takes zero-based group and tab indices. `split` duplicates the current tab in a second group with independent state. `merge` preserves both groups’ tabs and the selection. `close` removes the selected tab, preserving at least one. `layout` accepts `columns` or `rows`. `pin` toggles the current link. Each instance holds eight tabs total, eight pins and eight unique recent links.

## Explicit reads and reviewed writes

Declare only local `desktop.data.get` and `desktop.data.commit` aliases. The host checks the archive, current local project binding and grants. Never accept a storage key, host action or project identity from a link. Keep saved fields non-sensitive. These keys share one project partition version. Instance isolation covers navigation and keys inside one plugin. The entire plugin shares the granted authority.

1. In a trusted user click handler, call `await app.restore()` for `app.<id>` or `await app.restore('backup')` for `app-backup.<id>`. The default slot is `main`. Check `found`. A missing record keeps the current layout and supplies the partition version. A present record replaces the in-memory layout after validation. Mounting and switching issue no requests.
2. Capture `const reviewed = app.snapshot()` when `reviewed.canSave` is true. Display the target slot, instance, version and layout. Keep that slot and snapshot together through confirmation. From a second trusted click, call `await app.save(reviewed, slot)`. The SDK verifies snapshot identity. The panel owns gesture checks and confirmation. The host independently checks authorization and commits one key atomically against the expected partition version.
3. A save must return the next version. A newer known partition version blocks a stale sibling save. Restore explicitly to refresh. Switching during a request drops that projection and invalidates the pending response. An already accepted write can still finish. Check the current instance again after awaiting a call.
4. Format 1 saves groups, selected tabs, enumerated page fields, orientation, pins and recent links within 8192 UTF-8 JSON bytes. Foreign instances, unsupported formats, malformed entries and regressing versions fail closed. A rejected or uncertain operation clears the affected view and version, then returns to the start page. Restore and inspect before saving again. There is no automatic retry, reset write, synchronization or grant expansion. A local backup shares the same archive and project lifetime as the main key.

## Hand off a public layout manually

Set a fixed `portable` profile such as `cloud-atlas-v1` in `createAppRuntime` only for public routes, parameters and enumerated fields whose mounts have no external effects. This option is disabled by default. Change the profile when semantics change. It identifies a format and cannot authenticate a sender. Review the content and exclude private information and grants.

1. On request, `exportLayout()` produces canonical ASCII JSON of at most 8192 bytes. It contains only the format, profile, orientation, selected group, tabs and enumerated state. The user transfers it manually. No clipboard or network access is involved.
2. Pass the original string to `reviewLayout(text)`. Show the target instance, groups, selections and page fields. The review rejects incompatible profiles, noncanonical JSON, duplicate keys, oversized input and undeclared pages without mounting imported views.
3. After confirmation, pass the exact review object to `applyLayout(review)` once. Changing the target snapshot, switching instances or reviewing again invalidates previous confirmations. Only the current in-memory view changes. Local pins, history, grants and storage versions remain intact. Saving requires separate confirmation. Tasks, sessions, identity, database contents and automatic sync are outside this format.
