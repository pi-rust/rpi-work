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

The host displays the plugin ID. Default card data is static and literal, including `{{text}}`. No message body is read by the card, and clicks stay in GPUI. A card cannot submit a form, run a worker, update the draft, send a message or approve a tool. Use the host's normal approval dialog for permission requests. Generic `desktop.setUiItems` and `desktop.patchUiItems` cannot override this slot.

Existing `text` templates keep their source projection and optional `openPanel` action. Tool renderers are unchanged. Older hosts reject a component on this slot. Keep the appropriate minimum version in `engines.work` when distributing a card.

## Temporary updates for one message

The [live review sample](../../examples/work-plugin-live-card/plugin.json) requires a compatible local host in `>=0.1.94, <0.2.0`. Run `python3 examples/work-plugin-live-card/pack.py > live-card.tar` at the repository root. Import the archive and review the separate `desktop.takeUiAction` and `desktop.publishMessageCard` grants. Expand **Review** beside a saved message. Choose **Attach review** above that message and **Use selected message** in the bottom panel. Enter public task labels, preview the JSON and choose **Update card**. Restore an earlier draft in the panel and preview again before publishing. The checklist stays in memory and never writes to the conversation or a file.

Declare `localOnly: true` for both actions. Use `runAction` from `conversation.message.header` or `conversation.message.footer` to open a session panel in the same plugin. Claim the action once. Only a stable user message or a completed assistant reply can yield a `cardReference`. The claim carries a role and row identifier without the body. A first update can use the following payload.

```json
{"reference":"<cardReference>","id":"input","expectedRevision":0,"component":{"kind":"table","columns":["Task","State"],"rows":[["Check docs","Done"]]}}
```

The ID must match the plugin's declared `table`, `list`, `tree`, `chart` or `timeline` for this role. Keep the declared kind. The first success binds the card ID. Use the returned `revision` for each subsequent request. The host permits up to 16 updates within 30 seconds of the original click. Collapsing a card only hides it. Hiding the panel, changing the message list revision, switching sessions or connections, replacing the plugin, revoking access or reaching expiry restores the manifest data. Select the message again after an error or an uncertain reply. Existing plugins need no additional grants. Older hosts reject the unknown operation.
