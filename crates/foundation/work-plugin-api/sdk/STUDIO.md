# WorkrPi Plugin Studio

[简体中文](STUDIO.zh-CN.md) · [Offline SDK and panel preview](DEVELOPMENT.md)

Run in a trusted WorkrPi checkout with Node 22.13+ and the locked Cargo dependencies available offline. Studio is opt-in. It does not install or publish plugins, run package scripts, or connect to a desktop account. Keep the random loopback URL private and stop the process with Ctrl+C.

```sh
sdk=crates/foundation/work-plugin-api/sdk
scratch=$(mktemp -d "${TMPDIR%/}/plugin-studio.XXXXXX")
node "$sdk/dev.mjs" init "$scratch/demo" --id example.studio --template panel
node "$sdk/dev.mjs" slots inspector
node "$sdk/dev.mjs" studio "$scratch/demo" --against 1.0.0
```

`init` only creates a new directory. Choose `panel` (the original default, including the SDK and a notification action), `card` (project task progress), `prompt` (review command) or `settings` (read-only help). `slots [FILTER]` searches canonical desktop names and aliases from this checkout's `ui_slots!` registry. The Rust inspector validates placement and scope.

## Explore a valid source directory or tar

- **Package** lists the SHA-256 digest, compiled sizes, dependency requirements, digest pins, external resources and host results. The slot explorer links matching declarations and shows nested targets. Nested key values stay private.
- **Manifest & playground** starts with sample data. Open your local `plugin.json` explicitly to edit it. Preview titles, prompts, settings, progress, badge and metric components as inert text and native controls. Other components show their kind. On a directory, **Validate draft** sends up to 64 KiB to the same loopback origin. The server replaces only the manifest in an in-memory copy and runs `dev_inspect` for the primary host. Bundled resources must still match. Download an accepted `plugin.json` before switching views or changing the source. Tar previews are read-only. Drafts never overwrite files or change the package used by tests.
- **Permissions & events** starts with no grants. Select a panel, locality and action, then probe with empty arguments. Worker permissions are informational. Emit a synthetic theme event and inspect the SDK debugger's bounded history and aggregate mock timings. Arguments, return values and error bodies stay out of the history. Changing a grant or context closes the old client. Source changes, including same-byte replacement, retire the view and its grants. For interactive JavaScript in a sandboxed panel, use the separate `serve` command on trusted input.
- **Release** runs the admission tests against the source snapshot and combines results with the host matrix and review advice.

## Independent checks

```sh
node "$sdk/dev.mjs" plugin-test "$scratch/demo"
node "$sdk/dev.mjs" compat "$scratch/demo" --against 1.0.0
node "$sdk/dev.mjs" release-check "$scratch/demo" --against 1.0.0
```

The primary `--host` defaults to the desktop version. `studio`, `compat` and `release-check` accept repeated `--against` flags for up to eight distinct stable versions including the primary host. Each row checks the same bytes on the current platform with this checkout's parser. This tests version requirements and archive acceptance. It cannot emulate historical binaries or confirm that external dependencies are installed.

`plugin-test` runs default-denial, granted local, granted remote and queued revocation probes. A zero count means there were no panel/action combinations. `release-check` adds archive, dependency and matrix results, with optional `--screenshots DIR` checks as in `check`. These commands print JSON and return nonzero on validation or test failures. Review advice is informational. Review real grants, screenshots and installed resources separately. Existing `test SOURCE [--browser]` includes the new SDK contract suites. No command submits a release.

## Completion and generated files

Open **SDK & files**. Type `work.call("not` or `desktop.notify` in the call draft, click `notify` and replace the selected `args` with `{text:"Hello"}`. Suggestions insert only declared panel actions from the current source snapshot. The draft never executes. Search all SDK operation signatures below it. Click a filename to download types, a reference or an initial release draft.

To generate the same files outside the package, continue the example above.

```sh
node "$sdk/dev.mjs" api desktop.data
node "$sdk/dev.mjs" complete "$scratch/demo" --filter notify
cp "$sdk/work.d.mts" "$sdk/scoped-data.d.mts" "$scratch/"
node "$sdk/dev.mjs" types "$scratch/demo" > "$scratch/plugin.d.mts"
node "$sdk/dev.mjs" docs "$scratch/demo" > "$scratch/API.md"
node "$sdk/dev.mjs" release-notes "$scratch/demo" > "$scratch/RELEASE.md"
```

`api` reads `ProjectOperations` and `ScopedDataApi` directly from the trusted checkout without an inspector. `complete` filters JSON suggestions by action ID or capability, including restrictions and signatures. Filters accept up to 96 ASCII letters, digits, dots, underscores or hyphens. `types` derives `ProjectClient<Actions>` and input/output types for declared actions. Missing signatures block generation. Keep both SDK declarations beside `plugin.d.mts`. TypeScript editors can use `import type {Work, Input, Output} from './plugin.mjs'` to type an existing client. Types confer no permissions.

```ts
import type {Work, Input, Output} from './plugin.mjs'
function notify(work: Work, input: Input<'notify'>): Promise<Output<'notify'>> {
  return work.call('notify', input)
}
```

## Components, faults and migration review

