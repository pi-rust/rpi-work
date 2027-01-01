# Local node checkpoints

[简体中文](README.zh-CN.md) · [Typed requests](../../crates/components/work-component-api/src/workflow.rs) · [Panel SDK](../../crates/foundation/work-plugin-api/sdk/work.d.mts)

Use a compatible desktop and installer (`>=0.1.94, <0.2.0`) with an in-process project node. There is no remote or local HTTP fallback. The recipe supports public integers only. It has no script, command, file operation, tool, model, automatic trigger or payment. The node keeps plaintext records in its private data directory. Use synthetic values. Never encode sensitive data in a plan or identifier.

```sh
out=$(mktemp -d "${TMPDIR%/}/checkpoints.XXXXXX")
python3 examples/work-plugin-checkpoints/pack.py > "$out/checkpoints.tar"
node tests/e2e/checkpoints.cjs
```

Import the TAR through plugin management. Review the six local project grants. Open **Checkpoints** in the inspector. No request runs on mount.

1. Click **Read / refresh**, then **Fill example**. Check the steps and choose **Save new plan**. Confirm in the native dialog. The node creates a paused record.
2. Select **Single step** to record 12. **Continue** computes 5 and 60 and stops before review. Close and reopen the panel or restart the node. Read the current project again and select the saved run.
3. Confirm only the displayed 60. A confirmation records that value and pauses. Continue once more for 65. Cancel an unfinished run to retain its partial results. Removing a terminal record is permanent. Every change requires a fresh host confirmation. Refresh after an uncertain reply, conflict or denial. Never automatically replay a write.

## Contract

The `desktop.workflow` operations use distinct, `localOnly` grants. The node binds the project, plugin ID and archive digest. Updating to a different archive isolates older records. Removing the plugin leaves data on disk. Review and remove unwanted completed records first.

| Operation | Input and result |
| --- | --- |
| `list` | `{}` returns `{runs}` for this binding. |
| `create` | `{run,version,steps}` returns a receipt. Use a fresh random 32-character lowercase hexadecimal key and a recipe version from 1 to 65535. An identical retained run returns the current receipt. A changed plan under the same key is rejected. |
| `advance` | `{run,instance,revision,single}` executes one step or continues until review or completion. Each step is checkpointed before the next. |
| `confirm` | `{expected:{run,instance,revision},value}` accepts one exact review result, without authorizing any external operation. |
| `cancel` / `remove` | `{run,instance,revision}` cancels a pending run or deletes a terminal record. Removal returns `{removed:true}`. |

Receipts contain `plan`, node-issued `instance`, `revision`, `status` and committed `results`. Each action validates the instance and revision. A recreated run has a new instance. Use 1–16 steps. `value` supplies a signed 32-bit integer. `add`, `multiply` and `greater` refer to earlier zero-based `left` and `right` results. `choose` selects `yes` or `no` according to a nonzero `condition`. `review` copies `source` only after approval. Both branches are validated. Forward references, unknown operations and overflow fail closed.

A binding holds at most 12 runs. The node file holds up to 256 records or 1 MiB, whichever comes first. List access never creates the file. Work only advances during an admitted operation. This protocol is independent of the panel-only workflow runner, scheduler and legacy job grants. The offline browser test simulates the host. Rust tests cover the real local node, grant checks, restart, stale decisions and invalid data.
