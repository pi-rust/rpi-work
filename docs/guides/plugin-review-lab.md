# File previews and offline review

[简体中文](plugin-review-lab.zh-CN.md) · [Plugin](../../examples/work-plugin-review-lab/plugin.json) · [Sanitized example](../../examples/work-plugin-review-lab/panels/client/sample.json) · [Desktop outlets](work-plugin-outlets.md)

## Open files and the review tab

Select a local desktop project and open **Files** on the right. Click two source files, click the first tab to switch back, then click its × to close it. Follow any prompts for unsaved edits. Right-click a tab to pin it, reopen a closed file, or close other tabs, tabs to the right or all tabs. Supported text formats have **Preview** and **Source** modes. These built-in controls work without the plugin.

Review Lab processes manually imported text in local panel memory. Only paste sanitized data. The plugin has no file, clipboard, network, model, storage or account permissions. It never reads the active file, repository or pull request, and never sends comments. GitHub is disconnected. Project tabs can also appear in remote projects. All processing stays on the desktop and the plugin never queries the node.

Build the archive from the repository root. Use a desktop build supporting the slots below and client modules in the range `>=0.1.93, <0.2.0`. Older builds that do not recognize the slots may reject the archive.

```sh
out=$(mktemp -d "${TMPDIR%/}/review-lab.XXXXXX")
COPYFILE_DISABLE=1 tar --format=ustar -cf "$out/example.review-lab-1.1.0.tar" \
  -C examples/work-plugin-review-lab plugin.json panels/component.json panels/client.json \
  panels/review.html panels/client/review.mjs panels/client/sample.json
printf '%s\n' "$out/example.review-lab-1.1.0.tar"
```

Import the TAR under **Settings → Integrations → Resource Catalog → Installed → Plugins**. Check its source, digest, ID `example.review-lab` and version `1.1.0` before enabling it. No host action grants are required. All entries open the same initially empty tab. The three shortcuts use `openPanel` without passing the clicked content.

| Entry | Existing slot |
| --- | --- |
| Files → Review Lab | `workspace.editor.tabs` |
| Loaded text or decoded image → File samples below the path | `file.preview.actions` |
| Local Git or Changes overview with a valid branch name → Graph sample | `git.branch.actions` |
| Changes → Offline PR below the repository summary | `review.summary.sections` |

## Try the six workflows

Click **Fill example**, inspect the JSON and click **Import**. You can also paste your own sanitized sample. Every import attempt clears the previous sample and drafts, even on invalid input. The panel has no persistence. Keep any sanitized text you need before leaving. **Clear all** discards the input, selections, marks and comments.

| Workflow | Steps and expected results |
| --- | --- |
| D15 File preview tabs | Under **Files**, switch between `src/limit.js` and `docs/limit.md`. Each tab previews the new version as plain text. Use the host **Files** tab to return to the built-in file view. |
| D16 File properties | Inspect the path, UTF-8 bytes, lines, Unicode code points, line endings and final newline. The example `docs/limit.md` has 24 bytes and two lines. These properties come from the supplied text. Disk permissions and timestamps are unavailable. |
| D17 Compare files | The default compares the old and new versions. Under **Compare with**, pick another file to compare its new version with the active new version. `−` marks deletions from the baseline, `+` marks additions and `L` marks matching lines. `␊` and `␍␊` distinguish LF from CRLF. |
| D18 Batch operations | Under **Batch**, select all, mark reviewed, deselect all, check one item and mark pending. Check the selected paths, total bytes and reviewed count `2/3`. Batch changes affect only in-memory review marks. |
| D20 Git branch graph | Under **Branches**, inspect four commits and four edges to parents. Ref names appear in brackets. Hover an edge to see both IDs. The graph uses parent links from the sample. |
| D22 PR review | Under **PR review**, select `+2` in `docs/limit.md`, type a comment and click **Save local note**. Select the same line to edit it. Choose **Request changes** and verify the file statuses, decision and line comments in the local draft. You can remove comments. Submission and merging are unavailable. |

## Sample limits and verification

Follow the example and paste up to 96 KiB of UTF-8 JSON. Include `files` with 1 to 24 `{path,before,after}` entries. Each unique relative path is limited to 180 bytes. Backslashes, colons, empty segments, `.` and `..` are rejected. Each version may contain up to 24 KiB and 400 lines. Use an empty string for empty content. Escape newlines as `\n` or `\r\n` in JSON.

Optional `commits` accepts up to 64 entries with `id`, `parents`, `refs` and `subject`. Use unique lowercase hexadecimal IDs of 7 to 64 digits. Put children before parents. Each commit may have up to four distinct parents and four refs. Ref names must be unique across commits. Optional `pr` has `title`, `base` and `head`. The last two must identify distinct commits in the sample. Titles and subjects are limited to 120 bytes each. The panel cannot verify that the supplied file changes belong to those commits. Missing commit or PR data hides the corresponding view. Save up to 64 line notes of 1,000 UTF-16 code units each.

`node tests/e2e/review-lab.cjs` uses offline Chromium, the desktop bridge and a simulated native message handler. Import, comparison, batch marks, parent links, line notes, both languages, narrow layouts, hostile input, old protocol and remount checks passed on macOS Chromium 156.0.8078.4. There were no host calls beyond readiness or page network requests.

Desktop `ui-tests` includes `native_file_tabs_switch_and_close_without_plugins` for native tab clicks and `review_lab_file_and_git_clicks_open_only_the_project_editor` for archive parsing, actual buttons, removal and re-registration. Run `cargo test --locked --manifest-path apps/work-desktop/Cargo.toml --features ui-tests --bin work-desktop project_files::plugin_slots::tests`. These tests use controlled file and Git state. Verify native installation and the OS WebView separately. Built-in file controls described in desktop help are unchanged.

The example reuses existing slots and panel protocol 1 (OCP-01), limits sample size and renders text safely (SEC-01, SEC-02, DAT-01), covers offline interactions and lifecycle boundaries (QA-01, QA-02, QA-04), and documents operation and verification in both languages (GOV-01, GOV-02).

## Preview a merge or rename in 1.1.0

- **Files** shows literal references to other sample paths in the new text, in both directions. Substring matches may include comments and partial names. The panel does not resolve dependencies or read disk files.
- In a comparison, unchanged lines stay in place. Added lines start checked and deleted lines start unchecked. Select lines to keep and choose **Preview merge**. The temporary result follows diff order and preserves the selected line endings. Compare against another file to rebuild the selection. Returning to the view or changing the language also rebuilds it. The original sample, review marks and PR draft do not change.
- In **Batch**, select files, enter `limit` and `quota` and choose **Preview names**. The preview replaces literal occurrences in the final path segment only. It rejects path separators, invalid relative names, file/directory collisions and duplicate targets across the sample using NFC and lowercase keys. Editing the inputs clears the plan. The check cannot know about other files or platform naming constraints. No operation writes to Git or disk.
