# Schedule · Task planning

[简体中文](README.zh-CN.md)

Schedule is a project-scoped editor tab for WorkrPi Desktop `>=0.1.94, <0.2.0`. It models a project on a single shared calendar. All changes stay in the mounted panel's memory. Closing, replacing or reloading the panel discards the plan and any preview. There is no background process, file access, storage, network connection, account login, calendar synchronization, model call or task execution.

## Package and open

Run from the repository root. The package uses protocol 1 with an empty component `actions` map. No plugin grants, dependencies, build step or `pack.py` are needed. Keep both README files outside the archive.

```sh
COPYFILE_DISABLE=1 tar --format=ustar -cf example.schedule-1.0.0.tar \
  -C examples/work-plugin-schedule plugin.json panels
```

Import the TAR through desktop plugin settings, enable it and open **Schedule · 任务日程** in the project's editor tabs. Controls stay disabled until the trusted bridge connects. The panel follows host theme and language updates. Use **中文** or **English** to switch languages manually.

## Try a plan

1. Choose **Import sample**, then **Fill example**. You can also paste a manually sanitized JSON array. The panel does no automatic redaction. Review the entire replacement in **Preview** and choose **Confirm locally**. An invalid import or **Cancel** leaves your current plan intact.
2. Choose a date, a weekday or a scheduled date from the list. The week starts on Monday. The numbers under the dates count tasks. The daily Gantt spans the first start to the last end. The minutes total excludes gaps. Select a row with a click or with Tab and Enter to inspect its direct links.
3. Select **B**, then **C** under **Required by**, then **D** to cross into the next day. Follow **Depends on** back to the review. Editing **A** to depend on **D** produces a cycle. Extending **A** past 10:00 invalidates **B**.
4. Choose **New task** and add **E** on 2026-06-15 from 12:00 to 13:00 with **B** as a prerequisite. The form uses the same field schema as sample validation. Preview the task, go **Back** to correct it or confirm. **Edit task** keeps the ID fixed and rechecks the full plan. **Clear plan** requires confirmation.

## Sample format and limits

See the [bundled example](panels/client/sample.json). Supply 1–48 tasks in any order within 32 KiB of UTF-8 JSON. Each object must have exactly these fields.

```json
[
  {"id":"A","title":"Scope","date":"2026-06-15","start":"09:00","end":"10:00","dependsOn":[]},
  {"id":"B","title":"Review","date":"2026-06-15","start":"10:00","end":"11:00","dependsOn":["A"]}
]
```

- `id` is unique and case sensitive. Start with an ASCII letter and use up to 20 ASCII letters, digits, underscores or hyphens in total. `title` is a nonblank single line up to 80 UTF-16 code units with no surrounding spaces, control characters or bidi controls.
- `date` is a real calendar date from 2000-01-01 through 2099-12-31. `start` and `end` use 24-hour `HH:mm` within one day. There is no time zone conversion. The end must follow the start. Tasks can touch but cannot overlap, even without dependencies.
- `dependsOn` lists up to eight distinct existing IDs. Cycles and missing IDs are rejected. Each prerequisite must finish by the dependent task's start. Reverse links are derived from the validated plan. There is no automatic rescheduling.

## Offline verification

With the repository's Playwright and Chromium installed, run `node tests/e2e/schedule.cjs` from the repository root. The test loads the desktop bridge and simulates the native message handler. It checks sandboxing, protocol mismatch, navigation, preview and confirmation, invalid input, date and size limits, localization, 320 px and wide layouts, teardown and remounting. Removing the iframe triggers cleanup on `pagehide`. If the iframe stays mounted and only the parent port closes, browsers without a `MessagePort` close event cannot detect that disconnection. The remaining preview has no host actions. Native installation and WebKit rendering require separate desktop verification.
