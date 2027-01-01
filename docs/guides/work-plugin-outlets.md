# WorkrPi desktop plugin reference for 174 UI slots

**English** · [简体中文](work-plugin-outlets.zh-CN.md) · [Plugin specification](work-plugin-spec.md)

The desktop catalog grew from 234 to 277 top-level slots. Of these, 83 accept native components. This page covers 174 positions, including the 43 additions in rows 132–174. See the [plugin specification](work-plugin-spec.md) for the others. [Mobile components](mobile-plugins.md) have their own catalog and grants.

To add a checklist to the browser, use `browser.selection.actions` with `openPanel`. To collect a practice review, use `review.summary.sections` with a native `form`. The tables below identify where each contribution appears, which ones need an action and which ones accept a `component`.

A slot places plugin UI in the host. A name ending in `providers` does not register a search engine, model router or importer. The host keeps control of its own commands, results and permission checks. A contribution receives no automatic copy of messages, selections, file contents, settings or credentials.

## Try the example

[Review rehearsal](../../examples/work-plugin-outlets/plugin.json) uses schema 2 with `engines.work` set to `>=0.1.94, <0.2.0`. Use a compatible desktop and installer. Run this command at the repository root.

```sh
COPYFILE_DISABLE=1 tar --format=ustar -cf example.outlets-1.0.0.tar \
  -C examples/work-plugin-outlets plugin.json panels/component.json panels/receipt.html
```

On a local test node, open **Settings → Integrations → Resource Catalog → Installed → Plugins → Import plugin TAR**. Check the ID `example.outlets`, version, digest and permission before **Trust and Install**. Enable the plugin. To try the forms, grant `desktop.takeUiAction`. The [component manifest](../../examples/work-plugin-outlets/panels/component.json) marks this single action `localOnly`. The example ships no worker or native resource and requests no browser, file or conversation access.

The example uses 21 positions from rows 1–81. The **Example** column names each of its 12 native component types or the `Checklist` shortcut. Three additional `inspector.tabs` contributions provide the static **Review guide** and two receipts. Sample counts, charts and steps are fixed. They tell you nothing about actual usage, test results or notification history.

1. Use the workbench header to open **Plugin window**, **Plugin dialog**, **Plugin drawer** and **Notifications**. Look for a bar chart, two tabs, a Quick/Full switch and a three-step timeline. Switching views changes only the displayed instructions.
2. In a local test Git project, open **Changes** and find **Practice only** in the review summary. Enter `Example B`, choose `Full` and check the box. Scroll within the component if needed. Editing alone should leave the inspector unchanged. Choose **Confirm and send to plugin**. **Project receipt** should show `Example B`, `Full` and `true`. No review is posted. Open a source file and its outline to try a single input.
3. In an installed resource's details, try the checkbox. In provider management, try the plan selector. Both send to **Demo receipt**. Use fictional values. The sample does not change settings or save submissions.
4. On the selected browser tab, choose **Checklist** in the host controls above the page. **Review guide** should show the same static text with or without a page selection. Try the same shortcut in conversation search or project file search.
5. Close a receipt and open it directly without submitting. Expect no pending submission. Revoke the action grant and check that the forms can no longer send. Disable the plugin to remove its UI. For missing controls, check the loaded version, active scope, local connection, permission and the row conditions below.

## Manifest and event rules

- Add each entry to `contributions` with `type: "ui"`, a unique `id`, `slot`, `title` and `scope`. Within rows 1–81, use `session` for 11–20 and `project` for 55–69. Other positions in that range accept `device`, `project`, `sessionMaybe` or `session`. A matching scope alone cannot create an absent row or open a closed menu.
- **Action** means `.menu` or `.actions` requires `action`. **Label** allows display alone or an optional action. **Component** also allows a native `component` at 24 positions in rows 1–81 and 28 in rows 82–131. Eight other slots support components, including `conversation.message.renderer`, `node.status.items`, `conversation.subagent.tree`, `conversation.goal.status`, `editor.diagnostics`, `git.review.sections`, `workspace.tasks.items` and `plugin.detail.sections`.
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

## Composer · `project` or `session`

Rows 82–131 accept authorized presentation updates. Use `openPanel` or `openSettings` for navigation. `runAction` requires `desktop.takeUiAction` on the receiving panel. Only local project workers can handle `runWorker` on `project` and `session` entries. With a remote node offline, `device` entries can still use `openPanel` or `openSettings` for static navigation. Clicks omit drafts, tool arguments, member details and file contents.

