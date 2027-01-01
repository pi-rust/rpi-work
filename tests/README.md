# Running tests

**English** · [简体中文](README.zh-CN.md)

Run these commands from the root. Desktop has a separate workspace from the Rust node, client, CLI and components.

```bash
cargo build --locked -p work-client --bin acp-fixture
WORK_SESSION_ACCESS_ACP_FIXTURE="$PWD/target/debug/acp-fixture" cargo test --workspace --locked
cargo test --locked -p work-host --features test-fixtures --test setup_flow
cargo test --locked --manifest-path apps/work-desktop/Cargo.toml
node --test tests/structure/*.test.cjs
node tools/review/check-structure.cjs
node tools/review/check-node-boundaries.cjs
```

Run `flutter analyze` and `flutter test` under `apps/work-mobile`. Set the fixture paths for [node integration](../apps/work-mobile/README.md#real-node-protocol-tests).

Real process smoke tests are ignored by default. Use isolated working and agent directories and pass `--ignored --exact` to the test binary. Some rpi versions require valid provider configuration even without a prompt.

| Test | Configuration |
| --- | --- |
| `live_turn_snapshot` | On macOS run `python3 tests/e2e/workspace-snapshots.py <desktop-test-binary> <rpi>` with `ui-tests`. The isolated loopback model invokes a real file write. The test checks navigation, refreshed session access, file versions and the recorded patch. Native confirmation requires separate UI testing. |
| `local_workspace_smoke` restart | `RPI_WORK_SMOKE_BIN` points to installed rpi |
| `transport_fixtures` / `installed_rpi_runtime_passes_rpc_handshake` | `RPI_WORK_RPI_BIN` points to installed rpi |
| `transport_fixtures` / `installed_acp_adapter_passes_handshake` | `RPI_WORK_ACP_SMOKE_BIN` points to an ACP stdio adapter. `RPI_WORK_ACP_SMOKE_ARGS` accepts a JSON array of strings. |

### Desktop tools

Run these checks from an interactive desktop with Python 3.11+ and a compatible `rpi` executable. Use macOS 14 or newer for named WebKit profiles, Windows with the WebView2 Runtime, or Linux with X11 and WebKitGTK. On Windows, pass the `.exe` paths for both programs.

```sh
python3 tests/e2e/desktop-tools.py /path/to/work-desktop /path/to/rpi
```

The test opens a real window with a temporary project, agent directory and settings. A loopback model calls the bundled extension to test sessions, files, settings, browser navigation, forms, screenshots, tiled profiles, resource previews and MCP configuration. The installation check stops at the trust prompt. On macOS, `python3 tests/e2e/desktop-tools.py --native-browser` also checks native WebKit controls and profile isolation across restarts.

On an unlocked Mac with macOS 14+ and capture permission, run `python3 tests/e2e/desktop-tools.py --native-capture` to verify the color and isolation of two overlapping sample windows. Run `python3 tests/e2e/desktop-tools.py --ui-screenshot /path/to/work-desktop /path/to/rpi` separately. Verify the temporary test session and choose **Allow once** in its window to check the JPEG returned to the loopback model. The test keeps the image in memory.

On macOS build desktop and a compatible rpi-web extension with frontend assets first. The test installs it temporarily, uses Chromium and local model responses, and checks installation, password, domains, refresh during streaming and session continuity after disabling Web.

```sh
node tests/e2e/desktop-web-attachment.cjs \
  /path/to/work-desktop /path/to/rpi /path/to/librpi_web_extension.dylib \
  /path/to/rpi-extension/packages/rpi-web/frontend
```

For isolated loopback EasyTier tests use 2.6.4 `easytier-core` and the device-credential library built by `rpi-extension/.github/scripts/build-easytier-sdk.sh`. For mobile run `flutter pub get` under `apps/work-mobile` and add Dart to PATH first. Replace `.dylib` with `.so` on Linux.

```sh
cargo build --locked -p work-node-service --example desktop_fixture -p work-client --bin rpc-fixture
python3 tools/review/smoke-easytier.py /path/to/easytier-core target/debug/examples/desktop_fixture target/debug/rpc-fixture /path/to/libeasytier_ffi.dylib
python3 tools/review/smoke-easytier.py --p2p /path/to/easytier-core target/debug/examples/desktop_fixture target/debug/rpc-fixture /path/to/libeasytier_ffi.dylib

cargo build --locked --manifest-path apps/work-mobile/vendor/Cargo.toml --no-default-features --features mobile --target-dir apps/work-mobile/build/rpi-node
python3 tools/review/smoke-easytier.py --network-sdk apps/work-mobile/build/rpi-node/debug/librpi_node.dylib /path/to/easytier-core target/debug/examples/desktop_fixture target/debug/rpc-fixture /path/to/libeasytier_ffi.dylib
```

Both modes check concurrent phone access, peer isolation, unsolicited connections and other ports against a reachable control. Default mode also checks revocation, restart, relay loss and direct fallback. `--p2p` tests direct loopback peers only.

For browser prototypes run `npm ci --prefix tools` and `npm run install-browser --prefix tools` or set `CHROME_PATH`. Node and resource integration lives in `tests/e2e/`. [Historical Dioxus and React tests](https://github.com/pi-rust/rpi-work/tree/8c57933a73c5313ddca618ff1a93eec6fc34d695/tests/README.md)

## Plugin compatibility and performance

Run `python3 tests/e2e/plugin-release-source.py <rpi-work>` in an isolated fixture to exercise schema 2 discovery, stable selection and digest rejection. Use `python3 tests/e2e/plugin-performance.py <previous-test-binary> <new-test-binary>` to alternate the same desktop `ui-tests` workloads on a single macOS or Linux host. Match the compiler, features and optimization profile. One warm-up precedes seven measured runs by default. The medians cover whole test process duration and peak resident memory. These include fixture setup and teardown and cannot represent individual keystroke latency or native startup time.

Run `python3 tests/e2e/editor-services.py <rpi-work> <desktop-test-binary>` for isolated registration, real selection, approval, revocation, apply and undo. The GPUI test window uses a fixture-driven port because it has no native WebView handle. Run the SDK `editor.test.mjs` and `model-lab.cjs`, `agent-lab.cjs`, `knowledge-lab.cjs`, `tool-lab.cjs` under `tests/e2e/` for separate panel and script coverage.