In **Manifest & playground**, open a schema 2 draft in directory mode. Drag progress, badge, metric, alert, empty state or list onto a card or the end zone, or click to add. Cards reuse the `card` template’s project scope and `workspace.tasks.items` with a fresh ID. Drag cards or use Up and Down to change manifest order. Explicit `order` fields survive and host ordering rules still apply. Remove entries or edit fields in JSON and validate again before download. The limit is 32 entries. External drops never import text, URLs or files as components.

Use the initial tar as a baseline. Repeat the final two commands after changing the example directory.

```sh
node "$sdk/dev.mjs" pack "$scratch/demo" --out "$scratch/previous.tar"
node "$sdk/dev.mjs" scan "$scratch/demo"
node "$sdk/dev.mjs" simulate "$scratch/demo" --grant desktop.notify --fault revoke
node "$sdk/dev.mjs" migrate "$scratch/demo" --previous "$scratch/previous.tar"
node "$sdk/dev.mjs" release-notes "$scratch/demo" --previous "$scratch/previous.tar"
```

- **Release** and `scan` share offline rules. Dynamic code, private key markers, missing panels and missing signatures make `scan` exit nonzero. Review HTML sinks, network use, persistent storage, sensitive actions, restricted probes, unpinned external dependencies and worker permissions separately. Rules inspect declarations and compiled panel text offline and report only rule, severity and target per finding. Comments may match and obfuscated code may escape detection. Worker source and resource bodies are outside the scan.
- Choose a fault in **Permissions & events** or pass `--fault failure|timeout|revoke|navigate`. Each fault probe starts with a fresh mock client. Only calls passing grants, locality, scope and empty-argument checks encounter handler failure, an SDK timeout, mid-call revocation or navigation. `injected` records whether injection ran and `outcome` comes from SDK diagnostics. Admission probes perform no real operation. Omit `--fault` for the previous output format.
- `migrate` and `release-notes` compare separately accepted packages for the same plugin and target. `--previous-host` selects a stable host for the baseline and defaults to `--host`. Review schema, host requirements, panels, slots, actions and restrictions, worker permissions, dependency versions and pins. `migrate` exits nonzero on a downgrade, a replaced archive at the same version, missing types, custom limits, removed or changed entries, new grants or new dependencies. You can still generate release notes for review. Check nested key values, configuration, state migrations and script behavior separately. These commands never modify packages, execute migrations or publish.

## Offline verification

Run `node --test "$sdk"/*.test.mjs` and, with the repository's Playwright and Chromium, `node --test "$sdk/dev/studio.browser.mjs"`. Run `node --test "$sdk/dev/studio.contract.mjs"` with the offline Rust workspace available. Studio uses a fixed route table, a private URL prefix, exact Host checks and same-origin JSON POSTs bound to the loaded revision. It does not serve raw manifests, panel HTML, worker code or arbitrary file paths.

## Review a marketplace submission offline

```sh
node "$sdk/dev.mjs" listing "$scratch/demo" > "$scratch/LISTING.md"
node "$sdk/dev.mjs" audit "$scratch/demo" --previous "$scratch/previous.tar" --against 1.0.0 > "$scratch/audit.json"
```

`listing` creates a Markdown draft with the package identity, digest, host requirement, UI locations, panel and worker permissions, dependencies and local trial steps. Set `LANG` to `zh_CN.UTF-8` or `en_US.UTF-8` to choose a language if `LC_ALL` is unset. Review the description, data handling and instructions yourself. The generator omits package prose, scripts and nested slot values.

`audit` checks one immutable archive snapshot with the same Rust inspector, host matrix, empty-argument permission simulations, panel scanner and optional screenshot validator as the individual commands. Use `--screenshots DIR` to check image structure. For an update, specify `--previous SOURCE` and optionally `--previous-host VERSION` to include version and declaration changes. Without a baseline, `baseline` is `null` and the tool makes no claim about changes. The JSON includes the archive digest, finding IDs, counts and changed declaration keys. It excludes screenshot names, panel source, previous field values and dependency paths.

- `blocked` covers rejected target versions, failed admission tests, scanner errors, a downgrade or a new digest under a reused version.
- `review` flags external dependencies, workers, custom limits, scanner warnings, migration concerns or screenshot review. A UI submission needs a human to check the images for private content even when their structure is valid.
- `checked` means these automated checks found no outstanding issue. Inspect test counts for missing coverage. Neither the scanner nor simulations execute the submitted code. They cannot verify runtime behavior, signing, real grants or historical binaries.

Only `checked` exits with zero. A malformed input or inspector failure returns a nonzero exit code with a short error on stderr. This optional command leaves `release-check` unchanged. It does not approve, sign, install or publish a package.

## Native grants for independent workspaces

An independent workspace declares `desktop.workspace.launch`. The API catalog also reads `NativeWorkspaceGrants`. A `never` signature identifies a host-only control. `complete` marks every workspace grant `nativeOnly`, including storage and draft grants. `types` generates only the `WorkspaceGrants` mapping. Independent workspaces have no panel RPC bridge. The simulator must deny panel calls even with local grants, on remote sessions and after revocation. Ordinary panels keep their separate storage and draft authorization checks.

`audit` flags `nativeWorkspace` for manual review. Verify the runtime digest and platform, native confirmations, grant invalidation and process cleanup. Unknown permissions still block automated review. The checker does not start the runtime.
