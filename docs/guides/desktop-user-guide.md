# WorkrPi desktop user guide

**English** · [简体中文](desktop-user-guide.zh-CN.md)

## Start your first conversation

1. Under **Assets** in the [latest release](https://github.com/pi-rust/rpi-work/releases/latest), download `WorkrPi-<platform>-<architecture>`. Choose `arm64` for Apple Silicon or ARM64 and `x64` for Intel Macs or x86-64 PCs. For older `WorkrPi.zip` releases, open your platform folder after extraction.
2. Extract and open `WorkrPi.app` on macOS, `WorkrPi.exe` on Windows or `WorkrPi` on Linux. Let WorkrPi detect `rpi`, download it, select an existing executable or connect to a running node.
3. Click **+** beside Projects, add a project and choose a folder on the selected node. Start a conversation there or click **+** on the project row.
4. Select a model and reasoning level in the composer. Type a task and press Enter. Use Shift+Enter for a new line. If the model is missing, add a provider in Settings → Models and return to the composer.

## Choose an agent

Open **Settings → Agents → Default agent** to choose the agent for new conversations. RPI is the initial default. Click the agent icon or model name in the composer to search agents, providers and models. Select an icon on the left to browse an agent or use the gear to open its settings. Confirm a new conversation to switch agents. This preserves the default and existing sessions and leaves your draft unsent. Expand the installed agent, sign in and test it. If login is required, finish setup and resend the preserved draft. Other agents report their available models and reasoning levels once connected.

Managed local Pi supports its own login or a supported local custom provider. Confirm the model source to share its API key with newly launched Pi processes. Switch back to independent Pi configuration to stop sharing.

## Install extensions from Settings

- Use **Search and actions** (Cmd/Ctrl+K) to open **Goal Mode**. In a supported RPI conversation, enter the objective and optionally add notes, a token budget and a turn limit, then choose **Start goal**. This leaves the chat draft intact. Goal status appears above the composer without repeating the command response beside the usage metrics. Click the goal to pause, resume, edit or clear it. The composer **+** menu also offers Goal Mode when available.
- Click the goal above the composer to see **Goal status**, turns used, automatic turns, token usage and active time. Deadlines and scheduled wakes appear in local time. The dialog shows waiting and pause reasons when available. A dash indicates unreported usage.
- A goal can pause before completion. A failed model request shows **Waiting** and stops the active timer. Extensions with retry recovery continue after a successful native retry. If the goal stays in this state, choose **Resume goal** once the provider recovers. External waits and safety limits for repeated output and automatic turns still apply.
- **Turn limit** counts all turns for this goal, including the first. `2/5` means two turns used out of five. With a compatible `rpi-goal`, a total limit such as 100 turns replaces the default 25-turn continuation limit. Leaving the field blank removes the total limit and restores the default guard. An explicit `automaticTurns` setting in `goal.json` and the no-progress guard still apply. Check `/goal settings` for the effective limits. Editing only this field and choosing **Update turn limit** preserves the count and elapsed time. After reaching the limit, raise or clear it before choosing **Resume goal**. Replacing the goal resets the count. If the limit is unconfirmed, check `/goal status` and use `/goal turns 5` to set the total if needed.
- **Settings → General → Quick Access** controls sidebar shortcuts. Hiding Goal Mode leaves the current goal running. Git Changes opens the local project's changes panel. Collaboration opens connection and sharing settings.
- Open **Tools & MCP → MCP Servers** to check for `rpi-mcp-adapter` and add a server on the computer running the node. The **Desktop Tools** tab manages built-in actions.
- Open **Chatbots** on the bot computer to check for `rpi-im-message`. Save a Feishu or WeCom profile and run the copied start command in a local terminal.

Open **Goal Mode** to check the execution node. If the extension is missing, choose **Install rpi-goal**, review the source, node and scope, then select **Trust and Install**. Once the download finishes, choose **Back to Goal Mode**, enable it in **Resource Configuration** and start a new RPI chat. Use **Recheck** if the installation status is unknown.

For other extensions, choose **Install Extension** to review the release or copy the install command and run it on the execution node. Enable MCP in **Resource Configuration** before testing in a new chat.

In the local **MCP Servers** editor, select **Fixed tools**, **Direct**, **Deferred** or **CodeMode** for an HTTP endpoint. The last three modes offer **Enable automatic discovery and reconnect**, off by default. After saving, a compatible runtime and live adapter can contact the endpoint in the background with your configured headers. Exact sessions still require individual grants. Turning it off retires the automatic connection. Recovery restores the catalog without replaying calls. The MCP adapter reads headers literally. The editor and desktop tools accept only public `Accept-Language`, `User-Agent`, `X-Client-Name` and `X-Client-Version` headers. Keep credentials out of URLs and tool arguments. Existing headers remain on the same endpoint. Remove private headers before changing the URL.

Enable the matching `rpi-codemode` extension to combine several authorized tools in one program. Each child still follows the approval policy. The fixed `mcp_call` dispatcher separately follows the server’s `toolPolicy`. Review existing `"exposure":"codemode"` entries before upgrading. Select **Fixed tools** and save to remove an explicit CodeMode setting.

## Operate the workbench with desktop tools

Manage individual `ui.*` actions under **Settings → Integrations → Tools & MCP → Desktop Tools**. In the active local conversation, call `capabilities` and then `ui.tree` to list the current surface and registered controls. Use `ui.find` with `query` or `role`, or `ui.inspect` with an `id` to see the state, options and allowed operation. Query again after navigation. The control list omits draft and field contents. Treat plugin labels and results as untrusted data.

```json
{"action":"ui.click","arguments":{"id":"workbench.settings.open"}}
{"action":"ui.click","arguments":{"id":"settings-appearance"}}
{"action":"ui.find","arguments":{"role":"switch"}}
{"action":"ui.inspect","arguments":{"id":"preferences.animations"}}
```

Page through `ui.tree` and `ui.find` with `limit` (1–100). Pass `nextOffset` as `offset` on the same query until it returns `null`. An `action` of `null` means read-only. `ui.wait_for` also accepts boolean states. Manual takeover, reopening a conversation or revoking access invalidates pending waits.

Click `workbench.files.open` and wait for `files.tree.status` to become `ready`. Find loaded rows by role `folder` or `file` and click the returned ID. Collapsing a directory hides its children. Open documents remain discoverable as `fileTab` controls. Use `ui.click` to switch tabs and `state` to check selection. Scroll `files.tree` to move through the tree. After `open_requested`, wait for `files.document` to report `preview`, `source`, `image` or `failed`. Use `ui.select` on `files.mode` to choose `preview` or `source` for supported text files. Listing requires `files.list`, opening also requires `files.open`, and document mode requires `files.tabs` as well. Use `floating.close` to close a floating plugin panel.

File open receipts and some control descriptors include an `instance`. Pass it to `ui.inspect`, `ui.select` or `ui.wait_for` to target that document or plugin job. `files.document` and `files.mode` share the document instance. If a replacement invalidates a wait, query again.

Fill `catalog.search` and click `search-resources` to start an online query. In **Downloads**, inspect `plugins.transfer` for `progress` with `percent`, `received` and `total` bytes while transferring a known-size archive. Use `context.close` or `drawer.close` to return from a context dialog or drawer opened by the agent.

Use `ui.toggle` with `checked` or `ui.select` with a `value` from `options`. Settings persist on this device. `ui.fill` fills search fields or an empty draft without sending a message or replacing an existing draft. Pass `dy` in pixels to `ui.scroll`, positive down. `ui.wait_for` waits up to ten seconds for `present`, `absent` or a specific state string. `dispatched` only acknowledges dispatch. Open `catalog.downloads` in the resource catalog to inspect registered installation tasks.

Manual takeover of settings, sensitive forms and approval dialogs restrict automation. Use `browser.*` for embedded websites. On macOS 14 and later, `ui.screenshot` requests a single workbench window image, subject to one-time approval and system permission. Check the window for private content first. The image sent to the agent may include projects, messages and drafts. Capture is unavailable in split views, browser tabs and protected pages.

## Models and reasoning

In **Settings → Models**, check the node first. Search by provider, model ID or display name. Click the count to expand a provider. Each provider shows up to 5 models per page. Filter by **Recent** or **Favorites**.

1. Open **Settings → Models → Add Provider**. In **Basic mode**, enter the provider's key or choose **Sign in to subscription** or **Sign In** under **Subscriptions & Sign-in**. WorkrPi discovers sign-in options from the current node. Follow the extension's instructions if it requests browser approval or a code. For ChatGPT / Codex, sign in on this computer and return to WorkrPi. The node saves the subscription automatically. For Google Antigravity, paste the callback URL or code and click **Finish Sign-In**.
2. In **Advanced mode**, choose **Add custom provider**. Enter its ID, URL, protocol and credentials. Select **Fetch Models**, check the models and click **Add to Draft**, or enter them manually. Each provider supports up to 128 custom models.
3. Edit a model to check input types, reasoning and token limits. **Test connection and model** sends a short request that may incur charges. Select **Done Editing Model** or **Finish batch** to return to the form.
4. **Save Changes** and **Save Only** write the configuration. **Save and switch this session** also requests a switch after verification and updates the node default. For reasoning alone, apply the change to the session. The RPI composer lists both saved and loaded models. Selecting a new model reloads only the target session if it needs the new catalog and is idle. ACP sessions use their own agent’s model list.

On the RPI welcome screen, selections stay with the new draft for this node and project. Browsing creates no session. Sending the first message creates one and verifies the model, then the reasoning level. If verification fails, keep the draft and use **Verify New Conversation** before retrying.

The panel lists the selected agent’s models on the right and marks the current one with a check. Click or drag the slider at the bottom to adjust reasoning. The picker stays open. Click outside or press Esc to dismiss it. In an RPI session, changing the model or reasoning level also updates the corresponding node default. Other sessions keep their selections. During a run, settings wait until idle. Click the undo icon (**Discard pending settings**) to cancel. To change only the default for new conversations, click **Change** beside **Global Default Model**.

## Projects and conversations

**Settings → Appearance → Interface animations** is on by default for all conversations on this device. Turn it off for instant menu, selection and tool detail changes. Running indicators stay still while progress and timers keep updating. The desktop respects the system preference for reduced motion.

Toggle the sidebar from the left of the title bar. The navigation drawer also has a close button inside. When the left plugin panel folds, click its rail icon to open a drawer and press Esc to dismiss it.

A thin line marks the active conversation in the sidebar. If the conversation appears twice, the second entry highlights only its icon. The composer gains an outline when it has keyboard focus.

The title shows the project and session, prefixed by the node for remote or multi-node work. Hover for the full path. Verify the target before editing, installing, committing, pushing or removing anything.

- Use **+** beside Projects to add a folder or node. Use the project row's **+** for a conversation. The header's **…** controls grouping and sorting. Running conversations stay in **Recent** even when their project is expanded. Other conversations shown in the project tree are omitted from **Recent**. **Pinned** and **Needs Attention** keep their own groups. The running indicator stays visible at the end of the row when you hover.
- Choose **+ → New Project Group** beside Projects, or right-click a project and choose **Project Group**. Name the group, pick a color or enter `#RRGGBB`, select projects from the same node and save. Click the group name to collapse it. Use **…** beside the group to rename it, change its color or members, or dissolve it. Each project belongs to at most one group on this device. Dissolving a group keeps all projects and conversations.
- Turn on **Settings → General → Open conversations in new tabs** to keep the current tab when switching conversations. This is off by default. An open conversation reuses its tab. You can also ⌘-click a sidebar conversation (Ctrl-click on Windows/Linux) or right-click it and press `T`.
- Right-click a conversation tab to create a tab, rename a conversation, or close the selected tab, other tabs, tabs to the right or all tabs. Closing a tab keeps the conversation. Use `⌘T` to create a tab and `⌘W` to close it (`Ctrl+T` and `Ctrl+W` on Windows/Linux). Use `Ctrl+Tab` and `Ctrl+Shift+Tab` to switch tabs.
- Right-click a sidebar conversation to open **Conversation Capabilities**. Expand **Manage Conversation** to copy the conversation ID or link, view usage, stop a running task or view a pending approval. Click **⋯** beside the current conversation title to check its status.
- Expand the attention list for requests, approvals and unread failures. Opening a failure clears its alert. Outstanding requests remain until resolved.
- Press **⌘K** (Ctrl+K on Windows/Linux) to search projects and sessions across connected nodes. Type `>` for actions. Use **⌘F** or **Ctrl+F** for loaded messages, then **Search all history** for older messages or **Include tool output** for tool results. Enter and Shift+Enter move between matches.
- Use the session menu to rename, pin, archive or restore. Archives sync across devices. Recover hidden projects and archives at the bottom of the sidebar. Hiding affects only this device. Removing a project from the node hides it everywhere but keeps files and history. Add the same directory to regain access.
- Open **Context** below the composer for the current node and model. Open Settings via the gear or **⌘,** / **Ctrl+,**.
- Click **Help** beside **New Conversation** to start a regular local rpi session. Choose a scratch folder, another folder or the current project. Attach screenshots, copy replies, stop a run or use enabled desktop tools. Reopen, archive or delete the conversation from the sidebar.

After you switch tabs, columns or projects, an open or still-running local conversation can use `desktop-tools` to read its own session details, project files, Git data, installed resources and approved plugin tool listings. In the background, `capabilities` lists only permitted read operations. Activate the calling conversation to open a file or settings, control the browser, make changes or invoke a plugin tool. Closing a tab, archiving a conversation or disabling an action invalidates affected pending reads.

Choose **New Scratch Folder** from **New Conversation** or **Help** on the local node. Each choice creates a dated subfolder with a short ID under **Settings → General → Scratch Conversation Directory** and a separate **Scratch Project** in the sidebar. Messages and forks keep that folder. Other devices use the project path recorded by the node. Turn off **Separate folder for each scratch conversation** to share the root folder again. Existing conversations keep their original folders.

Click **⋯** beside the conversation title to see the working folder. On the local node, choose **Reveal in File Manager**. Deleting a conversation keeps the folder and its files. Check for other conversations and forks before cleaning it up. Drafts and their unsent attachments use project and session storage in the application data folder.

## Drafts, follow-ups and approvals

Hover over a dimmed send arrow for details. If **Draft not saved** appears above the composer, copy your text before closing the window. The warning clears when the save succeeds.

Choose **Minimal** under **Settings → Appearance → Execution display** or use **⋯** beside the conversation title. The current reply streams below the question. Click the progress line or the elapsed time after completion to inspect reasoning, tools and earlier steps. Final replies, changed files, approvals and errors remain visible. This preference applies to the current device.

In **Settings → Appearance**, turn on **Group tool calls and reasoning together** to show consecutive tool calls and reasoning on one line in Grouped mode. The summary shows up to two counts. Hover over a combined total for the breakdown or click to expand the steps in order. This option defaults to off. Replies, questions, checklists, skills and image previews stay separate.

While you select or keep message text highlighted, new replies leave your reading position in place. Press Esc to clear the selection. Click **Jump to Latest Message** to follow the reply again.

Enter sends and Shift+Enter inserts a line break. Let the input method finish composing first. Use `@` to reference project files or **+** to attach. Supported sessions also accept files pasted from the system file manager, dragged files and pasted screenshots. Copy images and files from messages using their copy buttons. Link-only attachments copy as URLs.

By default, pasting at least 24 KiB of text adds `pasted-text.txt` to the draft. If typed text reaches the same threshold, choose **Convert Draft Text to Attachment** below the editor to move the message into `draft-text.txt`. To move only part of a message, select it and right-click **Convert Selection to Attachment**. Small text attachments can travel inline. A local node can read larger attachments from a file reference up to 24 MiB. Choose a threshold under **Settings → General → Chat → Long text attachment threshold**, or set `pasteTextAttachmentKiB` to an integer from 1 to 32 in Advanced Edit.

Click an image attachment to enlarge it. Scroll to zoom, drag to move around and double-click to toggle fit and actual size. Use the left and right arrow keys to switch between images in the same attachment group. Press Esc, click the close button or click outside the preview to return to the same reading position. The right panel stays as you left it.

Desktop restores drafts by node, project and session, including attachment copies, references, inline feedback and web annotations. New conversations have separate project drafts. Remote nodes without stable identity keep drafts in the window only. Recheck changed references and diffs. Remove invalid attachments and add them again. To send an updated file, replace the saved copy.

| During a run | What happens |
| --- | --- |
| Enter | Eligible text appears as **Node · Queued**. Attachments, pending settings or earlier local items lead to **Local · Waiting**, up to 8 local follow-ups per session. Failed saves leave the draft intact. |
| Up arrow on a queued message | Sends text and text file contents to the current task. For local sessions, the desktop stages image and binary copies by project and conversation under `~/.rpi/workrpi/tmp/attachments/` or `tmp/attachments/` inside `RPI_WORK_HOME`. The agent receives absolute paths. Previous copies stay in their original locations. Remote images wait for the next turn. Slash commands, pending approvals and settings can block immediate delivery. After acknowledgment the message appears as **Sent · Awaiting processing**. Running tools may finish first. |
| Play, pencil or × | Prioritize next turn, restore to draft or remove. |
| **Stop Run (Esc)** | Press the square or Esc. Returned messages go to the original session draft. |
| Switch sessions or restart | Local items wait for the original session even after switching. Disconnecting or exiting stops delivery. After restart, **Local · Review** items are paused. Check history, queue and model before acting on each one. |

If **Waiting for reply** remains after the host restarts, the desktop checks the selected session’s history on the node. Once it confirms that the turn completed or was interrupted, the indicator clears. The desktop keeps unsent drafts and does not retry the interrupted request.

Answer questions above the composer. Choose an option or enter a custom response when allowed, then submit. Review recorded answers in the transcript. Handle approvals separately. For unknown outcomes, use **Verify Delivery** to check the receipt or reload the session without resending. Expand or copy errors for details. Compact context if full or switch an unavailable model. The draft and attachments survive compaction.

Native rpi sessions check for automatic compaction before a run and after tool results. Change `compaction.enabled`, `compaction.reserveTokens` or `compaction.keepRecentTokens` in the rpi runtime's `settings.json`, then reopen the native session. The trigger uses the model window minus `reserveTokens`. During compaction, a pulsing dot appears beside **Compacting context** in the conversation. The **Session context compacted** row stays in the transcript, including in minimal mode. It shows token counts before and after compaction and the number of retained messages when reported by the node. Click the heading to expand an available summary. The context indicator also opens details for the latest compaction. The original entries remain in the session history. An individual request rejected by a provider, including an HTTP 413 response, can still need manual recovery. [rpi compaction behavior and settings](https://github.com/bigfish1913/pi-rust/blob/v1.4.0/docs/agent/context-compaction.md)

With `rpi-btw` loaded, use `/btw question` for a separate answer while work continues. Open with `/btw` and stop with `/btw cancel`.

## Files, Git and review

- In **Files**, right-click a file to copy its path, inspect changes or add a reference. Right-click a directory or project heading to create files or folders, or paste a copied or cut file within the project. A cut moves the file on successful paste. Resolve unsaved edits before renaming or confirming deletion.
- Use the editor menu to find text or jump to a line or supported function. Use the tab menu to locate or close the file. Switch between source and preview for Markdown, HTML, SVG, CSV, TSV, JSON and Mermaid, including read-only file links. HTML displays inline styles. When you open project HTML from the file tree, the preview also reads saved `.css` files linked by relative paths in `<link rel="stylesheet">` through the project node. Attachments and read-only checkouts do not load linked stylesheets. For a trusted report, choose **Enable interaction** to run inline scripts in an isolated view. Network resources and plugin actions stay blocked. Click Markdown thumbnails to enlarge them. Markdown supports relative project images and public HTTP(S) images. Image servers can see the requested URL and client IP.
- Save with **⌘S** or **Ctrl+S** when permitted. Disconnect checks that node for edits. Quitting or restarting for an update checks every window. Save all, discard or cancel. A failed save keeps the window and edits open. Hiding on macOS skips this prompt.
- Use **⌘P** / **Ctrl+P** to open by filename and **⌘⇧F** / **Ctrl+Shift+F** for project text. Right-click a folder to limit the search. Results open at the matching line.
- In **Changes**, compare staged and unstaged diffs. Local edits refresh automatically and remote projects refresh periodically. Right-click a diff line to open source or attach feedback to the next message. File and change lists offer commit history and comparison with the last commit.
- For local projects, enable Git shortcuts in Settings, then stage or unstage files individually. A dash indicates partial staging. Open the Git panel and use the sparkle button to send the staged diff to the current or default model for a commit message. Edit it, then commit staged changes or commit and push to the configured upstream. If the commit succeeded but push is unconfirmed, retry only the push with the up arrow.
- Run a review of the working tree in the current session or a separate conversation to preserve your draft.

## Multiple accounts in the embedded browser

**+** opens a regular tab with the former Personal login. The dropdown offers legacy Work tabs when detected. These appear in container management only while open in this window. Create a named container per account using the dropdown. Named containers persist after closing tabs. Tabs share site data within each container.

Check the URL and account before signing in. Enter sensitive passwords locally. An explicitly authorized assistant can fill a password without submitting the form. Tool arguments may remain in history.

Open container management from the dropdown or grid button. Select containers in order. Use side by side for two, 2×2 for three or four, 3×2 for five or six and 3×3 for seven to nine. Unopened containers start blank. Expand the whole panel or an individual pane. Click a pane title to select the tool target, indicated by a check mark. Open developer tools for the selected page. macOS favors the Web Inspector console. Use the Console tab on Windows or Linux/X11.

Select the target tab or pane and click **Upload Local Image** in the right panel toolbar. Choose a PNG, JPEG, GIF, WebP or BMP file up to 16 MiB. Check the site, container and file, then click **Upload Image**. Some sites upload immediately. For multiple file inputs, use the site’s own upload button. Embedded uploads work on macOS, Windows and Linux/X11. Use the default browser on Linux/Wayland.

### Clear browser data

- Clear recently closed tabs to remove this window's restoration history. Opt out of future history to clear existing entries and keep logins. This persistent setting starts off and leaves open-tab navigation intact.
- Use a row's eraser for one container or clear all site data, including closed regular and legacy tabs. Review the count and confirm. This closes affected tabs, clears recent entries, cookies, caches and local storage, and keeps container names and IDs. Close affected tabs in other windows first. Sign in again afterward.
- Only named containers have a trash button. Permanent deletion also removes site data. Reusing a name creates a new ID.

## Resources and plugins

### Local project workspaces (macOS preview)

On compatible Macs, choose an individual workspace release in the market. Background update checks verify only the TAR. A requested download retrieves the matching ZIP from the same release directory. Check its source, permissions, ZIP digest and runtime size before approval. Cancellation, withdrawal, platform mismatches and digest failures prevent registration. Workspaces require individual review and separate launch approval.

Updates from the same catalog can reuse verified compressed blocks while this window retains the previous successful installation. If the blocks or job are unavailable, or the server ignores the first range request, the full ZIP is downloaded. Invalid partial responses stop the update. A history rollback still needs the original runtime.

On supported Macs, use **Resource Catalog → Installed → Plugins → Import plugin TAR / ZIP** to select a complete workspace ZIP. Review permissions, runtime size and file count before approving both components. Alternatively, import the TAR and choose the matching `runtime` directory using **Import runtime folder** on the launch page. Installation never starts the service automatically. The `desktop.workspace.launch` grant allows sandboxed project writes and program execution. Interactive terminals require the separate `desktop.workspace.terminal` grant. Only approve trusted providers and projects. Opening an inspector entry shows a launch page. Confirm the launch and choose to keep the native tabs or use the provider as the project default. A ready default can handle file links, line numbers and working tree diffs. Restore native tabs to clear the preference. A preference never authorizes a new process.

Independent workspaces may request `desktop.workspace.follow` locally. Select an online conversation and choose **Follow session edits** to start automatic navigation, or **Stop following** to stop. The host sends only file locations from successful single-file edits and writes observed while enabled. Chat messages and tool output stay private. Hiding the workspace, switching conversations or disconnecting stops following.

Register the linked Git worktree as its own local project first. In another conversation column of this window, start its workspace and make it the default for that project. Save edits and finish any pending capture or review. In the original column, open an absolute file link to the linked checkout, inspect the read-only preview and choose **Open in worktree column**. The host checks both projects, Git membership and the file through the node, then sends only a relative path and line to the destination. If there is no unique matching instance or verification fails, the preview stays open. This action never creates a worktree, registers a project or starts a service.

The linked checkout and primary project use separate sandboxes, services and layouts. Git metadata under the main repository is outside the linked checkout’s sandbox, so some Git operations may be unavailable. The host verifies the approved project directory at launch and periodically while running. Removing, replacing or redirecting it can stop the service and lose unsaved edits. Save and stop the workspace before moving or removing a worktree.

On macOS 14 or later, compatible workspaces offer **Sleep when hidden**. This option starts off and applies to the running instance. After at least 45 seconds hidden, the host asks the workspace to check unsaved edits, terminals, runs and debug sessions. If idle, the page leaves the window and WebKit decides when to suspend execution. The main service and language processes keep running. Reopen the same tab to wake it and check save status before switching projects. Permission and service health checks continue while asleep.

In a compatible macOS workspace, select **Resource usage** to sample the main service process about every two seconds. CPU uses 100% per core and can exceed 100% across threads. The host also displays cumulative CPU seconds, resident memory, cumulative disk reads and writes when available, and the size of runtime files staged at launch. A separate total includes the service and its live descendants, such as attached language servers, terminals and tools. The host samples at most 64 processes and shows unavailable on a failed ownership check, process loss during sampling or a sample over budget. Shared memory can count twice. CPU seconds and disk totals can decrease as processes exit. This excludes the WebView, project files and cache storage. **Memory alert** cycles through 2, 4 and 8 GiB, then off. A warning appears at the threshold without stopping processes. Choose **Hide usage** to stop sampling. The host does not send these counters to the plugin or conversation.

On macOS, choose **Separate window** in a compatible workspace to move the current editor out of the inspector. Drag its title bar to another display or resize the window by its edges. Choose **Dock in sidebar** or close the separate window to return. Use **Stop** to end the service. The same page, project and process remain in use. The running instance remembers window placement and fits the window to an available screen after display changes. Switching projects or hiding the workspace dismisses the separate window. Confirmations, review and excerpt controls stay in the owning workbench.

Workspaces with split restoration can remember up to four editor groups, 32 tab positions and 16 distinct regular files. One file may appear in multiple groups. An empty workspace can restore horizontal and vertical splits, the selected file in each group, the active group and pane proportions. Existing files and manual navigation take priority. Oversized layouts fall back to ordinary tabs. Untitled documents, terminals, tasks and diffs are excluded from split restoration.

With `desktop.storage.get` and `desktop.storage.set`, a workspace can remember font size, zoom, font and keyboard preset IDs in the project layout. Layouts exclude custom keystrokes, tool commands and full settings files. Only supported presets are restored. If two windows edit the same old layout, the first write wins and the other window stops saving its layout.

A local workspace may request `desktop.workspace.recovery` separately. It starts off. Each project has four recovery slots. Use **Switch slot** to select a number, then choose **Local recovery…** and confirm the check for that slot. If empty, verify the active path and enable protection. To protect another file, open it and confirm another empty slot. Switching slots closes the preview and leaves other active files protected. The count shows how many slots are active. **Stop recovery** affects the selected slot only.

While visible, the workspace checks each approved UTF-8 file every two seconds. Each file has a 12 KiB JSON limit including its path, original and edits. Hiding the workspace, switching conversations or changing permissions stops all protection. Saving or stopping retains the last verified copy. The next confirmed check of a slot removes a copy at least seven days old. Keep the copy, delete it permanently or approve sending it to the current workspace for preview. Check all slots before upgrading, uninstalling or replacing the project directory. If the original is missing, a compatible workspace can compare edits with the saved original and recover into an untitled copy.

A local workspace can request `desktop.workspace.context` separately. On macOS, a foreground conversation can request `plugins.workspace_context` through Desktop Tools with `{}`. Focus an existing project file. Review the relative path, cursor, selection lines, read-only and unsaved flags in the native prompt and choose **Allow once**. Lines and UTF-16 columns start at 1. No text, other tabs, terminals or drafts are returned. Paths over 512 UTF-8 bytes, hidden files, symlinks, diffs and background conversations are excluded. Cancellation, switching, revocation, timeout or changes during confirmation prevent release. Disable the action separately in Desktop Tools settings.

A local workspace may separately request `desktop.workspace.review`. With layout storage enabled, open and save a project file in an idle online conversation. Select **Record next turn…** and confirm the path. When **Waiting for next turn** appears, you can open another file and select **Add current file…**. Approve up to eight paths individually before sending the task. After a successful turn and access refresh, the host checks each recorded write. Choose **Review in workspace…** beside a file in the latest turn and confirm. Both complete versions must match the tool records. Review one file at a time. A write in another column pauses review for the affected file only. A successful or unconfirmed write invalidates that file’s record. **Keep** records your decision. **Undo** requires native confirmation, a matching digest and read-back. Without matching snapshots only the original diff is available. **Discard all snapshots** clears the remaining records. The host discards them on hide, conversation switch, disconnect or revocation.

Recording also checks other conversation columns in the same window, node, project and working tree for writes to this file. Review pauses during a detected write and resumes on a confirmed failure or cancellation. A successful write stops review and identifies the source conversation locally. Check the file again if the source column closes, switches or disconnects before the outcome is known. Completed decisions stay in effect. This check cannot attribute writes from other windows, unopened sessions, terminals or external editors.

With `desktop.insertDraft` granted, a compatible local workspace supports dragging ordinary project files from its sidebar or separate window to the message field of its owning conversation. Confirm the native preview to append up to 16 relative paths. Hiding, switching, cancelling or revoking access prevents insertion. This action does not send the draft or import attachments.

WorkrPi asks the workspace to clear temporary draft previews when hidden or when switching conversations. Appending to a draft requires approval in the native preview.

Switching tabs keeps the instance alive. Save before stopping, changing projects or uninstalling. WorkrPi periodically checks the running instance. Revocation, safe mode, a policy denial or an unreadable grant stops it at the next check. Unsaved changes may be lost. The built-in editor remains available. Uninstall can also remove a matching runtime. Disabled, revoked or modified copies may need separate cleanup. Remote projects cannot launch local services.

Providers with layout storage permission can restore up to 16 ordinary file paths, the active line and common tool geometry in the current local project. Snapshots exclude unsaved text. To quote code or diagnostics, select a project conversation, click **Quote selection** or **Quote diagnostics**, review the native preview and confirm. Each excerpt is limited to 4,096 UTF-8 bytes. Cancelling, switching conversations or revoking access aborts the request. Nothing is sent automatically. After a failed launch or timeout, reopen the inspector entry to retry with confirmation.

Local plugins can add actions to session rows, tab menus, context details and the composer. Right-click a draft selection to share just that selection with an approved plugin. Workbench search matches plugin results locally. Press Esc or click the close button to dismiss a floating panel.

In Settings → Integrations → Plugin Management, choose Arrange entries by slot. Drag entries within a slot and pin group, pin, hide or reset them. Debug plugin shows registration, grants, mounts and available device worker metrics. Find workspace tasks in Resource Catalog → Downloads. Attachment and queue actions require a click and never send messages automatically. Local event subscriptions last only while the authorized panel stays mounted.

Plugin Management supports 16 named layouts. Review and confirm before importing. Exports contain only entry identifiers, visibility, pinning and order. The debugger shows project worker metrics and the last 12 event types. Background subscriptions need separate grants and can continue after the panel closes. Confirm forms explicitly. Reading a webpage selection requires a separate grant and one click per request.

Look for plugin entries on groups, nodes, saved conversations, read-only previews, file hits, tool snapshots, pending comments, agent choices, tables and diagrams. Historical reads provide an excerpt with a truncation flag. Current file reads need separate permission. Costs and task status depend on available data and refresh time.

Plugins can add actions to the file tree, source editor, message selections, Git diffs and image previews. Check the plugin name before clicking. Granting access to clicked content can share selected text or code, including unsaved edits, with the target panel. Reading image and attachment bytes requires a separate grant. Revoke access in plugin details.

Resource cards show catalog tags. WorkrPi, Desktop or Universal indicates desktop support. Cards marked **No desktop UI** list interfaces only for TUI, Web or mobile. Missing platform tags show **Desktop support unknown**. Check the node platform and version before installing.

1. Open **Settings → Integrations → Resource Catalog → Discover**. Search by type or category and check project and node-wide installations. Choose Install, verify the node, scope, origin and version, then **Trust and Install**. Global resources are available to all projects on that node. Track progress under **Downloads**. Find official skill bundles under **Installed → Skills**.
2. Open **Settings → Integrations → Resource Configuration**. Choose **Project Defaults** for new sessions or expand the project and choose **Conversation Settings** for an existing session. Right-clicking a project or session provides shortcuts.
3. Confirm the target, select one main package, then skills and extensions. Search within a category or browse the catalog and return to finish editing. Save defaults or apply to the idle session. Undo unsaved changes if needed.
4. Open current session capabilities from the session menu or Context. **Show loaded items** lists skills, tools and extensions. Closed hosts may show saved selections only. The local MCP count indicates configuration, not connectivity. **Manage capabilities** changes this session after save and verification. **Restore project defaults** previews counts and resets resources, tool policy and guidance on confirmation. Model, reasoning, defaults and other sessions stay unchanged. Later default changes do not propagate.

For plugins, open **Discover → Plugins** or **Installed → Plugins → Import plugin TAR**. Refresh the list if needed. Review bundled resources, dependencies and panel permissions before confirming. The plugin card and **Downloads** show the archive transfer percentage and byte counts. After confirmation, follow the current installation stage in the preview, catalog or **Downloads**. Select **View details** to reopen the review. Completed jobs remain visible without increasing the active count. Open the panel from its plugin entry and revoke panel permissions in plugin details.

Type `/` at the start of a draft to see plugin commands. Tab completes, Enter or a click runs the selected command. For plugins without custom commands, open the panel with `/plugin-id`, or `/plugin-id panel-id` for multiple panels. Check the plugin name before adding arguments. Templates and plain completions only fill the draft.

In **Settings → Integrations → Plugin Management**, select a plugin’s settings page to configure it. Expand **Entry settings** to show, hide or reorder individual entries. Turning off **Show plugin** hides its interface on this device and preserves its settings, entry preferences and prompt templates. **Go to uninstall** opens **Resource Catalog → Installed → Plugins** with the plugin ID filled in. Check the name, then click **Uninstall** and confirm.

### Use plugin entries

- When a terminal, debug or test entry is enabled for your project, choose **Developer tools → Plugin authoring** in the header. Search by area or slot ID, select a slot, edit the plugin name and check the read-only preview. Copy `plugin.json` after validation. Simulated queries grant no access. Closing the drawer discards edits you have not copied.
- Plugins with native cards can show their titles beside saved messages. Click to expand or close. Sort a table by a column, or switch the pivot grouping and select a group for details. Cards initially show manifest data. With separate permission, open a plugin action on a saved local message to update its card from the companion panel. Hiding the panel, switching sessions or reaching 30 seconds from the gesture restores the default content. Card clicks cannot send messages or approve tool calls.

See the [manifest builder](plugin-authoring-desktop.md), [message cards](plugin-message-cards.md) and [offline plugin examples](plugin-apps.md).

The desktop has 277 top-level slots, including 43 new ones. Enabled plugins appear according to the current project, conversation and view. For missing entries, open **Settings → Integrations → Plugin Management → Debug plugin**. Check registration, action grants and panel loading separately. For **Rendered on demand**, open the corresponding menu, tool details or file.

Plugins can appear in the model picker, provider and agent settings, session tool list, composer context, release browser and workspace commands. With relevant plugins enabled in the current project, choose Developer tools in the workbench header to inspect recorded terminal, debug and test calls. Select output by line and extend with Shift. These views do not launch commands or attach debuggers. Plugins supply coverage information. Select the target again after switching nodes or sessions.

- **Composer** — Expand **Send options** or check **Draft** and **Preflight checks** above the input. Paste and voice entries grant no clipboard or microphone access. If **Dropped files** appears, cancel or choose **Add as attachments** to let the host read the files.
- **Context** — Open a plugin under **Context sources**. Select one item to preview its plain text. Review it before choosing **Confirm and append to draft**. Token counts are plugin estimates. Send the message yourself. Request fresh choices after editing the draft, switching conversations, reconnecting or revoking access.
- **Search** — Press `⌘K` or `Ctrl+K` on Windows or Linux. Choose a plugin action beside a result. If **Locate the selected search result?** appears, check the plugin, node and target before selecting **Locate**. Projects and conversations open. Commands and plugin results receive focus only. After cancellation or expiry, select the result again.
- **Conversations and files** — Look on delegation cards, the **Arguments** tab, failed or running calls, turn changes, questions and completed replies. Filter loaded paths in the file tree. Dropping files on the tree reveals choices without importing files. Source suggestions can follow the current line or selection. Formatting and completion entries appear only for writable files outside a save. They never edit automatically.
- **Nodes and workspace** — Check node status in **Settings → Collaboration**. The local sharing invitation list shows plugin actions for valid grants. Use the header clock for **Recent items and recovery** or open **Review before quitting** voluntarily. Search Settings to find **Plugin search sources**. The host keeps the query private.
- **Temporary access**. Under Installed, choose **View plugin permissions**. Panels limited to local records, settings or encrypted documents can use **Limit to 15 minutes**. This immediately removes persistent grants. Only the current desktop process retains the original access. Exiting the app, entering safe mode or changing any plugin registration ends it early. Each encrypted document operation still requires confirmation. Review the archive again after expiry. Access never renews automatically.
- **Permission timeline**. Connect to the local node, open **Debug plugin** in plugin management and click **Record local panel calls**. Use the plugin in the same window, project and session, then return to the debugger. Recording lasts five minutes and keeps the latest 32 declared desktop panel calls in memory. It shows capability names, relative times, durations and result status. Calls taking 500 ms or longer, including confirmation time, are marked **Slow**. Arguments and result bodies stay out of the timeline. Choose **Stop and clear activity** or close the debugger to erase it.
- **Export diagnostics**. In the local **Debug plugin** view, choose **Export counts and timings…** and select a new file. The JSON contains the event count plus call counts, error counts, total and peak durations in microseconds for available panel, device and project workers. Panel totals cover the latest 32 calls in the current manual recording. Unavailable groups are `null`. The export omits plugin identifiers, paths, event and action names, arguments, logs and content.
- **Plugin panel layout**. Open a center and a bottom plugin panel together. Select **Merge tabs** or **Side by side** on the center tab bar. Use **Stack** to restore the default layout. Narrow windows stack the panes automatically. Merging closes the hidden web view, so save edits before switching tabs. Closing either panel resets the layout.
- **Tray and notifications** — Use the header plug or **Plugin actions and status…** in the macOS menu bar, Windows tray or a compatible Linux tray. Then select an action in the workbench. Use the header bell for notification actions. On macOS and Windows, clicking a system notification can also open that panel.
- **Worker actions** — **Action queued for the project worker** confirms admission only. Check the plugin for the outcome before repeating the action. For failed delivery, check the target and ensure the local project worker has permission, is running and has subscribed. Hiding an entry preserves its permissions.

Interactive panels use WKWebView on macOS, WebView2 Runtime on Windows and WebKitGTK on Linux X11. The text fallback cannot call panel actions when an isolated view is unavailable.

[Desktop outlet reference](work-plugin-outlets.md) · [Plugin specification and SDK](work-plugin-spec.md) · [Mobile components](mobile-plugins.md)

## Connect a computer or phone

On the host, open **Settings → Collaboration**, enable local collaboration, prepare `rpi-node` and restart as prompted. Turn on **Allow WorkrPi Connections**. Check the address and certificate fingerprint on the host.

- **Settings → Collaboration → Connect to Another Computer** offers nearby nodes, manual addresses, recent connections and QR images. Enable **LAN Discovery** on the host for local announcements. Disconnect to keep the recent entry. Removing the node from the sidebar also clears that entry, even offline. Saved passwords and remote data remain.
- On restart, remembered nodes reconnect in the background. Choose **Bind and Reconnect Automatically** for pairing codes and invitations, or **Authorize and Remember Sign-in** for the lifetime of a direct QR session. **This Time Only** keeps the node entry. **Disconnect** pauses automatic reconnection.
- In **Settings → Collaboration → Share This Computer**, click **Share Invitations**, or right-click a local project or conversation in the sidebar. Share all projects, selected projects or selected conversations. Set the invitation lifetime and device access duration. New desktop invitations default to **Read only**. **Read and write** permits messages and tasks. Under **Issued Devices**, edit access or revoke the device.
- Click **Show QR Code** in Collaboration. Scan with WorkrPi, verify the computer and tap **Bind and sign in** for pairing or **Authorize and open** for direct login. Each code works once for up to two minutes. Select **Generate New Code** after expiry.
- Under **Settings → Collaboration → Remote Discovery**, enable **Allow Remote Pairing and Reconnection** and restart when prompted. With a working pairing service, Android and iOS can pair over Wi-Fi or mobile data. The phone saves its device key in secure storage and renews access automatically. Open the computer from **Recent connections** and check the binding ID in **Connection diagnostics**. On the computer, choose **Requirements** before setup, **Bind Device** to display the code or **Manage Devices** to review and revoke access.
- With a paired phone signed in as the owner, right-click the active local node and choose **Device Handoff**. Send a conversation, file location or draft with up to one image, or choose **Receive from Phone…**. Confirm to append a draft, then send it manually. When the conversation is online, choose **Check Conversation Connections** to count paired phones connected at that moment.
- Under **Sign-in and Security → Shared Password**, use **Set Password** or **Change Password**. Saving invalidates existing logins and unused codes immediately. For **Two-Factor Authentication**, scan with an authenticator and enter six digits. This applies to desktop and mobile password logins. QR and Web sign-in remain independent of 2FA.
- **Settings → Collaboration → Browser Access** controls Web access and **Web Trusted Domains** separately. Web uses the same password.

Pause connections to suspend client access. Turning local collaboration off also revokes all remote bindings and disables automatic startup. Local tasks and Web settings remain intact.

## Background operation

Open **Settings → General → Background Mode** in the local workbench on macOS, Windows or Linux. If Allow WorkrPi Connections is on, scan the single-use code in WorkrPi on your phone. With Web access enabled, you can choose **Open Web and Go to Background**. **Go to Background** keeps the local node and tasks running even when remote access is off.

- **Settings → General → Minimize to tray on close** is on by default on macOS and Windows. The minimize button always minimizes normally. Click **×** to keep tasks running in the background and request a system notification. With the switch off, closing the last window checks for unsaved files and quits WorkrPi.
- **macOS** — Choose **Show Workbench** from the menu bar to restore the window, or press `⌘Q` to quit. The menu bar also offers background mode.
- **Windows** — Click the WorkrPi tray icon to restore the window. Right-click it to enter background mode or choose **Quit WorkrPi**. If notifications are blocked, hover over the tray icon to check the background status.
- **Linux** — **Minimize on close** is off by default. Turn it on to minimize the window on close and request a background notification. Restore it from the taskbar or window switcher. Desktops with a compatible tray also offer **Enter Background Mode…** in the WorkrPi menu.

## Updates and troubleshooting

| Symptom | What to check |
| --- | --- |
| Check versions | Settings → About lists app and local host updates separately. New sessions use an updated host immediately. Restart idle sessions to migrate them. |
| Slow downloads | In download network settings, choose `gh-proxy.org` (default), `gh-proxy.com`, direct or a custom HTTPS accelerator. You can also set a proxy. The target node downloads resources. |
| Session still uses the old model | Select the saved model in the RPI composer. The switch waits for the current run to finish. On older nodes, use **Reload Idle Hosts** if needed. |
| Resource installed but missing | Verify node, project scope and the session's resource selection. |
| Unsupported `rpi-node` after launching v0.1.39 from Finder | Quit and launch the bundle's `Contents/MacOS/work-gpui` from your home directory in Terminal. Refresh Collaboration. Check the host path and version in About if it persists. |
| Missing Chinese glyphs on Linux | Install a CJK font such as `fonts-noto-cjk` on Debian or Ubuntu and restart. |

[Agent setup](acp-backends.md) · [Providers](provider-management.md) · [Project and session icons](work-plugin-spec.md#project-and-session-icons) · [Usage dashboard](../../examples/work-plugin-token-usage/README.md) · [Pairing and revocation](node-connection.md) · [Signed updates](automatic-updates.md) · [Platform requirements](../../apps/work-desktop/README.md#build-and-platforms)

## Browse releases and sources

Open Settings → Integrations → Resource Catalog → Installed → Plugins → Browse releases and sources. Choose the official repository, a local directory or a public HTTPS index, then select Load releases. Review a pasted address before saving it. Keep credentials out of links. Custom sources reject redirects. Select a new source if the directory is unavailable. Search filters the local snapshot and combines tags, favorites and update policies. The official listing covers recent releases only.

The default channel shows stable builds. Select Include previews and reload. Check the channel, version, publisher and release notes before selecting Download and review. Both channels can contain the same version. The official badge only verifies the publishing account and archive digest supplied by the designated repository. Treat custom authors, permissions and dependencies as unverified claims. WorkrPi checks the downloaded archive’s ID, version, size, digest and host compatibility. Incompatible packages cannot be installed.

Review permission changes and dependencies before confirming. Definite version, digest and command conflicts block installation. The node still verifies installed resources, shared dependencies and permission to replace native extensions. Each plugin defaults to Manual updates. Check only and Pin installed exclude it from batch updates. Unpin a version before replacing it. Updates never install automatically.

To roll back, select a previous release or import the original TAR. The installed record must contain the same plugin, source lineage, version and digest in its history of up to 16 previous entries. Keep original archives. The host does not retain every old package. Review grants and confirm the rollback separately. No data is migrated automatically. Native resources or shared dependencies can still block the change.

Check installed plugins verifies compatibility, archive digests, panels and grants locally. Export a list to transfer favorites, policies and layout. Preview the differences before importing. Only exact installed versions and digests can restore layout. Missing plugins are listed without installation. Lists exclude secrets, grants, sources, sessions, plugin storage and safe mode. Choose a new file for each export.

Use Safe mode when troubleshooting startup. It pauses workbench commands, panels and project and device workers. Native extensions remain installed on the node. Authorized startup workers can resume when you exit safe mode. Restart project workers manually and confirm the binding. In Plugin management, refresh device worker status, stop or restart from the debugger. Wait for cooldown before refreshing after a failure. A queued click confirms admission only. Do not infer completion or replay it automatically.

### Offline rollback and switching to stable

Open Resource Catalog → Installed → Plugins → Browse releases and sources. Select installed plugins and enable local archive history. History is off by default. Only verified TAR files retired by future upgrades are eligible. Development packages and plugin data are excluded. Limits are three copies per plugin and twelve copies or 128 MiB per device. Older entries are evicted first. Uninstalling or changing source clears the corresponding history.

Use List local archives to review a previous package and its permissions. Pinned, disabled and safe-mode plugins cannot roll back from cache. Turning off history stops retention and review. Individual archives can still be deleted after confirmation.

To switch a preview to a stable release with the same version, include previews and load both releases from the official repository. Review stable release appears only for matched sources, IDs, versions, tags and digests with the preview digest installed. Confirm both digests and the new permissions. If publication evidence is missing, choose a newer version. Normal installation continues to reject different bytes at the same version.

The Plugin management debugger shows progress for authorized project workers. Choose Request cancellation and wait for the receipt. If an action times out, verify its actual outcome before running it again.

### Review editor suggestions

Select source in a local project and use an authorized selection action. Inspect suggestions above the editor and expand details. Choose Review, check the affected files and changes on each page, then choose Apply to Buffers. Saving remains manual. Request fresh suggestions after changing the panel, document or selection.

For single-line diagnostics, choose **Mark issues** to underline the affected source. Choose **Hide marks** or dismiss the suggestions to remove them. Multiline, empty and overlapping alternatives remain in the list. Marking leaves the buffer unchanged.

### Release review and worker limits

The release browser offers publisher pages, collections, a compatibility matrix, risk labels and source advisories. A withdrawn release cannot be downloaded or installed from that market. Select a new destination to export a verified stable archive with its index. Imports still require grant review. Feedback copies a template by default.

Open the debugger in Plugin management. Only approved device workers declaring the matching capabilities offer wake signals, bridge quotas or bounded recovery metrics. Signals carry no conversation or composer content.

### Update checks and mobile requests

In the release browser, open Update checks and project recommendations. Checks are off by default and limited to the chosen source. Read recommendations only after approving the local project. Nothing installs automatically. The local owner can review mobile requests in the release browser. Choose an installation file locally, select grants individually and confirm the archive digest. Remote and restricted sessions cannot approve requests. Configuration transfers cover only selected project or session toggles and choices and require confirmation.