| # | Slot | Type | Where it appears | Example |
| --- | --- | --- | --- | --- |
| 82 | `composer.send.menu` | Action | Expand **Send options** beside the run button and choose an action. Sending stays manual. | — |
| 83 | `composer.preflight.sections` | Component | **Preflight checks** above a nonempty composer after IME composition ends. Suggestions cannot block sending. | — |
| 84 | `composer.paste.actions` | Action | Choose an entry under **Paste** above the composer. Clipboard contents and paste events stay private. | — |
| 85 | `composer.voice.actions` | Action | Choose a **Voice** entry above the composer. It grants no microphone access. | — |
| 86 | `composer.draft.actions` | Action | Choose a **Draft** action above a nonempty composer once IME composition ends. | — |
| 87 | `composer.context.providers` | Component | Open the plugin under **Context sources**. Select an offered item to preview it, then choose **Confirm and append to draft**. | — |
| 88 | `composer.token.budget` | Component | Read plugin estimates under **Token budget** above the composer. Model limits stay unchanged. | — |
| 89 | `composer.drop.handlers` | Label | Drop files onto the composer to reveal choices beside **Dropped files**. Cancel or use **Add as attachments** to let the host read them. Paths stay private. | — |

## Execution and replies · `session` only

Tool entries follow individual calls. Delegation covers `delegate_task`, `subagent`, `spawn_agent` and `agent_flow` with action `run`.

| # | Slot | Type | Where it appears | Example |
| --- | --- | --- | --- | --- |
| 90 | `conversation.agent.header` | Component | Before the subagent tree on a delegation card. For `agent_flow` this requires `run`. | — |
| 91 | `conversation.agent.actions` | Action | Choose an action after the same subagent tree. A plan preview does not qualify. | — |
| 92 | `conversation.tool.arguments` | Component | Expand tool details and select **Arguments** to see the entry above the arguments. | — |
| 93 | `conversation.tool.error` | Component | Inspect a failed tool call. Entries remain per call even in folded activity. | — |
| 94 | `conversation.tool.running` | Component | Under a running tool during active online execution. Hidden in history previews and settled turns. | — |
| 95 | `conversation.turn.header` | Component | Above the first transcript row of a turn. Pending queue bubbles are excluded. | — |
| 96 | `conversation.turn.changes` | Component | Below a turn’s file changes panel, before reply actions. | — |
| 97 | `conversation.checkpoint.actions` | Action | Choose an action under a completed `checkpoint` or `durable` checkpoint call. No checkpoint is restored. | — |
| 98 | `conversation.handoff.actions` | Action | Choose an action under a completed delegation, `handoff` or `transfer_to_agent` call. | — |
| 99 | `conversation.question.actions` | Action | Choose an entry on a pending question card or dialog. Submit the answer through the host. | — |
| 100 | `conversation.btw.actions` | Action | Open the side question panel to use the entry. The question stays private. | — |
| 101 | `conversation.response.rating` | Label | At the last part of a saved assistant reply at turn end, after streaming. The plugin handles any rating. | — |

## File tree and source · `project` only

Switch to source mode for the source toolbar and status bar. Instance keys can include a project-relative path and a `#L` line or range. Entries display content or invoke declared actions. They do not start a language server, read the buffer, edit files or jump automatically.

| # | Slot | Type | Where it appears | Example |
| --- | --- | --- | --- | --- |
| 102 | `file.tree.providers` | Component | At the top of **Files**, after the operation form and before filters. The project tree stays in place. | — |
| 103 | `file.tree.filters` | Component | Use **Filter file paths** for a path fragment or suffix such as `*.rs`. Esc clears it. Filtering uses loaded rows locally. | — |
| 104 | `file.tree.drop.actions` | Action | Drop external files on the tree to reveal or dismiss actions at the top. The host discards the paths without forwarding them or importing files. | — |
| 105 | `file.preview.actions` | Action | Open loaded project text or a decoded image in **Files** or **Changes**. Choose an action after the breadcrumb entries. | — |
| 106 | `file.create.providers` | Component | Open **New File** in a loaded writable directory or project root. A directory key may be supplied. The filename and submission stay with the host. | — |
| 107 | `editor.statusbar` | Component | At the bottom of the source editor beside the current line or selected line range. | — |
| 108 | `editor.breadcrumb.actions` | Action | With project text or an image open, choose an entry before the file preview actions on the path row. | — |
| 109 | `editor.find.actions` | Action | Use a plugin in the source toolbar or choose the native **Find in File**. The plugin gets only a path key. | — |
| 110 | `editor.format.providers` | Component | Inspect suggestions for the current line or range in the source toolbar when writable and no save is in progress. | — |
| 111 | `editor.completion.providers` | Component | Under the same write conditions, inspect cursor-line suggestions in the source toolbar. The host does not insert suggestions. | — |
| 112 | `editor.definition.providers` | Component | Choose an entry for the current line or range in the source toolbar. The host does not resolve symbols. | — |
| 113 | `editor.references.providers` | Component | View plugin content for the current line or range in the source toolbar. The host builds no reference index. | — |

