# WorkrPi desktop plugin reference for 81 UI slots

**English** · [简体中文](work-plugin-outlets.zh-CN.md) · [Plugin specification](work-plugin-spec.md)

To add a checklist to the browser, use `browser.selection.actions` with `openPanel`. To collect a practice review, use `review.summary.sections` with a native `form`. The tables below identify where each contribution appears, which ones need an action and which ones accept a `component`.

A slot places plugin UI in the host. A name ending in `providers` does not register a search engine, model router or importer. The host keeps control of its own commands, results and permission checks. A contribution receives no automatic copy of messages, selections, file contents, settings or credentials.

## Try the example

[Review rehearsal](../../examples/work-plugin-outlets/plugin.json) uses schema 2 with `engines.work` set to `>=0.1.94, <0.2.0`. Use a compatible desktop and installer. Run this command at the repository root.

```sh
COPYFILE_DISABLE=1 tar --format=ustar -cf example.outlets-1.0.0.tar \
  -C examples/work-plugin-outlets plugin.json panels/component.json panels/receipt.html
```

On a local test node, open **Settings → Integrations → Resource Catalog → Installed → Plugins → Import plugin TAR**. Check the ID `example.outlets`, version, digest and permission before **Trust and Install**. Enable the plugin. To try the forms, grant `desktop.takeUiAction`. The [component manifest](../../examples/work-plugin-outlets/panels/component.json) marks this single action `localOnly`. The example ships no worker or native resource and requests no browser, file or conversation access.

The example uses 21 of the 81 positions. The **Example** column names each of its 12 native component types or the `Checklist` shortcut. Three additional `inspector.tabs` contributions provide the static **Review guide** and two receipts. Sample counts, charts and steps are fixed. They tell you nothing about actual usage, test results or notification history.

1. Use the workbench header to open **Plugin window**, **Plugin dialog**, **Plugin drawer** and **Notifications**. Look for a bar chart, two tabs, a Quick/Full switch and a three-step timeline. Switching views changes only the displayed instructions.
2. In a local test Git project, open **Changes** and find **Practice only** in the review summary. Enter `Example B`, choose `Full` and check the box. Scroll within the component if needed. Editing alone should leave the inspector unchanged. Choose **Confirm and send to plugin**. **Project receipt** should show `Example B`, `Full` and `true`. No review is posted. Open a source file and its outline to try a single input.
3. In an installed resource's details, try the checkbox. In provider management, try the plan selector. Both send to **Demo receipt**. Use fictional values. The sample does not change settings or save submissions.
4. On the selected browser tab, choose **Checklist** in the host controls above the page. **Review guide** should show the same static text with or without a page selection. Try the same shortcut in conversation search or project file search.
5. Close a receipt and open it directly without submitting. Expect no pending submission. Revoke the action grant and check that the forms can no longer send. Disable the plugin to remove its UI. For missing controls, check the loaded version, active scope, local connection, permission and the row conditions below.

## Manifest and event rules

- Add each entry to `contributions` with `type: "ui"`, a unique `id`, `slot`, `title` and `scope`. Use `session` for 11–20 and `project` for 55–69. The remaining positions accept `device`, `project`, `sessionMaybe` or `session`. A matching scope alone cannot create an absent row or open a closed menu.
- **Action** means `.menu` or `.actions` requires `action`. **Label** allows display alone or an optional action. **Component** also allows a native `component` on 24 positions. The six earlier component slots remain available — `conversation.subagent.tree`, `conversation.goal.status`, `editor.diagnostics`, `git.review.sections`, `workspace.tasks.items` and `plugin.detail.sections`.
- For navigation, `{"type":"openPanel","target":"guide"}` resolves a panel ID in the same plugin within the allowed scope. Outside the browser, an explicit `runAction` can deliver an outlet context with `kind: "outlet"` and an optional host-selected `instance`. Treat the identifier as opaque. It grants no access to the target. Use static display in the separate workspace window.
- Declare `input`, `select`, `checkbox` and `form` in the manifest with `runAction`. Use an interactive panel in the same plugin and scope. The sample targets `inspector.tabs`. Browser slots and the separate workspace window cannot submit forms. Use up to six unique fields per form. Text inputs accept one line up to 256 UTF-8 bytes. Never ask for credentials. Selects send option strings and checkboxes send booleans.
- After confirmation the [receipt page](../../examples/work-plugin-outlets/panels/receipt.html) announces protocol 1, checks the parent, initialization message, protocol and single transferred port, then calls `take` once on that port. The result contains `action`, `slot` and `context`. With no pending submission the result is `null`. The page validates the expected source and fields, then renders plain text.

For the review above, the confirmed action has this shape.

```json
{
  "action": "practice-review",
  "slot": "review.summary.sections",
  "context": { "kind": "form", "fields": { "label": "Example B", "plan": "Full", "checked": true } }
}
```

## Sessions

