# Review Team

[简体中文](README.zh-CN.md) · [Local agents SDK](../../crates/foundation/work-plugin-api/sdk/AGENTS-SDK.md)

Review synthetic examples with ten deterministic local rules. Each role is a versioned executor in `createAgentQueue`. Only text entered in this sandbox is available. The project menu and inspector open the same type of panel. They grant no project or session access.

## Build and use

From the repository root, use Python 3 to embed `agents.mjs` and `panels/rules.mjs` into the HTML module. Import the resulting USTAR in desktop plugin settings on WorkrPi `>=0.1.94, <0.2.0` and enable the plugin. The source HTML alone is incomplete.

```sh
python3 examples/work-plugin-review-team/pack.py > review-team.tar
```

1. Open **Review Team** from a local project's menu or inspector. Choose a role and **Use example** with an empty editor, or paste a synthetic sample. Check the redaction box after editing and choose **Queue for approval**.
2. Inspect the exact input before **Approve and run**. For Y04, inspect the summary and non-skipped times in milliseconds before approving Y08. The second step receives only the bilingual summary and numeric series. Y08 can also run independently.
3. At the final approval choose **Approve and take over** to enter a replacement instead of running that step. Confirm redaction and submit. The result is marked as manual. The Y04 summary remains visible. **Cancel** discards pending work. Inspect **Step history**, then **Clear and start again** to release the job. One job is displayed at a time.

## Inputs and checked examples

Use one record per line unless stated otherwise. `L` denotes the original line. Aliases start with an ASCII letter followed by ASCII letters, digits, `_` or `-`. Use up to 16 characters for service, source and task labels, or 24 for test cases.

| Role | Rule and limits | Result with Use example |
| --- | --- | --- |
| Y01 Code | Scan snippet lines for TODO/FIXME, trailing whitespace and length above 80 UTF-16 units | 1 of 3 lines flagged, work marker on L2 |
| Y02 SQL | Explain one `SELECT` with `*` or column names, one table, optional integer comparison, `ORDER BY` one column and positive `LIMIT` (up to six digits). Omit comments, functions, quotes and semicolons. No execution | Two columns from stock, qty > 2, descending by qty, at most 5 rows |
| Y03 Documents | Outline line-start `#` through `######` headings with a space. Flag level gaps and repeated titles. Omit fenced blocks | 3 headings, skipped level on L3 and duplicate on L4 |
| Y04 Tests | Unique case, PASS/FAIL/SKIP, integer ms from 0 to 999999. SKIP requires 0 and is excluded. Include a run case | 2/3 passed (66.7%), merge failed on L2, 1 skipped, 60 ms total. Y08 gives mean 20 ms and median 10 ms |
| Y05 Logs | Group `INFO alias OK` or `WARN`/`ERROR` with alias and TIMEOUT, BUSY or RETRY. Sort by error count | store TIMEOUT on L2 and L3, one error, review latency |
| Y06 Knowledge | First line has 1–5 space-separated terms. Then `label \| excerpt`. Rank matching lines by distinct case-insensitive substrings | DocB L3 matches 2/2 before DocA L2 with 1/2 |
| Y07 Planning | Unique task, 1–365 days, one earlier predecessor or `-`. Parallel independent tasks, no resource or calendar constraints. Show first longest path | 5 days, 6 task-days, design → write |
| Y08 Statistics | 1–100 comma-separated numbers, magnitude ≤ 1000000 with up to three fractional digits. Mean rounded to thousandths, ties away from zero | 4 values, −2 to 8, sum 12, mean and median 3 |
| Y09 Web evidence | Hand-pasted plain text in Y06 format. Require all terms and retain input order. Count distinct source labels | PageA L2 and PageC L4, two labels |
| Y10 UI | Two space-separated opaque `#RRGGBB` colors. WCAG sRGB relative luminance ratio, compare before rounding | 4.478 to 1, fails normal text AA (4.5), passes large text AA (3) |

Y06 and Y09 show at most five matching quotes. Labels are supplied by the user. No source verification, browsing, model answers, executable code, SQL runs, test runs, live diagnostics, vulnerability discovery or security testing are provided. Outputs describe only the supplied sample.

## Scope and validation

Use **only synthetic, already redacted text**, including manual results. Limits are 1600 UTF-16 units, 30 lines, 180 units per line. The filter rejects examples such as `@`, URL schemes with `://`, long digit strings, credential markers and invisible format controls. It can miss sensitive content and reject benign samples. Verify the text yourself. The panel renders plain text and never inserts it into a conversation.

Component protocol 1 has empty `actions`, no background worker, tool, account, storage, file, network or system access. The only bridge exchange is the ready handshake and theme/locale input. Each mount has its own in-memory binding. Leaving the page clears the queue, drafts and results. No persistence or cross-device recovery.

From the repository root with the existing Playwright and Chromium installation, run the following checks.

```sh
python3 examples/work-plugin-review-team/pack.py | tar -tvf -
node --test crates/foundation/work-plugin-api/sdk/agents.test.mjs
node tests/e2e/review-team.cjs
```

Verified on macOS with Node 22.23.5 and offline Chromium 156.0.8078.4. The USTAR contained only the two manifests and the panel. All 12 SDK tests passed. The packed desktop bridge test covered the results above, malformed and oversized inputs, manual takeover, cancellation, step approval, language switching, narrow layout, instance isolation and teardown. It observed zero network requests and zero action calls. Native installation and real desktop authorization were outside this check.

The example keeps computation separate from rendering (ARC-02), uses only the existing queue and bridge (OCP-01, SEC-01/02), restricts data to redacted samples (DAT-01/02) and checks behavior through the packed panel (QA-01/02/04, GOV-01/02).
