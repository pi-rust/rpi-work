# Try the offline desktop plugins

[简体中文](plugin-apps.zh-CN.md) · [Desktop guide](desktop-user-guide.md) · [SDK authoring](../../crates/foundation/work-plugin-api/sdk/DEVELOPMENT.md)

Each row links to an independent sample. Use one compatible local installer and desktop, check `engines.work` and review the final archive and permissions before installing. These examples target `>=0.1.94, <0.2.0`. A `0.1.93` installer rejects them. No release is implied. Use synthetic data and a disposable project. A declared slot, a loaded panel and an authorized operation are separate conditions.

| Example | Where to start | Scope and limits |
| --- | --- | --- |
| [Project board](../../examples/work-plugin-board/README.md) | Central tab → Load / refresh → Tasks | Local record read and commit. Review every save. Other windows refresh explicitly. |
| [Automation](../../examples/work-plugin-automation/README.md) | Inspector → Manual → Start | Local file metadata under docs, unsubscribe and notices. A notice requires a separate decision. |
| [Signals](../../examples/work-plugin-signals/README.md) | Inspector → Fill example | Only the local lifecycle listener uses a host action. CI and operational samples use manual status fields. |
| [Message cards](plugin-message-cards.md) | Saved message → Groups | Local viewing, no action grants. Identical manifest data for matching messages. |
| [Agent queue](../../examples/work-plugin-agent-queue/README.md) | Inspector → Queue | In-memory, role-scoped scheduling and manual takeover. No paid inference. |
| [Review team](../../examples/work-plugin-review-team/README.md) | Project menu → Review Team | Ten local rules. No SQL or code execution. |
| [Schedule](../../examples/work-plugin-schedule/README.md) | Editor tab → Schedule | In-memory scheduling, dependency checks and a Gantt chart. No calendar connection. |
| [Brief](../../examples/work-plugin-brief/README.md) | Editor tab → Handoff drafts | Select fields, preview and confirm before manual copying. No sending. |
| [Image notes](../../examples/work-plugin-image-notes/README.md) | Image viewer → Annotate | Separate selection and pixel permissions. Use a synthetic image. Notes are temporary. |
| [Vector Lab](../../examples/work-plugin-vector-lab/README.md) | Editor tab → Vector Lab | Manual vectors and citation budget. No embedding service. |
| [Retrospective](../../examples/work-plugin-retrospective/README.md) | Editor tab → Retrospective | In-memory synthetic sessions and costs. No real history access. |

From the repository root, prepare just the desired archive. Choose a trusted example ID from the table. Use `pack.py` for board, automation, signals, agent-queue, image-notes and review-team, as the script embeds their SDK modules. For schedule, brief, vector-lab and retrospective package `plugin.json` and `panels`. The message card package needs only `plugin.json`.

```sh
out=$(mktemp -d "${TMPDIR%/}/plugin-examples.XXXXXX")
python3 examples/work-plugin-board/pack.py > "$out/board.tar"
COPYFILE_DISABLE=1 tar --format=ustar -cf "$out/schedule.tar" -C examples/work-plugin-schedule plugin.json panels
COPYFILE_DISABLE=1 tar --format=ustar -cf "$out/message-cards.tar" -C examples/work-plugin-message-cards plugin.json
```

To check the packages without installing them, use the [offline studio](../../crates/foundation/work-plugin-api/sdk/STUDIO.md). To try the UI, use the desktop plugin import preview. Disable or remove examples in plugin management after use. Removal can leave local records. Review the [partition cleanup guide](plugin-data.md) before deleting anything. The [Document Lab](document-lab.md) and [Review Lab](plugin-review-lab.md) guides cover the separate text and file-preview examples.

## Applications, collaboration and recovery

Install these examples independently and check each minimum host version. Except for Agent services, run `python3 examples/work-plugin-<directory>/pack.py` from the repository root and redirect stdout to a new `.tar` file. Use compatible versions of the installer and host.

| Directory and guide | Where to start | Scope |
| --- | --- | --- |
| [app-runtime](../../examples/work-plugin-app-runtime/README.md) | Split tabs in the central Cloud atlas and preview a layout code | Manual public handoff keeps pins and versions local |
| [relations](../../examples/work-plugin-relations/README.md) | Commit related tables in the central shelf ledger | Public data with time-limited refresh across windows |
| [snapshot](../../examples/work-plugin-snapshot/README.md) | Read inventory in the center, compare and confirm a restore | The host encrypts the local copy. Active records are plaintext |
| [checkpoints](../../examples/work-plugin-checkpoints/README.md) | Read runs in the inspector, create an integer workflow and step through it | In-process local node only, manual resume after reopening |
| [job-center](../../examples/work-plugin-job-center/README.md) | Open receipts from the inspector or notification center and resume a sum | On-demand worker. Refresh after acceptance to verify completion |
| [live-card](plugin-message-cards.md) | Choose Attach review above a saved message and preview in the bottom panel | One temporary card per gesture without reading the body |
| [agent-services](../../examples/work-plugin-agent-services/README.md) | Install clean, count and desk separately and call one step at a time | Reciprocal grants across three worker packages. No model calls |
| [editor-workspace](../../examples/work-plugin-editor-workspace/README.md) | Edit scratch documents in the center, review a diff and confirm | No disk reads or writes |
| [connector-lab](../../examples/work-plugin-connector-lab/README.md) | Switch sample accounts and services in the inspector and review receipts | All 31 services use offline fixtures |
| [inference](../../examples/work-plugin-inference/README.md) | Choose a model and check the prompt and budget in the inspector | Real requests can incur charges after host confirmation. Use mock tests for offline trials |

Developers can arrange cards and inspect simulated bindings in [Studio](../../crates/foundation/work-plugin-api/sdk/STUDIO.md). Follow the [offline guide](../../crates/foundation/work-plugin-api/sdk/DEVELOPMENT.md) to generate language projects or inventory declared direct dependencies.
