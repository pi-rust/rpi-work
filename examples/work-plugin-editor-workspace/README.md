# Scratch editor

[简体中文](README.zh-CN.md) · [Editor SDK](../../crates/foundation/work-plugin-api/sdk/EDITOR-WORKSPACE.md)

Open **Scratch editor** in the center tabs or **Open scratch editor** in the command palette of a desktop project. Type your own text. This protocol 1 sample needs no grants. It reads no files, native editor selections or session data. It sends no content, makes no host action calls and has no storage. **Closing the panel loses all drafts.**

## Try it

1. Type `{"title":"中文","tags":["中文"]}`. Choose **JSON tree** and expand `tags`. The tree uses `JSON.parse` semantics, including the last value for duplicate keys. Display stops at 128 nodes or depth 12. Invalid input stays editable.
2. Choose **+ New** and type `中文` on several lines. Click a minimap bar to select a line, or focus the map and use ↑, ↓, Home and End. **Find selection across tabs** lists literal matches for selections up to 256 UTF-16 units. Pick a row to jump. This does no language analysis.
3. Type a replacement and choose **Review change**. Check the draft number, version, selection and quoted before/after strings. Newlines appear as `\n`. Use **Apply once** or **Cancel**. An empty replacement deletes selected text. A caret inserts text. Direct typing changes the current document immediately. Switching tabs clears the replacement field and review.
4. In the document, use Ctrl/Cmd+Z and Ctrl/Cmd+Shift+Z or the undo and redo buttons. Chinese input stays in the composing control until committed. **Close tab** requires a second click to discard. The language button overrides the desktop language until unload.

## Package and verify

Run from the checkout root with Python 3, Node and the repository's Playwright and Chromium already available. Use `pack.py` to embed the SDK. Import the generated TAR in desktop plugin management on `>=0.1.94, <0.2.0`.

```sh
out=$(mktemp -d "${TMPDIR%/}/editor.XXXXXX")
python3 examples/work-plugin-editor-workspace/pack.py > "$out/editor.tar"
node --test crates/foundation/work-plugin-api/sdk/editor-workspace.test.mjs
node tests/e2e/editor-workspace.cjs
```

The offline test loads the packed HTML through the desktop sandbox bridge, drives Chromium composition and verifies only the ready handshake reaches the simulated host. Native desktop installation and system IME candidate windows require separate verification.
