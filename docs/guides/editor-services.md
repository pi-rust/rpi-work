# Editor suggestions from a local project panel

[简体中文](editor-services.zh-CN.md) · [Example](../../examples/work-plugin-editor-services/plugin.json) · [Panel source](../../examples/work-plugin-editor-services/panels/editor.html) · [SDK types](../../crates/foundation/work-plugin-api/sdk/work.d.mts)

## Try the example

Use Node 22.13+ and the [offline SDK prerequisites](../../crates/foundation/work-plugin-api/sdk/DEVELOPMENT.md). From the repository root, build a TAR for a desktop with editor services. The example targets `>=0.1.94, <0.2.0`. The `--host` flag checks the target version. Your installed desktop still needs the capability.

```sh
sdk=crates/foundation/work-plugin-api/sdk
out=$(mktemp -d "${TMPDIR%/}/work-editor.XXXXXX")
node --test "$sdk/editor.test.mjs"
node "$sdk/dev.mjs" pack examples/work-plugin-editor-services --host 0.1.94 --out "$out/editor.tar"
node "$sdk/dev.mjs" check "$out/editor.tar" --host 0.1.94
printf '%s\n' "$out/editor.tar"
```

1. Open **Settings → Integrations → Resource Catalog → Installed → Plugins → Import plugin TAR**. Verify `example.editor-services`, version `1.0.0` and the digest, then choose **Trust and Install**. Enable the plugin and grant `desktop.takeUiAction` and `desktop.offerEditorServices` separately. Both actions are local only.
2. In a local project's source editor, select `fn demo() { demo(); }` and choose **Analyze selection**. In the bottom panel, choose **Inspect selection** to see the declaration, another occurrence and a plain-text preview. Opening the panel directly has no selection to consume.
3. Invoke the action again for each experiment. Enter `sample` and choose **Suggest rename** to review both matches. For **Trim line ends** and **Fix first trailing space run**, include spaces before a newline in the selection. For **Complete last word**, select `example ex` and compare word replacement with suffix insertion. Applying a suggestion requires host review and confirmation. Save the buffer separately.

The example scans selected words, recognizes `fn`, `def` and `function` declarations, and uses file extensions as hints. It does not index the workspace. Rename can include matches in comments or strings. Review the proposed changes. The panel makes no project file, storage or network calls.

## Preview a completion in the source

At the end of a line, select `example ex` from left to right without the newline. Choose **Analyze selection**, then **Complete last word**. Click **Show inline** on either candidate. The editor area switches to a temporary read-only view of the whole buffer. The host shows `ample` in gray after `ex`. Scroll vertically through the numbered lines or horizontally within a long line. Only visible rows are drawn. The panel receives no additional source.

**Back to editor** restores the same editor, focus and selection. **Review…** returns to the editor and opens the host diff. Check each page and choose **Apply to Buffers** to edit, or **Cancel** to leave the text unchanged. Typing and Tab never accept the preview. Use the usual undo, redo and save commands after applying.

Preview is off by default for every new offer. It requires a single `completion` or `inlineCompletion` edit in the active writable buffer ending at the cursor at the end of a line. The edit must preserve the exact original prefix and add a visible single-line suffix without control characters. Other edits stay in the suggestion list. Moving away and reselecting the same text invalidates the old request. Ask for a new suggestion.

## Try Local LSP

Select text with trailing whitespace, choose **Analyze selection** again and click **Local LSP**. Review the diagnostics and formatting proposal. Select just `def` in Python, `fn` in Rust or `function` in JavaScript to expand a function template. Python `Path` and `Counter` and Rust `HashMap` and `HashSet` can trigger import suggestions. Imports are inserted at the start of the selection. Select from the first line and check file headers, duplicate imports and name collisions before accepting. Matching is lexical and can include comments or strings.

For single-line diagnostics, choose **Mark issues** to underline the affected source. Choose **Hide marks** or dismiss the suggestions to remove them. Multiline, empty and overlapping alternatives remain in the list. Marking leaves the buffer unchanged.

