# Session Lab

[简体中文](plugin-session-lab.zh-CN.md) · [Plugin source](../../examples/work-plugin-session-lab/)

`example.session-lab` adds three independent desktop inspector panels. Remove credentials, private messages and internal paths before pasting. Redaction is manual. Each panel processes only the data you enter and holds it in memory. Copy anything you need before switching panels or closing. Choose **Clear all** to discard the current panel's data.

## Install

Build the archive from the repository root using the Python 3 standard library.

```sh
lab=$(mktemp -d "${TMPDIR%/}/session-lab.XXXXXX")
python3 examples/work-plugin-session-lab/pack.py > "$lab/session-lab.tar"
```

Use WorkrPi Desktop `>=0.1.94, <0.2.0` with protocol 1 and client module support. Import the TAR under **Settings → Integrations → Resource catalog → Installed → Plugins**. Verify the plugin ID and version `1.0.0`. No panel grants, session extension or model tool registration are needed. Panels follow the host theme and locale and offer a Chinese/English switch.

## Compare session summaries (D10)

Open **Compare** from a saved session row, a loaded local read-only preview in the current project, or the inspector. These actions only open the panel. Paste two redacted summaries into A and B and choose **Compare**. Try two lines with “Plan” and “Pending” in A and “Plan” and “Verified” in B. Expect one unchanged, one removed and one added line.

Each input accepts up to 300 lines and 16,000 UTF-16 code units. Exact line matching preserves spaces, duplicates and trailing blank lines. Unchanged lines show A/B line numbers, removed lines show A positions and added lines show B positions. Choose **Changes only** to hide unchanged lines. Compare again after editing or swapping inputs.

## Model parameter presets (D27)

Open **Presets** from the model parameters section or inspector. Select an example, choose **Load into editor**, change the name and values, then choose **Save new draft**. Keep up to 16 uniquely named drafts. Names start with a letter or digit and fit in 48 UTF-16 code units. Temperature accepts 0–2, Top P accepts 0–1 and the output token limit accepts integers from 1 to 1,000,000. Check your provider and model for their actual limits.

Choose **Generate JSON** and manually copy the selected text. To reuse it, paste a previously exported preset and choose **Import into editor**. Imports accept a single preset of up to 2,048 UTF-16 code units. Invalid values and extra fields leave the editor unchanged.

```json
{"version":1,"name":"Review 1","temperature":0.2,"topP":1,"maxOutputTokens":2048}
```

This format belongs to the plugin. Importing, saving and exporting leave host model settings and composer drafts unchanged. The panel never runs inference or accesses the clipboard automatically.

## Review test reports (D38)

Open **JUnit** from the project test explorer, the test result actions on a completed or failed call, or the inspector. Paste redacted JUnit XML and choose **Summarize**. Filter failures and errors by suite, case, location or displayed details. File and line references are plain text. The panel never runs tests, executes commands or opens files.

```xml
<testsuite name="parser" tests="2" failures="1">
  <testcase name="empty"/>
  <testcase name="quoted" file="src/parser.rs" line="17">
    <failure message="Expected a closing quote"/>
  </testcase>
</testsuite>
```

The supported subset includes `testsuite` or `testsuites` roots, nested suites and named `testcase` elements. Cases are counted by `failure`, `error` and `skipped` children. Standard cases without outcome children count as passed. Status-only failures, conflicting outcomes, inconsistent counts, DTDs and extra processing instructions are rejected. The panel omits `system-out` and `system-err`. Limits are 262,144 UTF-16 code units, 1,000 cases and 12 levels including the root. Suite paths and failure filenames each fit in 512 code units. Only the first 4,000 code units per failure detail are shown and searched.

## Offline verification

With the repository's Playwright and Chromium already installed, run the first command. The second also checks an existing compatible CLI supplied by absolute path.

```sh
node tests/e2e/session-lab.cjs
node tests/e2e/session-lab.cjs /path/to/rpi-work
```

Verification covered all five same-scope `openPanel` mappings in the manifest, zero grants, hostile input, teardown and late events (OCP-01, SEC-01/02, DAT-01, QA-01/02/04, GOV-01/02). Offline Chromium 156 on macOS passed with the desktop bridge and a simulated native message handler. The isolated 0.1.94 CLI rejected an undeclared grant and passed installation, digest, compiled HTML, removal and reinstall checks. Native desktop clicks, live sessions, inference and test runners were outside this verification.
