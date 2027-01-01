# In-memory editor workspace

[简体中文](EDITOR-WORKSPACE.zh-CN.md) · [Types](editor-workspace.d.mts) · [Scratch editor](../../../../examples/work-plugin-editor-workspace/README.md) · [Panel scopes](CLIENT.md)

`createEditorWorkspace` is an optional synchronous document model for a protocol 1 panel. It uses `createWorkspace` for tabs and a child `PanelScope` for cleanup. Bundle `work.mjs`, `workspace.mjs` and `editor-workspace.mjs` with your UI using the [example packer](../../../../examples/work-plugin-editor-workspace/pack.py). This adds no host method, editor hook or permission. Each instance starts with one empty document. No documents, history or proposals leave the instance through the SDK.

## Bind a view

```js
import {createEditorWorkspace} from './editor-workspace.mjs';

// In work-ready, pass the current panel scope. Keep the view object for each operation.
const editor = createEditorWorkspace(scope);
let view = editor.snapshot();
view = editor.edit(view, 'a🌱b', 1, 3); // committed textarea input
const proposal = editor.review(view, '树');
// Render proposal.before and proposal.after with textContent.
// In a separate trusted click, recheck the controls and use both original objects.
view = editor.confirm(view, proposal); // a树b, version 2
view = editor.undo(view);              // a🌱b, version 3
```

- `snapshot()` returns a frozen view. Keep the exact object. Every change to text, selection or active tab replaces it. `open(view)` creates a blank tab. `activate(view,id)` uses an ID from `view.tabs`. `close(view)` discards the active tab and history, so ask the user first. The last tab stays open. IDs are local to one instance.
- `select(view,start,end)` uses zero-based, half-open UTF-16 offsets into the textarea value with LF line endings. Offsets cannot split a surrogate pair. `edit(view,text,start,end)` takes the full committed value and **resulting** selection. A text change increments the document version, adds one undo step and clears redo. Undo and redo restore text and selection at a new version. A selection change alone leaves the version intact.
- `review(view,after)` previews exactly one insertion at a caret, deletion with an empty replacement, or replacement. It supersedes the current proposal. `cancel(view)` clears it. `confirm(view,proposal)` requires the same live view and the original pending object. A copy, another instance, a tab round trip, a selection change or a replay fails. The model cannot authenticate clicks. The panel must show the actual draft, check `isTrusted`, recheck the DOM text, offsets and replacement and invalidate the proposal on input or composition start. Commit a composition once at its end. Do not reset the composing control while candidates are active.
- `references(view)` returns case-sensitive literal matches across all tabs, including overlaps, with one-based lines and UTF-16 ranges. Keep results only for their originating view. Use `activate` followed by `select` to jump. The sample builds its minimap and bounded JSON tree locally from the view.
- `dispose()` or parent teardown releases internal references and rejects subsequent operations. Clear any retained snapshots, controls and rendered results in panel cleanup. Closing a tab or unloading the panel discards its data. No durable recovery is provided.

## Bounds and failures

`editorLimits` currently allows 8 tabs, 16,384 UTF-16 units per document or replacement, 32 history steps per document, 1–256 units for a search and 128 matches. Check `truncated`. Text accepts tabs and LF and rejects other C0/C1 controls, DEL, unpaired surrogates and directional embedding, override and isolate controls.

Synchronous errors use stable codes. `stale` and `closed` reject expired operations. `unknown`, `lastTab`, `limit` and `boundary` cover tab, capacity and history limits. `text`, `range`, `unchanged` and `needle` report invalid input. Localize feedback, refresh from the live view and require a fresh review after any invalidation. The SDK never retries a change.
