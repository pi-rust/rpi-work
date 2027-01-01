# Native message cards

[简体中文](plugin-message-cards.zh-CN.md) · [Example manifest](../../examples/work-plugin-message-cards/plugin.json) · [Plugin packaging](work-plugin-spec.md)

The example adds a release checklist to saved user messages and a results table and trend chart to saved assistant replies. Its data comes from the manifest. Each matching message shows the same sample data.

## Try it offline

Use a desktop and installer with message card support. The example targets `>=0.1.94, <0.2.0`. From the repository root, build the archive with just its manifest.

```sh
COPYFILE_DISABLE=1 tar --format=ustar -cf example.message-cards-1.0.1.tar \
  -C examples/work-plugin-message-cards plugin.json
```

1. Import the archive in desktop plugin management and enable it. Open an existing session with saved user and assistant messages. No new model request is needed.
2. Open **Tasks** beside a user message and click **Review** to fold its children. Select **Groups**, open Desktop and page forward to History. Return to **Groups** and click the column name to regroup. On an assistant reply, open **Checks** and click a column heading three times to cycle through ascending text order, descending text order and original order.
3. Open **Trend** to replace the table. Click the selected header again to close it. Only one card opens at a time. Closing a card discards local control state. Switching sessions, disabling the plugin or replacing its archive invalidates the selection.

## Declare a card

Use schema 2 and `conversation.message.renderer`. Set `scope` to `session` and `tool` to `user` or `assistant`. Supply one `component` and omit `text`, `action` and `metric`. For example, this contribution provides two local comparison tabs.

```json
{"type":"ui","id":"compare","title":"Compare","slot":"conversation.message.renderer","scope":"session","tool":"assistant","component":{"kind":"tabs","items":[{"label":"Baseline","body":"18 checks passed"},{"label":"Candidate","body":"20 checks passed"}]}}
```

| Component | Limits |
| --- | --- |
| `pivotTable` | [Native pivot](plugin-tables.md) counts groups by column and pages through the filtered rows. |
| `table` | 1–5 columns and 1–24 rows of equal width. Cells are plain strings. |
| `list`, `tree`, `timeline` | 1–24 entries. Trees start at depth 0, descend one level at a time and stop at depth 4. |
| `chart` | 1–96 finite values for `bar` or 2–96 for `line`, with absolute value at most 10¹². |
| `tabs`, `segmented` | 2–8 distinct labels. Each page is plain text. |

Labels and cells allow 160 UTF-8 bytes. Page and timeline bodies allow 512 bytes. The host mounts controls inside the visible scroll clip for saved rows with stable keys in the active transcript. Pending prompts, streaming text and separate history previews are excluded. Offscreen controls can be recycled. Avoid relying on a sort or fold to persist.

## Trust and compatibility

The host displays the plugin ID. Card data is static and literal, including `{{text}}`. No message body is read by the card, and clicks stay in GPUI. A card cannot submit a form, run a worker, update the draft, send a message or approve a tool. Use the host's normal approval dialog for permission requests. Live item replacement is unavailable on this slot.

Existing `text` templates keep their source projection and optional `openPanel` action. Tool renderers are unchanged. Older hosts reject a component on this slot. Keep the appropriate minimum version in `engines.work` when distributing a card.
