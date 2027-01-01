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

## Profile an isolated Node test

Use a dedicated Node process and a trusted offline fixture. Set `PROFILE_DIR` to a new temporary directory and run the example from the repository root with `node --input-type=module`. The profiler connects to V8 on the current thread without opening a debugger port. The callback runs once and must terminate on its own. Never load untrusted plugin code into this process.

```js
import {profileFixture} from './crates/foundation/work-plugin-api/sdk/local-profile.mjs'
import {writeFile} from 'node:fs/promises'
import {join} from 'node:path'

const result = await profileFixture(function calculate() {
  const end = performance.now() + 100
  let sum = 0
  while (performance.now() < end) sum += Math.sqrt(sum + 1)
  return sum
}, {labels: ['calculate']})
const {before, after, samples, truncated, svg} = result
console.log({before, after, samples, truncated})
await writeFile(join(process.env.PROFILE_DIR, 'samples.svg'), svg, {flag:'wx'})
```

Width represents CPU sample count. Child calls appear above callers. Frames use numeric IDs by default. `labels` accepts up to 128 public ASCII identifiers of at most 64 characters each. V8 can inline functions. The graph stops at 64 levels or 2,048 boxes and sets `truncated` when it omits frames. Short runs can produce no samples. Call `memorySnapshot()` separately for V8 heap spaces and Node counters in bytes without dumping heap objects. RSS covers the entire test process. Other runtime activity can affect the numbers. Measure desktop and QuickJS processes separately.

## Verification

```sh
node --test "$sdk"/*.test.mjs
node --test "$sdk/dev.browser.mjs"
node --test "$sdk/dev.contract.mjs"
```

The first two commands run offline without compiling Rust. The browser fixture uses the real SDK port handshake and the scaffold. The third exercises the CLI against Rust, including rejected archives. `test SOURCE` combines SDK and Rust checks with default-denial probes for the supplied package. Add `--browser` for the Chromium scenario with Rust-compiled HTML. Test output goes to stderr. No package-supplied Node tests or background scripts run.

## Python packaging and signing handoff

[work_plugin.py](work_plugin.py) is an optional Python 3.10+ build helper in this trusted checkout. It uses the standard library and the same Node CLI and Rust inspector as above. It never loads Python from a plugin. Use the `sdk` and `scratch` paths created earlier. Choose a new output file.

```sh
PYTHONPATH="$sdk" python3 -B - "$scratch" <<'PY'
from pathlib import Path
from sys import argv
from work_plugin import pack, audit
folder = Path(argv[1])
archive = folder / 'review.tar'
package = pack(folder / 'panel', archive, host='0.1.94')
report = audit(archive, host='0.1.94', against=('0.1.95',))
print(package, report['status'], report['errors'], report['manual'])
PY
```

1. `pack` uses the native validator before writing a new file outside the source. `audit` returns the [offline audit](STUDIO.md) with optional `previous`, `previous_host`, `screenshots` and `against`. Invalid input raises `ReviewError`. A blocked report is a rejection. Review every manual item and verify the identity, digest, source, actual target versions and permissions independently.
2. After approval, call `signing_args(archive, host='0.1.94', approved_sha256=reviewed_digest)` with the independently approved digest. The helper checks this file on the primary host again and returns a tuple of arguments for the existing offline signer. It cannot establish approval from a digest alone or repeat your previous compatibility matrix. Never feed an unreviewed digest back automatically.
3. Follow the [publisher procedure](../../../../docs/guides/plugin-policy.md) separately. Use a protected key via standard input only. Do not pass a key to Python or the command line. Verify the ID, version and SHA-256 on the returned signature against the reviewed package because paths may change. The helper never signs, installs or publishes. To test locally run `python3 -I -B tests/e2e/plugin-python-sdk.py` from the repository root.

## Generate a plugin from Rust, TypeScript or Python

`init --language` creates standalone build-time source and instructions in a new directory. Choose `rust`, `typescript` or `python` and use an existing Rust 2021 compiler, an ES2022-capable TypeScript compiler and Node, or Python 3. Do not combine this flag with `--template`.

```sh
sdk=crates/foundation/work-plugin-api/sdk
scratch=$(mktemp -d "${TMPDIR%/}/work-generator.XXXXXX")
node "$sdk/dev.mjs" init "$scratch/project" --id example.progress --language python
(cd "$scratch/project" && mkdir package && python3 -I main.py > package/plugin.json)
node "$sdk/dev.mjs" pack "$scratch/project/package" --out "$scratch/card.tar"
node "$sdk/dev.mjs" sbom "$scratch/card.tar" > "$scratch/card.cdx.json"
```

All three projects turn completed and total counts into the same progress card. Each README gives the build command. The host loads only the packaged declarative manifest. Users need no compiler. The developer CLI never compiles or runs generated projects automatically.

`sbom SOURCE` takes a directory or archive and an optional `--host VERSION`. After host validation it emits CycloneDX 1.5 JSON with the archive digest and declared direct resources, versions, bundled or external delivery, and available hashes. `workrpi:coverage` is `declared-direct-only`. This command cannot infer transitive dependencies, licenses or the actual installation state of external resources. It reads no credentials and runs no plugin code.
