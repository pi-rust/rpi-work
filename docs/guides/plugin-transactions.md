# Recovering a failed multi-resource plugin installation

[简体中文](plugin-transactions.zh-CN.md)

The local node checks the plan again under its lifecycle write lock, runs native operations individually and reads back the global catalog. It reuses exact matches and schedules new installs before same-version reinstalls and upgrades. An accepted worker keeps the lock through verification and compensation even if the caller disconnects. The caller can proceed to plugin registration only after verification of all resources and external dependencies.

## Automatic compensation

On failure the node reviews acknowledged writes in reverse order. It attempts native removal only for a bundled item absent before the installation whose receipt and fresh catalog agree on name, kind, scope, source, version, path, ownership and digest. It rechecks native management capabilities and saved project and session references before each inverse operation. For an explicitly approved same-version reinstall of an exclusive extension it can reinstall the original snapshot if its path, contents and previously authorized identity still verify. Both removal and restoration require native confirmation and fresh catalog verification.

The node leaves existing resources, shared extensions, external dependencies, writes with incomplete legacy receipts and writes with unknown results in place. Upgrades cannot be downgraded. Native operations commit individually by name. The lock covers this node only. External writers or a crash can leave a partial installation. Compensation does not cover a later host registration failure, replay operations or delete staging sources that native receipts may reference.

## Review and recovery

1. Before writing a multi-resource batch the node creates an `install-*` receipt under `artifacts/plugin-transactions/` in the node data directory. Successful verification clears the file. On failure `plugin_install_receipt` identifies it. The first JSON line contains the archive SHA-256 and the write plan. Each `target` is the SHA-256 of the UTF-8 kind (`Package`, `Skill` or `Extension`), one space and the resource name. Subsequent lines use a zero-based plan `index`. Receipts contain no plaintext resource names, paths, settings or native output and confer no authority.
2. Inspect each item in the same node's global resource catalog. `pending` and `compensating` record intent before dispatch. `acknowledged` records only a native reply. `unchanged` means reuse. `removed` and `restored` mean verified compensation. `retained` means compensation was skipped, and `review` requires inspection. Treat missing lines, a truncated tail, `plugin_install_journal_incomplete` or disconnection as an unknown outcome. Do not retry blindly.
3. Check the archive digest, source, version, observed digest and references from other plugins, projects and sessions. Only after ruling out sharing and references, explicitly remove selected entries through global resource management and refresh the catalog. Once all outcomes are known, review the same archive again if installation is still desired. Exact matches will be reused. If ownership or the outcome remains unclear, preserve the resources for the node administrator to review. There is no automatic replay queue.