## Nodes and collaboration · `device` only

Open **Settings → Collaboration** and check the current node on the overview, Local Settings or the remote devices page. Open the local sharing invitation list for collaboration entries. These disappear while editing grants, displaying an invitation link or refreshing the list. Keys omit addresses, tokens and member names.

| # | Slot | Type | Where it appears | Example |
| --- | --- | --- | --- | --- |
| 114 | `node.connection.sections` | Component | Below connection status in **Node plugins**. Available during synchronization, hidden offline. | — |
| 115 | `node.health.sections` | Component | After connection details in the same section. Access may still be syncing. | — |
| 116 | `node.monitor.items` | Component | After health details on a ready node with a current conversation or remote probe latency. | — |
| 117 | `node.resource.actions` | Action | Choose an action under **Node plugins** only when ready. Resource changes require separate access. | — |
| 118 | `collaboration.member.actions` | Action | In **Collaboration plugins** below the local sharing invitation list, choose a device number with a valid grant. | — |
| 119 | `collaboration.activity.items` | Component | Under **Current shared conversation** only when that conversation has recorded activity. | — |
| 120 | `collaboration.session.actions` | Action | Choose an action under **Current shared conversation** when ready and covered by a verified sharing grant. | — |
| 121 | `collaboration.presence.items` | Component | In **Node plugins** on a ready remote workbench. Only the current connection is verified. | — |

## System entry points and workspace · `device` only

The system entry uses the macOS menu bar, Windows tray or a compatible Linux tray. Notification clicks can open the workbench notification panel on macOS and Windows. On Linux use the header bell. Choose the actual plugin action inside the workbench after opening the panel.

| # | Slot | Type | Where it appears | Example |
| --- | --- | --- | --- | --- |
| 122 | `tray.menu` | Action | Use the header plug or **Plugin actions and status…** in the system menu, then choose an action in the workbench. | — |
| 123 | `tray.status.items` | Label | Read labels under **Plugin status** in the same panel. The system tray icon is unchanged. | — |
| 124 | `notification.actions` | Action | Use the header bell for Notification Center. Actions also appear beside unobscured conversation result alerts and workbench notices. | — |
| 125 | `workspace.startup.items` | Component | Read **Startup notices** below the header. Dismiss them for this workbench. | — |
| 126 | `workspace.shutdown.review` | Component | Open **Review before quitting** from the header. **Quit WorkrPi** follows normal exit checks. The review is optional. | — |
| 127 | `workspace.recovery.actions` | Action | Use **Recent items and recovery**. A strip also appears below the header when the local node is unavailable or the remote node is offline. | — |
| 128 | `workspace.shortcut.groups` | Component | In shortcut settings, read **Plugin shortcuts** above workbench shortcuts. This group registers no keys. | — |
| 129 | `workspace.recent.items` | Component | Use the header clock for **Recent items and recovery**. Plugin items appear above recovery actions. | — |
| 130 | `workspace.global.status` | Component | Read **Workspace status** below the main workbench area. | — |
| 131 | `settings.search.providers` | Component | Search Settings and check **Plugin search sources** at the end of the results. The query stays in Settings. | — |

## Models, sessions, developer tools and the market

The aliases `model.row.badges` and `provider.details.sections` resolve to `model.row.decorations` and `provider.detail.sections`. Serialization keeps the original names. `model.row.actions`, `workspace.activitybar.items` and `workspace.welcome.sections` retain their original placements. Each row requires the listed scope. All `actions` entries require an action. Opaque IDs only bind a target. They do not grant access to content, selections, commands, arguments or account details.

