# Handoff drafts

[简体中文](README.zh-CN.md)

Prepare one sanitized handoff at a time in the **Handoff drafts** project editor tab. This protocol 1 example uses WorkrPi `>=0.1.94, <0.2.0`. It declares no actions, background worker or host data access. It has no account connection, network access, clipboard integration, automatic writes or delivery tracking.

## Prepare a draft

1. Choose the purpose and template. Click **Try a sample** on an empty form or enter a fictional, already sanitized sample. Never paste real conversations, private names or credentials.
2. Check **Include** separately for each field. All start excluded. Select the title and at least one of progress or next step. Tasks require the title and next step. The optional related item is a fictional alias such as `DEMO-42`. It creates no external link.
3. Inspect the preview, including the field names for JSON templates. Check the audience and privacy box, then click **Confirm and prepare text**. Only then does a read-only text area appear. Select and copy manually. Verify the destination and recipient yourself.
4. Editing any input, changing the field selection or switching language clears approval and output. Switching purpose or template also clears the selections. **Clear all** erases the sample. The panel keeps no persistent state and clears the form on page exit or bridge closure.

## Templates

| Purpose | Draft content |
| --- | --- |
| Team update | Feishu update and DingTalk follow-up as text. WeCom uses `msgtype` and `text.content`. Slack uses `text`. |
| Task | Jira uses `fields.summary` and `fields.description`. Linear uses `title` and `description` with a checklist item. Trello uses `name` and `desc`. |
| Knowledge page | Notion uses Markdown headings. Enterprise wiki uses a plain text handoff note. |
| Email | Subject and body as text, without an address. |

JSON snippets are limited field examples for human review. They omit routing, identifiers and authorization and may need adaptation to a particular product version. No platform API is called or validated.

## Limits and verification

Title, progress and next step accept up to 80, 200 and 200 UTF-16 code units respectively. Use a single line of Han characters, ASCII letters, digits, spaces and simple punctuation with at least one letter or Han character. Only `DEMO-1` through `DEMO-9999` are valid aliases. Even excluded fields block review if invalid. The checks reject common credential patterns, long numbers, addresses, URLs, paths, markup and control characters. They can reject harmless text and miss personal details or disguised secrets. Field selection applies to this one local sample only. It does not enforce a remote access policy.

Run from the repository root with the existing Playwright and Chromium setup. The test mounts the desktop bridge offline with a simulated native receiver. It covers template content, rejected inputs, consent changes, localization and panel teardown. It does not exercise the native installer or third-party services.

```sh
node tests/e2e/brief.cjs
COPYFILE_DISABLE=1 tar --format=ustar -cf brief.tar -C examples/work-plugin-brief plugin.json panels
```

The archive needs only `plugin.json` and `panels/`. No `pack.py` or build step is needed. For desktop use, import the TAR from the installed plugins page, review its scope, then select a project and open the editor tab.
