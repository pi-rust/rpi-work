# Symbol Lab for selected Python code

[简体中文](symbol-lab.zh-CN.md) · [Manifest](../../examples/work-plugin-symbol-lab/plugin.json) · [Panel](../../examples/work-plugin-symbol-lab/panels/symbols.html) · [Editor review](editor-services.md)

Symbol Lab is an optional local project panel for desktop `>=0.1.94, <0.2.0`. Install the reviewed `example.symbol-lab` archive, enable it and grant the three local actions in [component.json](../../examples/work-plugin-symbol-lab/panels/component.json). `desktop.observeWorkspace` checks the connected local node and project and watches for changes. `desktop.takeUiAction` receives one explicit editor selection. `desktop.offerEditorServices` offers one navigation or rename for host review. The panel waits for **Receive selection** before requesting anything. It has no file, storage, network or process permissions.

## Trace a call across two open files

In a local test project, open `library.py` and `client.py` as editable source tabs. Use this fragment in `library.py`.

```python
class Base:
    pass

def compute():
    return 1
```

Use this fragment in `client.py`.

```python
class Child(Base):
    pass

def run():
    compute()
    compute()
```

1. Select the complete lines in `library.py` and click **Inspect Python selection**. In the bottom panel choose **Receive selection**, verify the path and half-open UTF-8 byte interval, then **Confirm and index**. Opening the panel directly supplies no selection.
2. Expand **Combine files** and click **Select current index for copying**. Use the system copy shortcut yourself. Every editor `runAction` replaces the panel document, including its memory and panel-scoped storage. This explicit transfer lets you keep earlier records without persistent plugin storage.
3. Repeat step 1 in `client.py`. Paste your own previous index into **Previous index**, click **Check files**, verify the earlier paths and ranges, then **Confirm merge**. Copy the combined index before adding a third selection. Only the newly confirmed selection is analyzed. It replaces all previous rows for its path. Remove an earlier file individually or clear the panel to discard everything.
4. Inspect the edge list for `run → compute` and `Child → Base`. Click a name or enter an exact name to list matching locations. Multiple matching declarations stay separate. Verify the path and interval on the desired row before choosing **Suggest jump**. Continue in the editor. With a closed target the desktop may only open the file.
5. For a rename, start with a fresh editor action and repeat the merge. Check two or more specific occurrences of the same name, enter a different identifier and choose **Suggest rename**. One `rename` item contains only those positions, their paths, original names and replacements. Keep all targets open. Review each page in the editor and explicitly confirm applying to buffers. Save separately.

The desktop allows one offer per gesture and expires it 30 seconds after the editor action. Cursor, selection, version, connection, grant or installation changes can invalidate it earlier. The host checks the current gesture, original text, target scope and review revisions. A delivery receipt only confirms submission. On rejection or uncertain delivery, check the editor before starting over. There is no retry. Old hosts without a local workspace identity or editor reference cannot submit.

## Limits and privacy

- Use complete `.py` lines with space indentation, ordinary `def` and `class` headers on one line ending in `:`, simple named bases and direct calls like `compute()`. The lexer skips comments and ordinary single-line quoted strings. Triple quotes and incomplete strings are rejected. Decorators, multiline expressions, prefixed strings, qualified calls, imports, aliases and shadowing are outside the supported analysis. Results are lexical candidates. Code outside the selection is unknown.
- Each file has one selection up to 16 KiB, 128 name occurrences and a project-relative path up to 256 UTF-8 bytes. Names use up to 64 UTF-16 units and must be NFKC-stable identifiers outside Python's keyword list. The index allows eight paths and 64 KiB of serialized data. The earliest record expires after ten minutes from its creation and clears the panel. A rename allows 2–24 positions and a 16 KiB request.
- The transfer includes node and project IDs, paths, timestamps, identifiers, relationships and offsets. It omits source bodies, editor references, checkbox choices and replacement text. Copy only if local clipboard history and synchronization are acceptable. Clear clipboard copies yourself. Clearing the panel cannot remove them. The panel never accesses the clipboard automatically.
- Pasted data is **unverified**. Matching IDs, age, size, shape, paths and byte intervals are checked, but an edited index can misrepresent a location. Earlier buffer versions are unavailable. Refresh changed files before use. Navigation can land on an unrelated token and a matching original word can belong to another symbol. Always review the actual targets.

## Offline verification

With the repository's existing Playwright and Chromium installed, run `node tests/e2e/symbol-lab.cjs` from the repository root. The test loads the production desktop bridge and panel in offline Chromium with simulated native replies. It covers manual transfer between fresh mounts, ambiguity, UTF-8 ranges, explicit edits, malformed data, expiry, project changes, denied actions and late replies. Native installation, clipboard shortcuts, grant enforcement, version checks and applying edits require separate desktop verification.
