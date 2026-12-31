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

## Offline verification

Run `node --test "$sdk"/*.test.mjs` and, with the repository's Playwright and Chromium, `node --test "$sdk/dev/studio.browser.mjs"`. Run `node --test "$sdk/dev/studio.contract.mjs"` with the offline Rust workspace available. Studio uses a fixed route table, a private URL prefix, exact Host checks and same-origin JSON POSTs bound to the loaded revision. It does not serve raw manifests, panel HTML, worker code or arbitrary file paths.