The panel uses a private `MessageChannel` to connect to a bundled LSP 3.17 server. Each click creates one `untitled:selection` document containing just the selected text and its language ID. The client converts UTF-16 positions to absolute UTF-8 byte offsets. It supports `textDocument/diagnostic`, `textDocument/formatting` and `textDocument/codeAction` quick fixes limited to text edits in that document. Each session initializes with `initialize` and `initialized`, opens and closes the document, then sends `shutdown` and `exit`. Waiting stops after five seconds or on leaving the panel. Commands, other documents, out-of-range positions, split surrogate pairs and mismatched response IDs invalidate the offer. The example starts no external process and needs no network permission. Older panels keep using the existing offer protocol.

## Panel contract

Declare a project `workspace.bottom.panels` contribution and a project `editor.selection.actions` button with `runAction` targeting that panel. Declare `take` and `offer` with `localOnly: true` in [component.json](../../examples/work-plugin-editor-services/panels/component.json). The SDK delivers the client in `work-ready`. Call `await ctx.call('take', {})` once per invocation. Only the selection action includes `context.text`, `context.start` and `context.end` for the selected source. Other editor clicks do not disclose document contents. An eligible click can include `editorReference` at the top level of `UiActionInvocation`.

```js
// After checking the invocation and the user's choice in the panel.
const {editorReference: reference, context} = invocation
if (reference && context.kind === 'editorSelection') {
  const range = {start: context.start, end: context.end}
  const items = [{kind: 'hover', title: 'Selected bytes', range,
    detail: String(range.end - range.start)}]
  const {offered} = await ctx.call('offer', {reference, items})
}
```

`offered` counts suggestions accepted for presentation. Navigation and edits require a further host interaction. Keep the reference in memory for one batch only. It belongs to the current document, selection, plugin, panel, grants and connection. Expiry, cursor or selection changes, edits, disconnects, revocation and reinstallation invalidate old state. Remote connections are unsupported. If `take` returns `null`, the reference is missing on an older host or delivery is uncertain, check the editor and grants before starting from a fresh click. Never replay a request automatically.

## Data and limits

The parser accepts 1–32 distinct items in a JSON object up to 64 KiB. The example limits each call to 16 KiB of UTF-8 JSON for the desktop panel bridge. Select a smaller fragment if needed. Every item has a `kind` and a nonblank `title` of up to 120 UTF-8 bytes. Optional `detail` allows 2,048 bytes. Each `text` and `expected` allows 32 KiB. Use plain text without bidi controls or control characters except tabs and line endings in multiline fields. Unknown fields, scripts as actions, commands and external navigation targets are rejected.

| Kinds | Data |
| --- | --- |
| `formatting`, `completion`, `inlineCompletion`, `quickFix`, `rename` | Nonempty `edits` array. Only `rename` can span multiple open source buffers in the same local project. |
| `hover`, `diagnostic`, `semanticToken`, `inlayHint`, `codeLens`, `fold` | Current document `range`. The title labels hints and lenses. Diagnostic styles are `error`, `warning`, `info`. Semantic styles are `keyword`, `string`, `comment`, `number`, `type`, `function`. |
| `definition`, `references`, `documentSymbol`, `workspaceSymbol`, `documentLink` | Target `range` and optional project-relative `path`. Use a separate item for each destination. |
| `diff`, `virtualDocument` | Plain `text`. Prefix changed lines with `-` and `+` in a diff. |
| `fileIcon` | Project-relative `path` and `style` from `file`, `code`, `book`, `test`, `image`, `config`. |
| `language` | `language` from `rust`, `python`, `javascript`, `typescript`, `json`, `markdown`, `text`. Optional `style` from `spaces2`, `spaces4`, `tabs`. |

Use `{start, end}` with unsigned 32-bit UTF-8 byte offsets into the original document, start inclusive and end exclusive. For a JS match at `index`, add `new TextEncoder().encode(context.text.slice(0, index)).length` to `context.start`. An edit contains `{range, expected, text}` and an optional `path`. Omit the path for the current document. Paths use `/` with no absolute prefix, empty components or traversal. The host checks byte boundaries and exact original text. Insertions use equal endpoints and empty `expected`. Within a candidate, edits on the same file cannot overlap or share a start position.

### Display and review

Semantic colors, folding, hover text and hints appear in read-only source excerpts above the input. Choose Use in tab for the current language or icon and Reset file icon and language to undo it. Indentation styles are hints and leave native indentation unchanged. Choose a definition or reference to navigate. Unopened files use the regular file-opening flow. Batch rename applies only to editable buffers already open in the same project after checking each revision and original text. Undo separately per file. Nothing is saved automatically. Normal save checks the disk revision.
