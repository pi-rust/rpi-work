# Offline plugin acceptance on Windows, macOS and Linux

**English** · [简体中文](plugin-platform.zh-CN.md)

Run [plugin-platform.py](../../tests/e2e/plugin-platform.py) from the repository root on each target machine with Python 3.8+ and a trusted local `rpi-work` executable. The default run uses only the Python standard library and the CLI. Replace the example binary paths with local paths. Choose a fresh report filename for each run.

On macOS or Linux, run

```sh
python3 -I tests/e2e/plugin-platform.py ./bin/rpi-work --report artifacts/plugin-platform-$(uname -s).json
```

On Windows, run in PowerShell

```powershell
py -3 -I tests/e2e/plugin-platform.py .\bin\rpi-work.exe --report artifacts\plugin-platform-Windows.json
```

Use a local temporary volume. The runner creates private working directories and redirects home, temporary, configuration, data and agent paths for child processes. It passes arguments directly, builds synthetic USTAR archives and uses an explicit local directory for updates. It cleans up temporary profiles on exit. These measures isolate test data. Only run trusted executables because the launcher does not enforce OS-level file or network restrictions.

## What the CLI run verifies

- Install a v1 prompt template by relative path and a v2 inspector by absolute path, both with spaces and non-ASCII characters. Check `list`, registration, exact grants and the cached archive digest. Read the v2 registry first after migration and compare both files on rejection.
- Reject traversal, backslashes, a drive-like segment, a Windows reserved name, case collisions, duplicate entries, a symbolic link, incompatible engines, malformed policy and missing or excessive permissions. A rejection requires CLI exit 1, diagnostic output and unchanged registration.
- Reject an incorrect digest and an update without renewed approval. Perform `update --source` from the local index, check the source identifier and reject downgrade. Remove and reinstall identical bytes with fresh approval. Verify the old plugin and the same ID in a second profile remain independent. Remove all registrations.

## Optional offline suites

Append any combination of these flags with explicit paths to existing executables. No build or download runs. For example, add `--node ./bin/node --workers ./bin/plugin_workers --sandbox ./bin/worker_sandbox --ui ./bin/work_desktop`. Use the corresponding `.exe` test binaries on Windows.

| Flag | Input and evidence |
| --- | --- |
| `--node` | Node with the TAP test reporter. Runs `client`, `work` and `context` SDK tests, including disposal and late replies. Requires positive counts with no skips. |
| `--workers` | `plugin_workers` integration executable with background support. Requires completion markers for IPC, device lifecycle, mailbox and project worker tests. |
| `--sandbox` | `worker_sandbox` executable. Runs `--probe` in a child and requires `restricted`. Unix checks include a denied loopback bind. Windows tests child process denial. |
| `--ui` | `work-desktop` test executable built with `ui-tests`. Verifies registration snapshots, host confirmation and stale or unauthorized offers. Each filter must pass exactly one test. |

## Reading the report

Stdout contains JSON. `--report` also creates a UTF-8 file and refuses to overwrite one. A failed suite, unsupported OS or file write failure returns a nonzero exit code. Check the exit code and `selectedPassed`. `suites` records each executable's SHA-256 when available, completed checks and `passed`, `failed` or `not_run`. Raw child output and profile paths stay out of the report. A failure stops the affected suite, so later checks in it have no evidence.

`Darwin` means macOS. Collect independent reports for each OS and architecture. Compare `untestedPlatforms` and `uncovered` before claiming coverage. The CLI run exercises installation and persisted authorization. Live session loading, native WebViews, native extensions, remote nodes and online catalogs require separate verification. See the [plugin specification](work-plugin-spec.md).

S14 verification (SEC-02/04, DAT-01/04, QA-01/02/04, GOV-01/02) on macOS arm64 passed 16 CLI checks with 0.1.93 and 0.1.94 fixtures. The 0.1.94 run also passed 39 SDK tests, Worker and sandbox checks and three UI cases. Windows and Linux remain untested.
