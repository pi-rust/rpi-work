# Offline previews in Document Lab

[简体中文](document-lab.zh-CN.md) · [Plugin](../../examples/work-plugin-document-lab/plugin.json) · [Panel](../../examples/work-plugin-document-lab/panels/documents.html) · [Permission](../../examples/work-plugin-document-lab/panels/component.json)

## Open the panel

Use a local desktop with interactive panels and the editor contributions enabled, targeting `>=0.1.94, <0.2.0` and panel protocol 1. Import the example TAR under **Settings → Integrations → Resource Catalog → Installed → Plugins → Import plugin TAR**. Check `example.document-lab`, version `1.2.0` and the archive digest before trusting and enabling it.

- Open **Document Lab** in the project bottom panel or choose **Custom Preview → Preview pasted text** in the editor. This `editor.preview.providers` action uses `openPanel`. It supplies no contents. Enter an optional file name and type or paste the source. Manual input needs no selection grant.
- To use a selection, grant only the local `desktop.takeUiAction` permission. Select text in the source editor, choose **Preview selection**, then **Import selection** in the empty panel. This consumes the `editor.selection.actions` click once. Selected text can include unsaved edits. The panel checks the action, relative path and UTF-8 byte range, then fills the source and keeps just the base name as a format hint.
- Check the format and click **Preview / edit**. Changing the input clears the old preview. Use **Clear** to remove the input. Copy any work you need before leaving the panel.

The panel makes no automatic requests. The only host call is `take` with `{}` on the explicit import click. Native permission and binding checks still apply. A missing, refused or invalid invocation leaves the input empty. Editing, clearing, leaving the panel or waiting ten seconds cancels a pending import. Start from a fresh editor click to try again. The panel requests no files, clipboard, storage, network or execution permissions.

## Choose a format

**By extension** uses a file name of up to 255 UTF-8 bytes. A manual format overrides it. Source input is limited to 64 KiB of UTF-8 and selections to 16 KiB.

| Extension | Preview |
| --- | --- |
| `.json` | Check syntax and indent the preview, preserving key order, duplicate keys, numeric literals and escapes. Up to 32 levels and 128 KiB of formatted text. |
| `.md`, `.markdown`, `.mdown` | Headings, simple lists, quotes, bold, inline code and fenced code blocks. HTML, links and images stay literal. Fences marked `mermaid` use the flowchart rules below. Up to 1,024 lines, 1,024 inline spans and four charts. |
| `.mmd`, `.mermaid` | Offline SVG flowchart with arrows and text labels. |
| `.hex`, `.bin` | Enter hex pairs such as `41 00 FF`. The `.bin` hint expects encoded text. |
| `.b64`, `.base64` | Enter canonical Base64 such as `QQD/`, with padding where needed. Both byte views ignore ASCII spaces, tabs and line breaks. They show up to 16 KiB decoded, 16 bytes per row, with offsets, hex and printable ASCII. |
| `.ipynb` | Edit notebook cell sources. |
| Other or missing | Plain text, including HTML. |

Markdown and JSON start in manual mode. Enable **Live preview** to update the right pane 200 ms after typing stops. Updates pause during input composition. On narrow screens the preview sits below the input. Toggle it again to stop, clear the panel or switch to an unsupported format. Previewing uses the panel text only and leaves the caret, editor document and disk untouched.

Try this Mermaid subset with one edge per line.

```text
flowchart TD
A[Draft] --> B[Review]
B --> C[Done]
B --> A
```

Start with `flowchart` or `graph` and `TD`, `TB` or `LR`. IDs start with an ASCII letter and contain up to 16 ASCII letters, digits or underscores. Optional square-bracket labels allow up to 20 letters, numbers, spaces, underscores or hyphens. Use up to 24 nodes and 32 distinct arrows. Self-loops, directives, scripts, links and external addresses are unsupported. No external renderer runs.

## Edit and export a notebook

Choose **Notebook JSON** and leave the input empty for a new notebook, or paste a v4 object such as the following.

```json
{"nbformat":4,"nbformat_minor":4,"metadata":{},"cells":[{"cell_type":"markdown","metadata":{},"source":["# Draft"]}]}
```

Click **Preview / edit**. Add, edit, reorder or delete up to 64 Markdown, code and raw cells. A source may be a string or a list of strings. Code stays inert. **Export JSON** produces a source-only v4.4 document, with empty metadata, no attachments, empty code outputs and null execution counts. The normalized JSON must fit in 64 KiB. **Export text** joins sources with a blank line. Select and copy the result manually. **Discard edits** returns to the original input. No file is saved.

## Offline verification

With the repository's Playwright and Chromium available, run `node tests/e2e/document-lab.cjs` from the root. The test uses the production desktop bridge and a simulated native message handler. It checks both languages, narrow and wide layouts, hostile and oversized inputs, notebook editing, selection validation, denial, timeout, disconnection, old replies across remounts and zero page requests. This does not verify native installation or the OS webview.

## Style a Markdown cell in 1.2.0

Choose **Notebook JSON**, leave the source empty, click **Preview / edit** and add a Markdown cell. Select a word and choose **Bold** or **Inline code**. To create a heading or quote, start the selection at the beginning of the line. Review the proposed source and formatted result before choosing **Apply to cell**. Changing the selection or starting input composition invalidates the preview. Each cell keeps one style change for undo and redo until you type, change cell type or rebuild the cell list. Only the in-memory notebook changes. The text area uses LF for edited lines. The original input and disk are untouched. No HTML is interpreted.