| # | Slot | Type | Where it appears | Example |
| --- | --- | --- | --- | --- |
| 1 | `session.tab.decorations` | Label | Beside each open session tab in the tab strip. | — |
| 2 | `session.history.actions` | Action | Below the text in the history preview card. Hover over or focus a timeline tick. | — |
| 3 | `session.history.decorations` | Label | At the top of that preview card, above the message excerpt. | — |
| 4 | `session.fork.actions` | Action | In the main menu of a visible session row, after the built-in items. Opening the plugin leaves branching to the user. | — |
| 5 | `session.filter.providers` | Label | Below the built-in options in the session filter menu. The node's activity filter stays unchanged. | — |
| 6 | `session.capabilities.sections` | Component | In the session capability overview, after the live access controls. | `metric` |
| 7 | `session.result.actions` | Action | On the session result alert when completion notifications are enabled and a result is pending display. | — |
| 8 | `session.archive.actions` | Action | On each archived session row in the archive list. | — |
| 9 | `session.export.providers` | Label | In the main session row menu next to the branch entry. No transcript is exported by the slot. | — |
| 10 | `session.import.providers` | Label | At the start of the archive list, even when it is empty. | — |

## Conversation · `session` only

| # | Slot | Type | Where it appears | Example |
| --- | --- | --- | --- | --- |
| 11 | `conversation.search.actions` | Action | At the end of the open conversation search bar. | `Checklist` |
| 12 | `conversation.search.providers` | Label | In the same bar before plugin actions. The host keeps the query and selected match private. | — |
| 13 | `conversation.bookmarks` | Component | In the extra row for each user and assistant message, for plugin bookmark UI. | — |
| 14 | `conversation.annotations` | Component | In that message row, for plugin annotations. | — |
| 15 | `conversation.references` | Component | In that message row, for links or reference notes supplied by the plugin. | — |
| 16 | `conversation.citations` | Component | In that message row, for citation details supplied by the plugin. | — |
| 17 | `conversation.translation` | Component | In that message row, for a translation view. Translation requires a separate implementation. | — |
| 18 | `conversation.compaction.after` | Component | After a transcript compaction row when one is present. | `alert` |
| 19 | `conversation.error.actions` | Action | On a transcript failure row or in the composer error banner. | — |
| 20 | `conversation.streaming.status` | Label | On an assistant message only while it is streaming. | — |

## Resources, skills, MCP and extensions

| # | Slot | Type | Where it appears | Example |
| --- | --- | --- | --- | --- |
| 21 | `resource.card.actions` | Action | In the plugin controls on catalog and installed resource cards. | — |
| 22 | `resource.card.decorations` | Label | Before the plugin actions on those resource cards. | — |
| 23 | `resource.detail.sections` | Component | In the expanded details of an installed resource, after its information and controls. | `checkbox` |
| 24 | `resource.install.review` | Component | In the editable catalog review or a non-removal install form, above confirmation. Host warnings and approval remain in place. | — |
| 25 | `resource.update.actions` | Action | On a card with an update offer or beside an available manual update action in details. | — |
| 26 | `resource.configuration.actions` | Action | In the resource configuration toolbar and quick configuration view. | — |
| 27 | `skill.preview.actions` | Action | Among the actions in installed skill details. | `Checklist` |
| 28 | `skill.test.actions` | Action | Beside the skill preview entry. The host does not start a test. | — |
| 29 | `mcp.server.actions` | Action | Next to server controls in local MCP settings. | — |
| 30 | `mcp.server.status` | Label | Below the status text for that server. | — |
| 31 | `mcp.tool.actions` | Action | In the same server row, even before tool discovery. The entry identifies the server context only. | `Checklist` |
| 32 | `extension.detail.sections` | Component | Additional content in installed extension details, after the general resource section. | `Checklist` |

## Providers, models and composer

| # | Slot | Type | Where it appears | Example |
| --- | --- | --- | --- | --- |
| 33 | `provider.card.actions` | Action | In the provider card controls in model settings. | — |
| 34 | `provider.card.decorations` | Label | Alongside the provider card heading. | — |
| 35 | `provider.detail.sections` | Component | On a separate row in the provider management header. | `select` |
| 36 | `provider.usage.providers` | Component | Near the provider name in the same header. Supply your own usage data. | `sparkline` |
| 37 | `model.row.actions` | Action | On an existing model row in the provider list or saved model editor. | — |
| 38 | `model.row.decorations` | Label | Before the plugin actions on the model row. | — |
| 39 | `model.picker.sections` | Component | Below the composer's open model picker, outside the keyboard-selectable rows. | `empty` |
| 40 | `model.routing.providers` | Component | In that same extra area for routing suggestions. The selected model stays unchanged. | — |
| 41 | `model.benchmark.actions` | Action | On a model row with the other model controls. No benchmark starts automatically. | — |
| 42 | `composer.model.actions` | Action | In the composer toolbar next to the model and thinking controls. | `Checklist` |

## Browser

