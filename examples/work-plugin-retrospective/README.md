# Session retrospective

[简体中文](README.zh-CN.md)

Open the **Retrospective** project tab in WorkrPi Desktop `>=0.1.94, <0.2.0`. Use only manually prepared, sanitized synthetic samples. The panel cannot verify redaction. Keep real transcripts, credentials and private data out of the input.

The protocol 1 panel has an empty `actions` map and no background service, dependencies or grants. It receives theme and language changes. All sample data lives in this panel instance until confirmed clearing or unloading. The panel never opens real sessions, changes drafts, sends messages, calls models, retries operations or reads billing data.

## Try a retrospective

1. Choose **Fill example** and **Import samples**. Search the sample ID, project, title, requests, replies or tasks. Group cards by project or outcome. Outcome groups prioritize failures over open tasks. Only **Active** excludes archived cards by default. Favorites span the project labels in this one batch. Select visible cards to archive, then choose **Archived** to restore them. Changing the search, filter or grouping resets selection.
2. The line starts at zero. Each turn button shows its increment and cumulative USD cost. Choose `palette` turn 2 (⚠) to see timeout guidance. Advice is selected by error code. The recap extracts the first request and selected reply (up to 90 code points each), failure count and spend through that turn. Expand the selected turn for its full text. Tasks come from the supplied lists. Check or uncheck them independently.
3. **Save checkpoint** freezes the prefix, recap and task state. **Branch from checkpoint** creates an independent card for that prefix, with a link to the parent. Its cost includes inherited turns. There is no total across cards. The branch has its own task progress, favorite and archive state. **Undo checkpoint** releases the saved copy for replacement and keeps existing branches.
4. Follow the incoming link on `palette#3` to `release#1` and return through its outgoing link. Navigation to a filtered-out target resets the list to **All** and clears the search. To switch batches, choose **Clear all** and confirm. Clearing is irreversible.

## Input contract

Start with [sample.json](panels/client/sample.json). Paste a single JSON object with only `sessions` (1–24 entries), up to 64 KiB UTF-8 including whitespace. The total limit is 32 cards including branches. Invalid batches are rejected as a whole. Duplicate keys, unknown fields, empty or untrimmed text, controls, bidirectional overrides and lone surrogates are rejected. Text fields occupy one line. Lengths below are UTF-8 bytes.

| Object | Fields |
| --- | --- |
| Session | Unique case-sensitive `id` (1–32 ASCII letters, digits, `_` or `-`), `project` (64), `title` (120), `turns` (1–40 in order) |
| Turn | `request` and `reply` (1000 each), `todos` (0–6 strings of up to 180 each), `cents` (integer USD cents from 0 to 100000), `error` (`none`, `timeout`, `rate_limit`, `context` or `access`) |
| Optional turn link | `ref` points to an earlier session in this batch using `id#turn`, starting at 1. Forward, dangling and same-session references are rejected. |

## Package and test

Run in this directory to create an uncompressed USTAR. No build or `pack.py` is needed. Import the TAR through the installed plugins page after reviewing its scope.

```sh
COPYFILE_DISABLE=1 tar --format=ustar -cf retrospective.tar plugin.json \
  panels/component.json panels/client.json panels/retro.html \
  panels/client/retro.mjs panels/client/sample.json
```

Run `node tests/e2e/retrospective.cjs` from the repository root with the existing Playwright Chromium. It uses the desktop bridge offline, simulates the native message sink and checks the protocol, interaction, validation, layout and data disposal. Desktop installation and native WebKit are outside this test.
