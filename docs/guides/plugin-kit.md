# Offline workspace plugin kits

[简体中文](plugin-kit.zh-CN.md)

Use `rpi-work plugin-kit` to carry a set of static reference cards and settings pages between devices. Each operator explicitly selects a local JSON file. Opening a workspace never reads it automatically. Installation creates enabled, **device-wide** local TAR registrations through the host. It does not change project trust, session access, panel grants or background permissions. No node, worker, model, download or catalog is involved.

## Prepare a kit

Place the selected `kit.json` and all uncompressed POSIX ustar archives in one local directory. Verify their provenance independently. Use [the plugin format](work-plugin-spec.md) with a root `plugin.json`. The following minimal manifest contributes a static home card.

```json
{
  "schemaVersion": 2, "id": "team.guide", "version": "1.0.0", "name": "Team guide",
  "engines": {"work": "*"},
  "contributions": [{"type":"ui", "id":"guide", "slot":"home.cards", "title":"Team guide", "text":"Check the release checklist."}]
}
```

Kit v1 also accepts `settingsPanel` display fields. Only device-scoped, passive `home.cards` and static settings panels are supported. Omit actions, controls, conditions, configuration, nested slots, prompts, HTML, scripts, workers, native resources and resource dependencies. The host validates compatibility and archive contents. An interactive package needs separate review outside the kit.

Write `kit.json` using the exact IDs, SemVer strings and lowercase SHA-256 digests of the complete TAR files. Replace both illustrative digests below with verified values. `shasum -a 256 guide.tar help.tar` computes local digests. A digest alone cannot authenticate a publisher.

```json
{
  "schemaVersion": 1,
  "packages": [
    {"archive":"guide.tar", "id":"team.guide", "version":"1.0.0", "sha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", "stage":1},
    {"archive":"help.tar", "id":"team.help", "version":"1.1.0", "sha256":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb", "stage":2, "requires":["team.guide"]}
  ]
}
```

- Use 1–24 packages and consecutive integer stages starting at 1. Each optional `requires` entry names one exact ID pinned in an earlier stage. Duplicate dependencies, canonical ID aliases, repeated hashes, case-insensitive filename collisions and unknown fields are rejected. No field can grant permissions.
- The selected `.json` and normalized lock are limited to 64 KiB each. Every `.tar` is limited to 1 MiB including padding. Use a basename of at most 128 ASCII bytes starting with a letter or digit and containing only letters, digits, dots, underscores or hyphens. Avoid consecutive dots and reserved device names. URLs, parent traversal, symbolic links and non-regular files are rejected. Use physical paths without symlinked ancestors. Linux also requires `/proc/self/fd`.
- The kit preflights all stages against the active registry, legacy manifests, host policy and capacity. An existing enabled, non-development registration with identical manifest, digest and no grants can satisfy a pin. All other ID conflicts block the kit. Keep the existing registration and choose a compatible kit or a different plugin ID. No package is overwritten, re-enabled or removed.

## Review and install

Choose a fresh output filename. Shell redirection truncates an existing file. Keep the generated lock beside its TARs, and copy them together when moving the kit.

```sh
rpi-work plugin-kit lock kit.json > kit.lock.json
rpi-work plugin-kit inspect kit.lock.json
```

`lock` emits normalized JSON only on success. `inspect` reports the SHA-256 of that normalized output including its trailing LF, plus each pin and its state. Both commands may create the host registry lock file. Neither commits a registration. If preflight fails, inspect the original JSON for `issue` and `suggestion` codes. Fix invalid paths or pins, select a static alternative, or consult the device policy administrator. Structural errors go to stderr. Errors return a nonzero exit status.

Review all rows and `nextStage`. For each stage you choose to install, replace `CONFIRMATION` with the corresponding 64-character `confirmation` from a fresh inspection of that exact file.

```sh
rpi-work plugin-kit install kit.lock.json 1 CONFIRMATION
rpi-work plugin-kit inspect kit.lock.json
rpi-work plugin-kit install kit.lock.json 2 CONFIRMATION
rpi-work plugin-kit inspect kit.lock.json
rpi-work list
```

The confirmation binds the file path, reviewed pins and states, local configuration directory, host version, registry revision and stage. `install` repeats preflight and commits the verified bytes for the next pending stage in manifest order. It checks absence under the host lock and reads back each registration. `nextStage` and `confirmation` become `null` when every pin is satisfied. A registration receipt covers installation only. UI visibility depends on the desktop and its display preferences.

## Read the receipt

Stages and kits are **not atomic**. Keep stdout even on failure. `installed` confirms a new registration, `unchanged` preserves an exact match, and `deferred` belongs to a later stage. At the first failure the command stops. `failed` indicates a known failure, `unknown` means the result could not be confirmed, and `notAttempted` identifies remaining entries in this stage. There is no automatic retry or rollback. After an interruption, missing receipt or `unknown` result, check `list` and `inspect` against the same local registry. Resolve discrepancies before making a new decision. Confirm only the remaining work after review.

For offline verification run `cargo test --offline --locked -p work-cli --bin rpi-work`, `cargo build --offline --locked -p work-cli --bin rpi-work`, then `python3 tests/e2e/plugin-kit.py target/debug/rpi-work` with the actual binary path. The test creates and removes a private temporary registry.
