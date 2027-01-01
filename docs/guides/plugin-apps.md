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