These positions follow the selected tab. The page controls are the host strip above the page, including in tiled mode. Their actions can only use `openPanel` to open an allowed `inspector.tabs` target. Reading or controlling a page requires separate capabilities and binding checks. The example uses a plain text tab.

| # | Slot | Type | Where it appears | Example |
| --- | --- | --- | --- | --- |
| 43 | `browser.tab.menu` | Action | In the context menu of the selected browser tab. | — |
| 44 | `browser.tab.decorations` | Label | Beside the selected tab in the tab strip. | — |
| 45 | `browser.context.menu` | Action | In the page controls as a host menu entry. The webpage's own context menu stays separate. | — |
| 46 | `browser.selection.actions` | Action | User-triggered selection entry in the page controls. It can appear without a selection and passes no selected text. | `Checklist` |
| 47 | `browser.page.actions` | Action | In the page controls for the current page. | — |
| 48 | `browser.address.actions` | Action | In the page controls for address-related actions. The address field stays in the host. | — |
| 49 | `browser.download.actions` | Action | In the page controls, independent of download events. | — |
| 50 | `browser.bookmarks.providers` | Label | In the page controls for a plugin bookmark view. | — |
| 51 | `browser.history.actions` | Action | In the page controls for a plugin history view. | — |
| 52 | `browser.profile.actions` | Action | Next to the profile chooser on the browser tab strip. | — |
| 53 | `browser.inspector.sections` | Component | In a scrollable native section below the page. No developer tools access is granted. | — |
| 54 | `browser.screenshot.actions` | Action | In the page controls. Opening the panel captures no image. | — |

## Editor, files, Git and review · `project` only

Open source in the current project. Slots 55–58 share a companion row above the text area, below the optional outline. It follows the caret or selected lines. The native editor still draws the gutter and text and handles selection and input composition.

| # | Slot | Type | Where it appears | Example |
| --- | --- | --- | --- | --- |
| 55 | `editor.gutter` | Label | Before the line indicator in the companion row, keyed to the caret line. | — |
| 56 | `editor.inline.decorations` | Label | After the indicator, keyed to the selected line range or current line. | — |
| 57 | `editor.hover` | Label | At the end of the companion row, revealed on editor hover or focus. No token tooltip is injected. | — |
| 58 | `editor.codelens` | Label | After the inline marker in the companion row, keyed to the caret line. | `Checklist` |
| 59 | `editor.outline.providers` | Component | In the open file outline, also available while symbols are loading or the language lacks a parser. | `input` |
| 60 | `file.search.actions` | Action | Below the project file search input, above its results. | `Checklist` |
| 61 | `file.history.actions` | Action | In the file history header for the active file. | — |
| 62 | `file.history.decorations` | Label | Alongside file history entries with valid commit IDs. | — |
| 63 | `git.history.actions` | Action | In the Git pane's commit history, on valid commits of the current local project. | `Checklist` |
| 64 | `git.branch.actions` | Action | In the Changes or Git overview when a usable branch name is available. | — |
| 65 | `git.conflict.actions` | Action | On a conflicted file row in the changes list. | — |
| 66 | `git.worktree.actions` | Action | In the current repository overview in Changes or Git. | — |
| 67 | `review.comment.actions` | Action | In the inline feedback dialog for a current diff row, outside verification. Page annotations use a different path. | — |
| 68 | `review.comment.providers` | Component | Below the selected file caption when its current diff is available. | — |
| 69 | `review.summary.sections` | Component | In Changes, below the repository summary and branch controls, above the scrollable review. | `form` |

## Workspace

The header exposes launch buttons when contributions are available. The window, dialog, drawer and notification center host native content. They are not HTML panel targets.

| # | Slot | Type | Where it appears | Example |
| --- | --- | --- | --- | --- |
| 70 | `workspace.titlebar.actions` | Action | In the host workbench header beside the native surface buttons. | — |
| 71 | `workspace.window` | Component | Open **Plugin window** for static content in a separate host-managed window. | `chart` |
| 72 | `workspace.modal` | Component | Open **Plugin dialog** for a centered native overlay. | `tabs` |
| 73 | `workspace.drawer` | Component | Open **Plugin drawer** for a native overlay on the right. | `segmented` |
| 74 | `workspace.split.actions` | Action | On a split column header before the close button. | — |
| 75 | `workspace.layout.presets` | Label | In the navigation sidebar below its header. Applying a layout needs separate logic. | — |
| 76 | `workspace.dashboard.cards` | Component | In the welcome or empty workbench area after welcome contributions. | — |
| 77 | `workspace.welcome.sections` | Component | In the same area before dashboard cards. | — |
| 78 | `workspace.quickpick.providers` | Label | In the workbench search dialog, between the input and the result list. | — |
| 79 | `workspace.search.result.actions` | Action | Beside each workbench search result. The query and labels stay in the host. | — |
| 80 | `workspace.activitybar.items` | Label | At the bottom of the workbench activity rail. | — |
| 81 | `workspace.notification.items` | Component | Open **Notifications** from the bell for a right-side native panel. This does not send system notifications. | `timeline` |
