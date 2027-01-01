# Shelf ledger

[简体中文](README.zh-CN.md) · [Collections SDK](../../crates/foundation/work-plugin-api/sdk/COLLECTIONS.md)

A local project inventory in a workspace tab. Use a compatible desktop (`>=0.1.94, <0.2.0`, panel protocol 1). The generated TAR contains the inline SDK and panel. **Use `pack.py`** to build it from the repository root.

```sh
out=$(mktemp -d "${TMPDIR%/}/relations.XXXXXX")
python3 examples/work-plugin-relations/pack.py > "$out/relations.tar"
node --test crates/foundation/work-plugin-api/sdk/collections.test.mjs
node tests/e2e/relations.cjs
```

Import the TAR in desktop plugin management and review the two local grants separately. `desktop.data.get` reads this plugin's project records. `desktop.data.commit` saves versioned changes. There is no worker, file or network access, model call or automatic load. Use only non-sensitive names and quantities.

1. Open **Shelf ledger** in a local project via the command palette. Choose **Load / refresh**. Enter shelf `A`, item `Bolt` and quantity `4`. Choose **Review**. Cancel keeps the inputs. **Confirm save** atomically creates the shelf, item and history entry.
2. Enter `A`, `Bolt` and `7` to replace the quantity after reviewing `4 → 7`. Names are trimmed and matched exactly, including case. `B` and `Bolt` create a distinct item. Filter by shelf, search item names, check the total and expand **Recent commits**. History contains versions and collection names only.
3. In another window with the same archive and project, load the ledger and choose **Watch 5 times · every 2 s**. Editing pauses while up to five full reads run. Save a change in the first window to see the second update. Choose **Stop watching** to end early. Stopping during a read requires another load. Closing the panel drops pending UI updates.
4. A conflict, denial or missing receipt clears the displayed records and inputs. Check access and reload to verify the actual result before editing. A lost reply may conceal a successful save. No write is retried. Revocation takes effect through host checks or panel teardown. This demo provides no cross-device sync or backup.