| # | Slot | Type | Where it appears | Scope |
| --- | --- | --- | --- | --- |
| 132 | `model.picker.header` | Component | At the top of the composer model picker, with a public model ID when available. | `device` |
| 133 | `model.picker.footer` | Component | After routing suggestions at the bottom of the model picker. | `device` |
| 134 | `model.parameters.sections` | Component | After context and output limits when editing a saved model. | `device` |
| 135 | `model.cost.items` | Component | After the cost warning in the model editor. Does not run inference. | `device` |
| 136 | `provider.row.actions` | Action | Beside a provider name in model settings. | `device` |
| 137 | `provider.status.items` | Component | In the status area of a provider row. | `device` |
| 138 | `provider.health.actions` | Action | Beside the connection and authorization controls in provider management. | `device` |
| 139 | `provider.setup.providers` | Component | Before setup mode selection when adding a provider to a writable catalog. | `device` |
| 140 | `agent.list.actions` | Action | Above the backend list in agent settings. | `device` |
| 141 | `agent.row.badges` | Label | On a backend row. Custom rows use opaque keys. | `device` |
| 142 | `agent.details.sections` | Component | In the expanded settings for a built-in agent. | `device` |
| 143 | `agent.template.providers` | Component | Beside the option to add an agent. | `device` |
| 144 | `agent.runtime.items` | Component | In the expanded runtime details of a built-in agent. | `device` |
| 145 | `agent.history.actions` | Action | After conversation information in the session context view. | `session` |
| 146 | `tool.registry.actions` | Action | In the verified tool list of the current session. | `session` |
| 147 | `tool.row.badges` | Label | On each tool row with an opaque row ID. | `session` |
| 148 | `tool.permission.sections` | Component | In the dynamic tool permission area of session capabilities. | `session` |
| 149 | `tool.test.actions` | Action | In tool details. Opening this action does not automatically run a test. | `session` |
| 150 | `tool.schema.providers` | Component | In verified tool definitions. No arguments are forwarded. | `session` |
| 151 | `context.source.providers` | Component | In the composer source area. Offering context needs a separate grant and user confirmation. | `session` |
| 152 | `context.item.actions` | Action | In the preview of a selected offer, with an opaque key. | `session` |
| 153 | `context.memory.sections` | Component | In the session memory area of the composer. | `session` |
| 154 | `context.budget.items` | Component | Beside conversation context usage. | `session` |
| 155 | `context.compression.actions` | Action | In the usage area when compaction is available. No automatic compaction. | `session` |
| 156 | `context.reference.actions` | Action | On the composer file reference group. Its ID contains no paths or text. | `session` |
| 157 | `terminal.toolbar.actions` | Action | On the Terminal toolbar in Developer tools. | `project` |
| 158 | `terminal.tab.actions` | Action | Select an observed shell call in the Terminal view. | `project` |
| 159 | `terminal.selection.actions` | Action | Select output by line number and extend with Shift. Plugins do not receive selected text. | `project` |
| 160 | `terminal.output.actions` | Action | When the selected call has readable text output. | `project` |
| 161 | `terminal.status.items` | Component | Beside the status of the selected terminal call. | `project` |
| 162 | `terminal.profile.providers` | Component | In the Terminal profile area, also available without a recorded call. | `project` |
| 163 | `debug.toolbar.actions` | Action | Select an observed tool call in Debug. | `project` |
| 164 | `debug.variable.actions` | Action | Select a top-level argument name in Debug. Neither its name nor its value is forwarded. | `project` |
| 165 | `test.explorer.providers` | Component | In the Tests explorer, including before a test has run. | `project` |
| 166 | `test.result.actions` | Action | Select a completed or failed test call. | `project` |
| 167 | `test.coverage.items` | Component | Next to the selected test result. The plugin supplies coverage data. | `project` |
| 168 | `market.category.providers` | Component | Between source selection and filters in the release browser. | `device` |
| 169 | `market.plugin.actions` | Action | Below a listed release. Source or filter changes invalidate the target. | `device` |
| 170 | `market.details.sections` | Component | Expand the downloaded archive details during review. | `device` |
| 171 | `market.review.items` | Component | In third-party review notes. The host retains grant confirmation. | `device` |
| 172 | `market.install.providers` | Component | Below the source selector. Does not install automatically. | `device` |
| 173 | `workspace.profile.actions` | Action | Below the workspace heading in General settings. | `device` |
| 174 | `workspace.command.providers` | Component | In the plugin command area of Search and actions. The search text stays local. | `device` |
