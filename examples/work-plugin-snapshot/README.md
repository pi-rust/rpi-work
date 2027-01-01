# Inventory backup

[简体中文](README.zh-CN.md) · [Collections SDK](../../crates/foundation/work-plugin-api/sdk/COLLECTIONS.md) · [Vault](../../docs/guides/plugin-data.md)

Use a compatible local desktop in `>=0.1.94, <0.2.0` with the system credential store. The two sample inventory tables contain public data only. **Active records are plaintext.** Encryption covers the copy saved through the host vault. Keep sensitive data out.

1. Run `python3 examples/work-plugin-snapshot/pack.py > snapshot.tar` at the repository root. Import and review the local `desktop.data.get`, `desktop.data.commit`, `desktop.vault.get` and `desktop.vault.set` grants separately.
2. Open Inventory backup in a local project. Read inventory, enter units, preview and confirm replacement of both tables. Read again to verify.
3. Select **Review encrypted copy**. Confirm reading this plugin's dedicated vault document in the host. Compare the previous copy, version and current data. Confirm replacement and approve the separate host write. Cancelling the review makes no changes.
4. Change the quantity and read again. Choose **Review restore**. Approve decryption and compare the old and proposed records. Confirmation replaces both collections atomically at the current database version and appends a history entry. Restoration uses the reviewed copy even if another window writes a later backup. Read again to verify.

The vault keeps one document per device, project, plugin and archive. Removal, an upgrade, loss of a system key or loss of the local database may make the old copy inaccessible. On conflict, denial or uncertain outcome, read again. The panel never retries automatically. It provides no cloud storage, cross-device decryption or key export.
