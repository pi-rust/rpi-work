# Offline plugin development

[简体中文](DEVELOPMENT.zh-CN.md) · [SDK](README.md)

Run from the WorkrPi repository root with Node 22.13+ and a populated offline Cargo cache for the locked workspace. The CLI uses Node built-ins. Browser tests additionally use the existing `tools` Playwright and installed Chromium. No plugin installation or desktop configuration is needed.

```sh
sdk=crates/foundation/work-plugin-api/sdk
scratch=$(mktemp -d "${TMPDIR%/}/work-sdk.XXXXXX")
node "$sdk/dev.mjs" init "$scratch/panel" --id example.hello
node "$sdk/dev.mjs" report "$scratch/panel"
node "$sdk/dev.mjs" simulate "$scratch/panel" --grant desktop.notify
node "$sdk/dev.mjs" simulate "$scratch/panel" --remote
node "$sdk/dev.mjs" test "$scratch/panel" --browser
node "$sdk/dev.mjs" pack "$scratch/panel" --out "$scratch/panel.tar"
node "$sdk/dev.mjs" check "$scratch/panel.tar"
node "$sdk/dev.mjs" serve "$scratch/panel"
```

`init` creates a new directory containing a project inspector tab, a notification action and a copy of `work.mjs`. Edit `panels/index.html` while previewing. Keep tests, screenshots and output outside the input. Use `--host 1.2.3` to set the target on any command. The default comes from `apps/work-desktop/Cargo.toml`. The template declares that stable version as its minimum.

## Reports and packaging

`check` and `report` accept a package directory or an uncompressed tar. Both emit a JSON report on stdout and fail with a nonzero exit code and a JSON diagnostic on stderr. The report includes the target and required versions, archive SHA-256, schema, UI and nested slots, action capabilities, worker permissions, dependencies and compiled panel byte counts. `external` lists requirements that still need resolution at installation time. The selected host version tests `engines.work`. Validation uses this checkout's slot and capability definitions and build platform. It cannot reconstruct older releases or confirm installed resources.

`pack` writes the exact verified deterministic POSIX ustar bytes to a new file. Keep only declared payloads in the directory. The reader rejects hidden paths, case collisions, links, special files and empty directories. For every check, the CLI passes bytes on stdin to `cargo run --offline --locked -q -p work-plugin-api --example dev_inspect -- VERSION` in this repository. `Archive::parse` checks ownership, paths, permissions, dependencies, slot and scope rules and bundle compilation. Both source and compiled HTML must fit 64 KiB per entry. The archive limit is 32 MiB and 512 entries. No plugin JavaScript runs in Node.

`--screenshots DIR` on `check`, `report`, `test` or `pack` enables an optional local evidence check. Keep 1–8 lowercase PNG files named like `panel-1.png` in a separate directory. The local limits are 8 MiB and 4096 pixels per side per file. Use non-interlaced 8-bit RGB or RGBA with no text or EXIF chunks. The checker verifies PNG signatures, chunk checksums, bounded decompression and row filters. Images stay outside the tar. Review screenshots for private content and check publication rules separately.

## Preview and permission simulation

Open the printed random URL locally and keep it private. The server binds `127.0.0.1` on an ephemeral port by default. `--port` selects a specific port. A fixed route table, exact Host and optional Origin checks, sandboxed `srcdoc`, restrictive CSP and one message port per frame isolate the panel. Use a local browser for development. Stop with Ctrl+C. Only validated compiled panel documents and action metadata are sent to the browser.

All mock grants start disabled. Toggle `desktop.notify` to try the sample. Changing panels, locality or a grant replaces the frame and closes its port and mock client. Polling reloads changed bytes, drops simulated grants and removes stale previews on validation failure. Fix the source to recover. No host grants, credentials, project files or worker execution are provided. Only `desktop.notify` has a browser response fixture. Other calls fail closed. Use [devtools.mjs](devtools.mjs) for explicit fixture handlers in trusted tests.

`simulate` accepts repeated `--grant CAPABILITY` flags and optionally `--remote`. The `probes` array tests each panel/action pair with empty arguments against declaration, scope, inspector restrictions, `localOnly`, limits and mock grants. An allowed probe only describes admission to the mock. Real calls also need valid arguments, live registrations and any native approvals.

## Verification

```sh
node --test "$sdk"/*.test.mjs
node --test "$sdk/dev.browser.mjs"
node --test "$sdk/dev.contract.mjs"
```

The first two commands run offline without compiling Rust. The browser fixture uses the real SDK port handshake and the scaffold. The third exercises the CLI against Rust, including rejected archives. `test SOURCE` combines SDK and Rust checks with default-denial probes for the supplied package. Add `--browser` for the Chromium scenario with Rust-compiled HTML. Test output goes to stderr. No package-supplied Node tests or background scripts run.
