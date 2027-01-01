# Recovering interrupted plugin installations and updates

[简体中文](plugin-transactions.zh-CN.md)

The local node checks the plan again under its lifecycle write lock, runs native operations individually and reads back the global catalog. It reuses exact matches and schedules new installs before same-version reinstalls and upgrades. An accepted worker keeps the lock through verification and compensation even if the caller disconnects. The caller can proceed to plugin registration only after verification of all resources and external dependencies.

## Automatic compensation

On failure in a multi-resource batch the node reviews acknowledged writes in reverse order. It attempts native removal only for a bundled item absent before the installation whose receipt and fresh catalog agree on name, kind, scope, source, version, path, ownership and digest. It rechecks native management capabilities and saved project and session references before each inverse operation. For an explicitly approved same-version reinstall of an exclusive extension it can reinstall the original snapshot if its path, contents and previously authorized identity still verify. Both removal and restoration require native confirmation and fresh catalog verification.

The node leaves existing resources, shared extensions, external dependencies, writes with incomplete legacy receipts and writes with unknown results in place. Upgrades cannot be downgraded. Native operations commit individually by name. The lock covers this node only. External writers or a crash can leave a partial installation. Compensation does not cover a later host registration failure, replay operations or delete staging sources that native receipts may reference.

## Find and inspect outstanding transactions

Close the local desktop or headless node first. These commands acquire private ownership of the same local data directory. They accept no remote endpoint, authentication, market source or permission flags. Nothing runs on startup. Output is JSON.

```sh
rpi-work plugin-transactions list
rpi-work plugin-transactions inspect ID
rpi-work plugin-transactions inspect ID FILE.tar
```

Use the exact `install-*` ID from `receipts` or the `plugin_install_receipt` error. `list` reads only local journals. `rejected` counts invalid or unreadable entries. Preserve damaged files for administrator review. `inspect` reads the current global catalog, checks native management capabilities, compares resource identities and checks saved project and session references. Providing the original trusted TAR also checks its SHA-256 and allows a read-only comparison of immutable snapshots, all resources and dependencies. The command never creates a missing snapshot. `items[].archiveState` reports exact matches, missing or different resources, unverified snapshots, external dependencies and unknown targets. Even `exact` leaves an unknown operation unresolved.

| `review.next` | How to proceed |
| --- | --- |
| `resolve_unknown_write` | Keep the resources. Inspect the native operation and its current result with the local administrator. A matching name or digest alone cannot resolve a lost reply. |
| `review_global_resources` | Check `items[].current` for changed, shared, missing, unverified or referenced entries. Check other plugins, current permissions and the original source before acting. Never downgrade an extension. |
| `inspect_original_tar` | Repeat `inspect` with the original trusted TAR to check registration eligibility. |
| `review_registration` | Check the plugin ID, version, archive SHA-256 and `registry`. Only a top-level `registerConfirmation` offers the action below. |
| `review_new_install` | If every outcome is known and installation is still desired, start a new review through the usual install or update command. |

## Confirm a single action

```sh
rpi-work plugin-transactions register ID FILE.tar REGISTER_CONFIRMATION
rpi-work plugin-transactions archive ID ARCHIVE_CONFIRMATION
```

- `register` uses `registerConfirmation` from the TAR inspection. It completes local registration only. The normal installer checks policy, version, pins and grants under the registry lock. The command rechecks the original TAR, receipt, current management profile, saved references and native state. A different registry revision or changed evidence invalidates confirmation. It issues no native writes or downloads. The receipt remains available for review. Check `rpi-work list` after a lost reply.
- Registration requires an independently trusted local TAR with all planned writes acknowledged or unchanged and all identities verifiable. Shared targets, ambiguous ownership, missing evidence, existing market or development registrations, disabled plugins, background workers and panel permissions require separate review. Use the original installation workflow once all outcomes are known. This command grants no permissions and cannot replace a same-version build with another digest.
- `archive` uses `review.archiveConfirmation`. It rechecks the review and moves only that receipt into a fresh directory under `artifacts/plugin-transactions/reviewed/`. It preserves unresolved evidence and leaves resources, staging sources and registrations untouched. Archiving does not establish that the operation succeeded. If the catalog is unavailable or confirmation is stale, keep the receipt and inspect again.

## Receipt format and limits

Before any native plugin write, including single-resource updates, the owner creates a local `artifacts/plugin-transactions/install-*` journal. Successful native verification normally clears it before host registration. A crash after cleanup or a registration failure may leave no receipt. In that case verify the global catalog and registration independently before a fresh review. Single-resource failures do not trigger automatic compensation.

The first JSON line contains the archive SHA-256 and plan. Each `target` hashes the UTF-8 kind (`Package`, `Skill` or `Extension`), a space and the name. Schema 2 adds hashes of management capabilities and available reply identities. Schema 1 supports inspection and receipt archiving only. Receipts contain no plaintext names, paths, configuration or native output. They confer no authority.

Events use a zero-based plan `index`. `pending` and `compensating` record intent, `acknowledged` a native reply, `unchanged` reuse, `removed` and `restored` verified compensation, `retained` skipped compensation and `review` an unresolved result. A final `verified` refers only to native verification. Missing events, truncated tails, `plugin_install_journal_incomplete` and disconnects require manual investigation. The reader rejects invalid transitions, duplicate fields, links and oversized receipts (32 KiB, 32 operations). Discovery stops above 1,024 directory entries. Keep external writers away during review. No recovery command replays or reverses native writes.
