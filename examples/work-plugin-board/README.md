# Project board in the central workspace

[简体中文](README.zh-CN.md) · [Workspace SDK](../../crates/foundation/work-plugin-api/sdk/workspace.d.mts) · [Panel scopes](../../crates/foundation/work-plugin-api/sdk/CLIENT.md)

The example uses a project tab and the command palette. It needs a compatible local installer and desktop (`>=0.1.94, <0.2.0`). It has no background process, network access, file access or model calls. The app stays inside the panel. Focus mode hides its tab strip and counters, leaving the desktop layout unchanged.

```sh
out=$(mktemp -d "${TMPDIR%/}/board.XXXXXX")
python3 examples/work-plugin-board/pack.py > "$out/board.tar"
node --test crates/foundation/work-plugin-api/sdk/workspace.test.mjs
node tests/e2e/board.cjs
```

Import the TAR in desktop plugin management. Review local record reads (`desktop.data.get`) and commits (`desktop.data.commit`) separately. Use only non-sensitive titles. Open **Project board** in a local project and choose **Load / refresh**. No data is requested on mount.

1. Open **Tasks**, enter a title, choose a stage, preview the change and confirm once. Cancel returns to editing. Finish or cancel the preview before switching pages. Leaving an editor or refreshing discards unsubmitted input.
2. Filter tasks and switch between columns and list. Select a task to edit it or use **＋** for another tab. Back and forward restore the filter and layout within that tab. Closing the workspace discards navigation state.
3. Confirm a stage change. The counters, list and detail page share one local snapshot. Another window needs an explicit refresh. A conflict, denial or missing receipt clears the projection. Reload and verify the record before making another change. A lost reply may conceal a successful commit.

## Reuse the SDK

Embed [workspace.mjs](../../crates/foundation/work-plugin-api/sdk/workspace.mjs) with the protocol 1 client as in [pack.py](pack.py). The helpers add no host calls or grants to existing plugins. See [panel.mjs](panel.mjs) for the two prebound actions.

- `createWorkspace(scope, routes, start)` accepts up to 32 internal paths, with an optional final `/:id`. Literal paths win. `move` supports `open`, `select`, `close`, `visit`, `back` and `forward`. Each of eight tabs holds up to 32 history entries. Synchronous setup receives a child scope and can return a disposer. `save` stores up to 16 scalar fields on that history entry. Navigation closes the old scope. Setup failure closes this app. Check the page signal again after asynchronous work.
- `createCollection(scope, {key, schema, read, write})` requires explicit adapters. All columns are required. Rows have unique `id` strings and up to 15 other string, boolean or safe integer fields. A collection is one non-secret partition key with at most 128 rows and 8192 UTF-8 bytes of JSON. `query` filters by equality and literal substring, sorts a column and returns a page and total. No persistent search index is created.
- `bind(owner, listener)` delivers the snapshot immediately and after reload or commit, with `undefined` for unavailable data. Disposing the owner releases the listener. `commit(snapshot, rows)` compares snapshot identity and sends a single versioned replacement for the reviewed collection. Hold navigation during a pending operation. The host validates the local grant, binding, payload and partition version. No polling, automatic retry, inter-plugin sharing or cross-device synchronization occurs.
