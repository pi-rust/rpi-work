# WorkrPi plugin archive specification

[Message cards](plugin-message-cards.md) · [Desktop manifest builder](plugin-authoring-desktop.md) · [Workflows](../../crates/foundation/work-plugin-api/sdk/WORKFLOW.md) · [Agent queue](../../crates/foundation/work-plugin-api/sdk/AGENTS-SDK.md)

**English** · [简体中文](work-plugin-spec.zh-CN.md)

A desktop TAR can combine UI contributions, native packages, standalone skills and prebuilt rpi extensions. Bundle the resources or reference exact global installations. UI-only archives can stand alone.

## Quick start

Package the [example](../../examples/work-plugin/plugin.json) from the repository root. Keep `plugin.json` at the archive root.

```sh
COPYFILE_DISABLE=1 tar --format=ustar -cf review-workbench.tar \
  -C examples/work-plugin plugin.json resources
```

Open **Settings → Integrations → Resource Catalog → Installed → Plugins**. Choose **Import plugin TAR**, verify ID, version, scope and SHA-256, then **Trust and Install**. Try `/plan-review` in any desktop conversation. Edit the inserted draft before sending. Select native resources explicitly in Resource Configuration on the local node.

Export TAR from the installed plugin card to save the original bytes. Import and confirm permissions separately on each device. Settings, grants and sessions remain local. Reimport the identical TAR before exporting older records without archive bytes.

## Command-line installation

Extract `rpi-work-cli-*` for your platform and put `rpi-work` (`rpi-work.exe` on Windows) on PATH. Alternatively run `cargo install --locked --path apps/work-cli --bin rpi-work`. CLI and desktop share a device registry.

```sh
rpi-work search review
rpi-work install review-workbench
rpi-work install ./review-workbench.tar
rpi-work list
rpi-work update review-workbench
rpi-work update --all
rpi-work remove review-workbench
```

Install, update and remove accept unique short names. Installing from a TAR or selected source trusts its bundled native code. Native resources or dependencies require local rpi. Exit any desktop or headless owner using that data directory before CLI installation or update. The CLI starts the local owner temporarily. Queries, removal and UI-only plugins without native dependencies work directly. Desktop reloads registration on window activation.

Updates reuse the saved catalog. `update --all` skips TAR-only installations. Associate one with `update ID --source …` or install a higher-version TAR. Updates preserve enabled state. CLI removal keeps global resources. The same plugin can upgrade its exclusive prebuilt extensions.

### Release sources and CDN

```sh
rpi-work install review-workbench --source cdn
rpi-work update review-workbench --source github
rpi-work search --source https://mirror.example/plugins/plugin-index.json
```

Default index is `https://github.com/pi-rust/rpi-plugins/releases/latest/download/plugin-index.json`. Override with `RPI_WORK_PLUGIN_INDEX_URL`. The CDN uses `https://assets.bigfisharc.cn/rpi-plugins/releases/latest/download/plugin-index.json` or `RPI_WORK_PLUGIN_CDN_INDEX_URL`. `--source github` selects the official GitHub catalog. Verified source changes persist for updates.

Discover → Plugins combines `/api/packages?type=plugin`, paged stable releases and the legacy index (CDN first, GitHub fallback). Partial failures leave verified entries available with a warning. Only verified releases offer installation. Downloads pin each version and check size, digest and manifest, retrying the same GitHub release after CDN failure.

Third-party HTTPS indexes contain `schemaVersion: 1` and a `plugins` array with `id`, `version`, byte `size` and lowercase hex `sha256`. Without `releaseTag`, serve `<id>-<version>.tar` beside the index. Official tags select immutable paths. Clients verify identity, version and Work compatibility before installation.

CLI `search`, `install` and `update` accept schema 2 directories. Pass an absolute directory path or a public HTTPS address ending in `/plugin-index.json` to `--source`. The highest stable release per plugin is selected. Archive and host compatibility checks still apply. Verification failures stop the operation. Custom HTTPS directories reject redirects. Local registrations retain an opaque source identifier. Supply the directory again for an update, or select the same directory in the desktop release browser. Unavailable sources never fall back to the official repository. A pin prevents replacing an installed archive through any install command, including a direct TAR import. Unpin in the release browser before updating.

## Archive and manifest

Use uncompressed POSIX ustar, preferably `<id>-<version>.tar`. Limit archives to 32 MiB and 512 records, with UTF-8 JSON `plugin.json` up to 64 KiB. Directory entries are optional. Every other file belongs to a declared resource or panel. Use slash-separated paths up to 12 levels and 160 bytes. Each segment permits ASCII letters, digits, dots, underscores and hyphens up to 96 bytes. Reject leading/trailing dots, Windows reserved names, absolute paths, backslashes, traversal, case conflicts, duplicates, empty directories, links, special entries, PAX/GNU headers and concatenated archives. Installation ignores TAR mode metadata.

| Field | Version 1 requirements |
| --- | --- |
| `schemaVersion` | Integer 1 |
| `id` | Stable ID up to 64 bytes such as `review-workbench` or `studio.review`. Dot-separated segments start with a lowercase letter, contain lowercase letters, digits or hyphens and end in a letter or digit. |
| `version` | SemVer. Keep identical bytes for each ID/version pair. |
| `name` | Nonempty single line up to 120 UTF-8 bytes |
| `engines.work` | Tested Cargo SemVer requirement up to 128 bytes, e.g. `">=0.1.34, <0.2.0"` |
| `resources` | Up to 16 installed in order |
| `contributions` | Up to 8 rendered by desktop |

Provide at least one resource or contribution. Unknown fields, types and incompatible host versions fail import.

## Native resources

Declare `kind` (`package`, `skill` or `extension`), `name` (unique per kind, ID segment syntax and native restrictions, ≤64 bytes), exact native SemVer `version` and `source`. Resource versions are independent of plugin releases.

- `bundled` uses a directory `path` under `resources/`. Packages use native `prompts/`, `skills/` and `themes/`. Standalone `SKILL.md` needs a matching YAML name and nonempty description up to 1024 characters. Limit skills to 128 files and 1 MiB including 64 KiB for SKILL.md.
- `prebuilt` extensions use `targets` keyed by `macos`, `windows` or `linux` plus `-aarch64` or `-x86_64`. Supply the local target's .dylib, .dll or .so under `resources/`. Authors verify ABI and dependencies.
- `global` requires `sha256` matching the installed kind, name, version and `observed.sha256`. Managed resources also require `recordedDigest` to match actual content.

Add this prebuilt entry to `resources` and copy the binaries to the corresponding paths.

```json
{
  "kind": "extension",
  "name": "review-helper",
  "version": "1.0.0",
  "source": {
    "type": "prebuilt",
    "targets": {
      "macos-aarch64": "resources/native/review-helper.dylib",
      "windows-x86_64": "resources/native/review-helper.dll"
    }
  }
}
```

Run `rpi package list --scope global`, `rpi skill list --scope global` or `rpi extension list --scope global` under the desktop's `RPI_CODING_AGENT_DIR`. Use the catalog digest (64 lowercase hex characters) for global references. Missing versions and mismatched digests cause conflicts. [Native resources](native-resource-authoring.md)

## UI contributions

Use stable IDs unique within the plugin, up to 64 bytes with ID segment syntax. Titles and labels are nonempty single lines. Text may span lines.

- `promptTemplate` provides `command` without slash (≤24 bytes), `label` (≤120 bytes) and `text` (≤4096 bytes). Selecting it fills a draft. Built-in and native commands take precedence. Registration checks conflicts.
- `settingsPanel` provides a title (≤120 bytes) and 1–8 read-only `fields` with `label` (≤120 bytes) and `text` (≤2048 bytes). GPUI renders version 1 as plain text. [Component bundles](../architecture/component-composition.md)

## Installation, reuse and upgrades

Desktop update discovery checks the origin, version and ID of installed plugins, then downloads candidate archives and verifies the index digest, host version and panel capabilities. At most two checks run concurrently within a 15-second batch deadline. Only verified updates count toward bulk updates. Use **Check compatibility** in the official catalog to check an unverified candidate manually. Discovery does not run, install or authorize the plugin. Installation preview verifies the archive again.

[Panel SDK, capability discovery and tool receipts](../../crates/foundation/work-plugin-api/sdk/README.md)

Registration applies across windows on this device, including remote views. Native installation targets its local node. Desktop transfers the previewed bytes privately. The node rechecks the archive and globals. Reuse bundled items only with matching origin, version and content. Use global references for other sources.

Native items commit individually. Earlier confirmed installations survive failure. Reimport the same archive to verify and continue. Registration waits for readback. Native libraries run with process privileges. Session configuration determines loading and execution.

Higher versions preserve enabled state and failures keep the old registration. Older review IDs migrate to `review-workbench`. Desktop and CLI can upgrade a `prebuilt` extension after checking the previous TAR digest, platform build, installed version, source and content. References from other plugins (including disabled plugins), project defaults or sessions block replacement. Downgrades are blocked. Global references, skills and packages still require an exact match.

Increment release versions. For locally imported TARs with rebuilt extensions, select **Review Reinstall** and check the archive hash and panel permissions before confirming. Published versions remain immutable.

Removal keeps global resources by default and retains hashes identifying verified exclusive extensions for later upgrades. With the local node available, **Also Remove Exclusive Extensions** requests cleanup after unregistering. Shared or unverifiable extensions remain installed. If an older desktop already removed the registration, import the original TAR before upgrading or select **View installed extensions** to review version, origin and references before manual removal.

Legacy `gpui-plugins` manifests remain visible. Compare archive hashes through a trusted publisher channel.

[Contract](../../crates/foundation/work-plugin-api/src/lib.rs) · [Desktop registry](../../apps/work-desktop/src/plugins/mod.rs) · [Plugin page](../../apps/work-desktop/src/plugins/page.rs) · [Storage](../../crates/host/work-host/src/plugins/store.rs) · [Private routes](../../crates/transport/work-node-service/src/routes.rs) · [Installer](../../crates/node/work-node-runtime/src/workspace/resources/plugin_install.rs)

## Version 2 native dependencies

Declare up to 16 top-level `dependencies` with exact kind and name, Cargo SemVer range and optional `sha256` from `observed.sha256`. Dependency-only archives are valid.

```json
{
  "dependencies": [
    { "kind": "extension", "name": "review-helper", "version": ">=1.2, <2.0" },
    { "kind": "skill", "name": "review-checklist", "version": "^1.0" },
    { "kind": "package", "name": "review-kit", "version": "=2.4.1" }
  ]
}
```

Matching archive resources can satisfy version ranges. A digest-pinned dependency also in resources must use a global reference with that hash. External dependencies come from the local global catalog. Managed records need matching content. Legacy installs need readable versions and pinned digests. The desktop review and installed list display the plugin version, `engines.work` and current WorkrPi version.

Desktop and CLI check the host range and panel capabilities before installation. After approval, they reuse verified global resources and fetch missing compatible prebuilt releases from the official catalog. Extensions come from `pi-rust/rpi-extension` and packages from `pi-rust/rpi-package`. Bundle a skill with the plugin or specify a collection such as `"bundle": "rpi-skills-rpi"` on a `skill` dependency. WorkrPi selects just `skills/<name>` from the matching `pi-rust/rpi-skills` release. Standalone external skills without a collection must already be installed. Set `engines.work` to require a host that understands any new fields.

Conflicting global resources, digest mismatches and incompatible current catalog versions block installation. WorkrPi stages downloads before making changes and checks installed resources again before registering the plugin. After a failure the node checks confirmed writes in reverse order. Only verifiable, exclusive and reversible changes qualify for compensation. Review the [installation receipt](plugin-transactions.md) and observed state before any retry. Never replay a write with an unknown outcome. Select resources separately for each project or session.

## Project and session icons

Version 2 `navigationIcons` may specify `{"project":"blocks","session":"git-branch"}`. Both are optional manual choices in the icon menu. Packages may put the same fields in a root `workrpi-icons.json` up to 4 KiB. Device choices override the project's default or session's saved main package. Follow the main package to clear an override. Missing or invalid values fall back to folder and chat icons.

Allowed values are `folder`, `message-circle`, `blocks`, `code-xml`, `database`, `file-text`, `git-branch`, `globe`, `goal`, `list-checks`, `terminal` and `layers`.

## Version 2 desktop slots

The [desktop outlet tables](work-plugin-outlets.md) and the tables below cover all 277 top-level slots. Rows 132–174 add 43 slots to the previous 234. Check the target host with `plugins.slots` and use a compatible installer. Older grants never expand automatically. [Mobile components](mobile-plugins.md) require a separate bundle manifest and individual grants. Desktop slot declarations do not create mobile entries.

| Outlet rows | Required scope | Slots | Accept `component` |
| --- | --- | --- | --- |
| 82–89 · Composer | `project` or `session` | 8 | 3 |
| 90–101 · Execution and replies | `session` | 12 | 6 |
| 102–113 · Files and source | `project` | 12 | 8 |
| 114–121 · Nodes and collaboration | `device` | 8 | 5 |
| 122–131 · System and workspace | `device` | 10 | 6 |

For these 50 entries, `.menu` and `.actions` require an action. Other entries may display a label alone. All 50 accept authorized live updates. `showIf` may use `hasDraft` and `hasSelection` on the eight composer entries and `fileExtension` on the seven `editor.*` entries. Conditions reveal no text. The editor can supply path and line keys. It does not provide a language server or apply edits. Tray and notification gestures open host UI for a second click. Startup and shutdown entries have no power to launch processes or block quitting.

Use a compatible CLI and desktop. Mix up to 32 `promptTemplate`, `settingsPanel` and `ui` contributions.

```sh
COPYFILE_DISABLE=1 tar --format=ustar -cf review-workbench-ui.tar \
  -C examples/work-plugin-ui plugin.json
```

Install with `rpi-work install ./review-workbench-ui.tar` or import in the desktop plugin list. Select a project and open the review checklist from Home or the sidebar. Copy a message or append a request to a draft. Settings control turn cards and footer metrics. [Manifest](../../examples/work-plugin-ui/plugin.json)

| Slot | Behavior |
| --- | --- |
| `conversation.subagent.tree` | Subagent tree (session) |
| `conversation.plan.actions` | Plan actions (session) |
| `conversation.goal.status` | Goal status (session) |
| `conversation.todo.actions` | To-do actions (session) |
| `conversation.artifact.actions` | Assistant attachments or changed files (session) |
| `composer.attachment.actions` | Pending attachment menu (project / session) |
| `composer.draft.status` | Committed draft counts (project / session) |
| `composer.context.items` | Open context picker (project / session) |
| `composer.queue.actions` | Pending queue row (session) |
| `editor.diagnostics` | Editor diagnostics (project) |
| `editor.code.actions` | Code actions (project) |
| `editor.preview.providers` | Custom preview entry (project) |
| `git.review.sections` | Change review (project) |
| `git.commit.actions` | Commit form actions (project) |
| `workspace.tasks.items` | Workspace task cards (UI) |
| `workspace.tasks.actions` | Task controls (UI) |
| `plugin.detail.sections` | Own plugin detail sections (UI) |
| `plugin.detail.actions` | Own plugin detail actions (UI) |
| `session.row.decorations` | Local session row badges, filterable by pin or run state (session) |
| `session.row.actions` | Hover actions on the targeted local session row (session) |
| `session.tab.menu` | Local conversation tab menu (session) |
| `session.context.sections` | Metrics and actions in local session context details (session) |
| `session.create.actions` | Panel or settings entry beside New Conversation (device / project / sessionMaybe) |
| `composer.selection.actions` | Context menu on a committed draft selection (project / session) |
| `composer.context.menu` | Composer menu, including an empty draft (project / session) |
| `composer.above` | Hint or action above the composer (UI) |
| `conversation.tool.actions` | Tool card action with optional exact tool filter (session) |
| `conversation.turn.summary` | Counts and actions for a completed turn (session) |
| `workspace.floating.panel` | Floating panel that leaves the chat width unchanged (panel) |
| `workspace.search.providers` | Local candidates for workbench search (project / session) |
| `workspace.center.tabs` | Center workspace tab (panel) |
| `workspace.editor.tabs` | Editor tab in Files (panel) |
| `workspace.bottom.panels` | Collapsible bottom panel (panel) |
| `command.palette` | Searchable command with an action (action) |
| `command.shortcuts` | Shortcut with mod-shift- and one lowercase letter. Built-in commands take precedence (action) |
| `context.menu` | Message plugin menu, supports copying the whole message (session) |
| `conversation.message.renderer` | Add a template card beside a user or assistant message (session) |
| `conversation.tool.renderer` | Add a template card for a completed or failed tool by name (session) |
| `conversation.input.activity` | Visible when the draft has content (UI) |
| `conversation.header.actions` | Conversation title bar action (action) |
| `conversation.statusbar` | Conversation composer status (session) |
| `statusbar.items` | Workbench status item (UI) |
| `notification.provider` | Action next to a transient notice. The notice text remains private (action) |
| `file.tree.menu` | File or directory context menu (project) |
| `file.tree.actions` | File or directory row hover actions (project) |
| `file.tree.decorations` | File or directory decorations (project) |
| `editor.toolbar` | Active source editor toolbar (project) |
| `editor.context.menu` | Source editor context menu (project) |
| `editor.selection.actions` | Toolbar action on selected source with UTF-8 byte offsets (project) |
| `editor.tab.menu` | Source tab context menu (project) |
| `conversation.selection.actions` | Context menu on selected message text (session) |
| `conversation.message.header` | Above a user or assistant message (session) |
| `conversation.message.footer` | Below a user or assistant message (session) |
| `conversation.message.decorations` | Message decoration (session) |
| `conversation.activity.summary` | Compact action or badge on a collapsed tool group (session) |
| `conversation.empty` | Empty conversation prompt (UI) |
| `git.toolbar` | Git and Changes toolbar (project) |
| `git.file.menu` | Changed file menu (project) |
| `git.diff.actions` | Diff path, staged state and optional hunk index (project) |
| `attachment.actions` | Message attachment actions (project / session) |
| `image.viewer.actions` | Image viewer toolbar (project / session) |
| `markdown.preview.actions` | Project Markdown preview actions (project / session) |
| `markdown.code.actions` | Code block actions in assistant replies (project / session) |
| `home.cards` | Home and project welcome cards |
| `project.create.actions` | Optional action in local project registration. Requires `project` scope and `openPanel`. |
| `project.tree.actions` | Action in the expanded current local project. Requires `project` scope and `openPanel`. |
| `project.row.menu` | Project context and ⋯ menus below New Conversation. Requires `project` scope and `openPanel`. |
| `sidebar.entries` | Navigation action. Requires `action`. |
| `sidebar.footer.actions` | Sidebar footer action. Requires `action`. |
| `sidebar.rail.actions` | Far-left rail. Set `icon` to `clock`, `chartColumn` or `workflow`. Hover to see `title` and click to run `openPanel` or `openSettings`. |
| `conversation.message.actions` | Session message menu, requires an action |
| `conversation.turn.after` | Card after a turn (session) |
| `conversation.tool.result` | Card below a tool result. Requires `session` and an exact `tool` name. |
| `inspector.tabs` | Right pane tabs. Click × to close a tab. Reopen it from the ⋯ menu or with `openPanel`. |
| `sidebar.tabs` | Open a left column via `openPanel` from `sidebar.rail.actions`. Click the icon again or press Esc in the workbench to close it. |
| `browser.toolbar` | Browser toolbar. Requires an icon and `openPanel` targeting an owned panel. |
| `browser.menu` | Browser menu. Use `openPanel` targeting an owned panel. |
| `inspector.menu` | Right pane menu with pinning |
| `composer.actions` | Composer toolbar. Requires `action`. |
| `composer.controls` | Composer controls to open a panel or append to a draft |
| `composer.footer.items` | Composer footer. Metrics require `session`. |
| `composer.commands` | Use `title` for the slash command and `text` for its description. Supports `icon`, `scope`, `order`, `when` and the actions `openPanel`, `openSettings` and `runCommand`. |
| `composer.completions` | Set `title` to the token and `text` to an optional description. Supports `scope`, `order` and `when`. |
| `settings.menu.items` | Settings navigation action |
| `settings.sections` | Searchable settings with toggle and choice fields |
| `session.row.menu` | Menu bound to the selected conversation row |
| `session.title.view` | View menu in the conversation header. Allows `sessionMaybe`. |
| `markdown.code.block` | Native code rendering can be wrapped or replaced through the `markdown-code-block` host slot. |
| `markdown.code.after` | Content below a code block. Use `tool` to match its language. |
| `nested.components` | Reusable child components |

When the center and bottom panels are both open, users can stack them, split them side by side or merge their tabs. Placement does not change declared slots, bindings or grants. Only the visible document survives a merge. Returning to a hidden tab creates a new instance. Discard replies to the old port and never resubmit unconfirmed operations automatically.

Use `browser.toolbar` and `browser.menu` to open a panel bound to the visible page. See the [browser capability reference](browser-automation.md) and [read-only example](../../examples/work-plugin-browser-reader/plugin.json).

Each UI item needs `id`, `slot` and `title`. Scope defaults to `device` and supports `project`, `session` or `sessionMaybe`. The last allows empty binding and keeps its first session instance. Later binding changes remount the panel. Lower `order` sorts first (default 0). Hide or reorder items in plugin settings.

Render plain `text` and optional `metric` (`inputTokens`, `outputTokens`, `contextPercent`, `ttftMs`, `tps`, `tpm`, `reasoningTokens`). Missing metrics require other visible content. Actions `openPanel` and `openSettings` target in-scope contributions in the same plugin. `insertDraft` and `copyText` use text. `copyMessage` is limited to the selected message menu.

A toggle needs ID, label and Boolean default. A choice needs nonempty options containing the string default. Use `when: {"section":"prefs","field":"enabled","equals":true}` for visibility. Values are device-local by plugin, section and field. `onboarding.text` explains setup and `onboarding.settings` links to a device section. Dismissal persists. After first v2 install, `gpui-plugin-archives-v2.json` becomes authoritative. Older clients retain their separate snapshot.

Closing an `inspector.tabs` tab affects only the current workbench. Closing the active tab releases its panel and returns to the previous workbench tab. Closing another tab keeps the current panel active. The plugin stays enabled and retains its settings and permissions. The desktop provides the close button automatically.

### Instance updates, search references and correlated activity

These 13 entries include group, node and preview actions. Require a host and installer with this feature set in `>=0.1.94, <0.2.0`. `session.row.decorations` also accepts `device`. Cross-row updates remain limited to visible sessions in the current local project. Nodes and saved previews use opaque keys. Preview actions never implicitly connect or select a conversation.

| Slot | Location | Scope |
|---|---|---|
| `project.group.menu` | Project-group menu | `device` |
| `project.group.decorations` | Project-group badges | `device` |
| `node.row.actions` | Node actions | `device` |
| `node.status.items` | Node status | `device` |
| `session.saved.row.actions` | Saved conversation actions | `project / device` |
| `session.preview.actions` | Conversation preview actions | `project / device` |
| `file.search.result.actions` | File search result actions | `project` |
| `conversation.tool.file.actions` | Tool file actions | `project` |
| `conversation.tool.snapshot.actions` | Read snapshot actions | `project` |
| `composer.feedback.actions` | Feedback actions | `project / session` |
| `composer.agent.actions` | Agent picker actions | `project / session` |
| `document.table.actions` | Table preview actions | `project / session` |
| `markdown.diagram.actions` | Diagram actions | `session` |

**Incremental publication**. Request `desktop.patchUiItems`, `desktop.removeUiItems` and `desktop.clearUiItems` separately as needed. Project scripts use the corresponding `background.host.*` grants. Start at revision 0 per instance, passing the latest `revision` as `expectedRevision`. Successful changes advance by one. Invalid batches preserve the previous state. Patch and remove accept 1–32 entries keyed by `{id,instance?}`. Clear accepts only the revision. The `{count,revision}` response counts written or actually removed items. Existing `desktop.setUiItems` keeps its full replacement behavior and return format, also advancing the revision. Each publisher is limited to 256 entries, 64 search hits and 256 KiB in total. Each request is still limited to 16 KiB. Discard old responses on rebinding, remounting or revocation.

```js
const {revision} = await work.call('patch', {expectedRevision:0, items:[{id:'cost',instance:rowId,label:'120 tokens'}]})
await work.call('remove', {expectedRevision:revision, items:[{id:'cost',instance:rowId}]})
```

Device panels can separately request `desktop.listUiGroups` with `localOnly:true`. Pass `{}` for `{nodeId,sessionIds,groups:[{id,sessionIds}],truncated}`. The host supplies visible conversation IDs for the current local project and local groups without titles, directories or messages. When limits are exceeded, `truncated:true` and empty lists prevent partial totals.

**Gestures**. `file.search.result.actions` and `conversation.tool.file.actions` provide a project-relative path in `outlet.instance`. A `conversation.tool.snapshot.actions` invocation supplies `{kind:'toolSnapshot',path,text,truncated}` from a verified historical tool read, up to 16 KiB. It never grants current disk access or write permission. For `workspace.search.result.actions`, claim the opaque `context.instance` using `desktop.takeUiAction`. Pass `{reference:instance}` to the separately granted `desktop.takeSearchResult` to receive `{kind}` once, with `session`, `project`, `command` or `plugin`. A missing, expired or invalidated reference returns `null`. Reconnecting and reopening search invalidate references. Lifetime is at most 30 seconds. No title, query, remote ID or command execution is supplied.

**Correlated activity**. Grant local `desktop.observeCorrelated` or `background.host.observeCorrelated` separately. Use `{subscribe:true}` to replace this instance’s lifecycle subscription or `false` to cancel. Only verified events include random `turnId`, `toolId` or `subagentId` fields. Authorized job receipts for this plugin may generate `job.status` with `jobId` and `status`. Correlation keys expire within five minutes and grant no access. Existing subscriptions keep their original type and sequence fields. Project scripts can request `background.host.schedules.summary` separately for `ctx.call('desktop.schedules.summary',{})`. Only counts, the next scheduled time and the latest completion status are returned for the local project. Stop updating on an unsupported node.

### Query a publication, locate a result or offer context

Declare each capability separately under `actions` in `panels/component.json`. Use the declared action ID in `work.call`. These actions are optional and require user grants. On a host that lacks an action, leave the feature unavailable.

- **Publication revision** — Map `revision` to `desktop.getUiRevision` and call `await work.call('revision', {})`. A local project worker needs its own `background.host.getUiRevision` for `await ctx.call('desktop.getUiRevision', {})`. Each returns `{revision,count}` for that publisher alone. The count covers current entries in this navigation. No contents are returned. After a full replacement or a stale version error, read the revision again and reconcile the intended changes before supplying `expectedRevision`. A read grants no write access.
- **Search location** — For `workspace.search.result.actions`, claim the click using `desktop.takeUiAction`. Within the original 30 seconds, use `context.instance` once, either to read the kind with `desktop.takeSearchResult` or to request a native prompt with the separately granted `desktop.locateSearchResult` and `{reference:instance}`. The latter returns `{accepted:true}` when the prompt is presented. The panel never receives the decision. Only after confirmation and fresh checks can the host select a conversation, open a project welcome page or focus a command or plugin result. Focus never executes an action. Cancellation consumes the attempt. Expiry, a new search, remounting, connection changes and revocation invalidate pending requests.
- **Context preview** — Map `offer` to `desktop.offerContext`. The same plugin needs a visible `composer.context.providers` entry with the panel’s binding and an online conversation with prompt access. Wait for composition, attachment loading and submission to finish. A new offer replaces the previous list. The host returns `{offered:n}` without reading the draft back to the plugin. Only selecting one item, previewing it and confirming appends plain text. The host rechecks the draft, session, connection, registration and grants. Nothing is sent automatically.

```js
await work.call('offer', {items:[{id:'checks', title:'Review checklist', text:'Check the tests.'}]})
```

Send 1–16 items. Each unique `id` uses 1–64 ASCII letters, digits or `-_:.`. A single-line `title` allows 160 UTF-8 bytes and `text` allows 8 KiB. Both must contain non-whitespace text. The combined IDs, titles and texts allow 32 KiB, subject to the bridge’s 16 KiB argument limit. Optional `tokens` is an unsigned 32-bit estimate. Unknown fields, bidirectional control characters and other control characters are rejected except for tab, CR and LF in `text`.

### Additional workbench outlets, conditions and instances

[131 outlets and walkthrough](work-plugin-outlets.md) · [Example plugin](../../examples/work-plugin-outlets/plugin.json)

The desktop supports 277 top-level slots and 21 component kinds. Check `plugins.slots` for the 83 slots accepting `component`. Set `engines.work` to `>=0.1.94, <0.2.0` for these additions. Existing manifests and grants retain their previous scope.

- Combine `showIf` rules with `{"kind":"and","rules":[...]}`, `{"kind":"or","rules":[...]}` and `{"kind":"not","rule":...}`. Each group accepts 1–8 rules. The root has depth 0, maximum depth is 4 and the tree is limited to 32 nodes. All predicates must apply to the slot. Visibility never grants access.
- Each `desktop.setUiItems` item accepts an optional `instance`, for example `{"id":"cost","instance":"session-42","label":"120 tokens"}`. Use a host target identifier of at most 1024 UTF-8 bytes. ID and instance must be unique together. Exact matches precede defaults. Panels take precedence at the same specificity. Cross-row updates apply only to visible sessions in the same local project. Private model names are omitted. Search candidates accept `category` (64 bytes) and `icon` (`clock`, `workflow`, `chartColumn`). Search queries stay local.
- The new `metric`, `sparkline`, `chart`, `timeline`, `empty` and `alert` components support live data. Charts take up to 96 values. Declare `tabs`, `segmented`, `input`, `select`, `checkbox` and `form` statically. A user confirmation delivers fields once to the same plugin’s target panel. Never enter credentials.
- Local project workers request `background.host.observeLifecycle` and `background.host.receiveUiAction` independently. Once the user starts the worker, call `ctx.call('desktop.observeLifecycle',{subscribe:true})` or `ctx.call('desktop.receiveUiAction',{subscribe:true})`. Listen for `lifecycle` or `uiAction` using `ctx.onEvent`. Pass `false` to unsubscribe. `{"type":"runWorker"}` is limited to non-browser `project` and `session` outlets other than `conversation.tool.snapshot.actions`. It sends `{action,slot,instance}` without form values or message content. Closing a panel leaves the worker available. Stopping it, revocation or changing node, session or project invalidates delivery. Each worker admits one click at a time with a 100 ms cooldown.
- Browser outlets open the right inspector with `openPanel`. Declare `desktop.browser.selection` with `localOnly:true` separately. Call with `{}` once within 30 seconds of opening from `browser.selection.actions`. Only selected visible text from the same active tab and origin is eligible. An empty selection, expired gesture, changed target or missing permission fails closed. Editable, hidden and form contents are excluded. Ordinary page reads do not grant selection access.

### Workbench components and events

The [workbench observer](../../examples/work-plugin-workbench/plugin.json) demonstrates 18 outlets for host and installer `>=0.1.94, <0.2.0`. Existing manifests retain their behavior and permissions. Entries marked `component` by `plugins.slots` accept native content.

```json
{"type":"ui","slot":"workspace.tasks.items","scope":"project","id":"watch","title":"Project monitor","component":{"kind":"badge","label":"Waiting"}}
```

Use `label` for `badge`, an observed integer `percent` from 0 to 100 for `progress`, string `items` for `list` and preorder `{depth,label}` items for `tree`. Depth starts at 0, increases by at most one per step and is capped at 4. A `table` takes up to 5 `columns` and matching `rows`. Lists, trees and tables support up to 24 rows and 160 UTF-8 bytes per cell. A `disclosure` takes a `summary` and a `body` of up to 2048 bytes. For `buttons`, declare up to 5 `{label,target}` items linking to inspector or workspace panels in the same plugin and scope. Only the manifest can declare buttons. Other components can be replaced in a `desktop.setUiItems` batch. Omitting a component restores the static content.

Delegation, plan and to-do actions reuse `tool`. Goal notices use `message` with `role: goal`. Artifact actions target an assistant `message` or a `turn` with file changes. `draftAttachment` contains only a name and zero-based index. `queueItem` identifies the kind of action only. The host rechecks the session, attachment and queue item before delivery. The context picker requires a click and never inserts or sends text automatically. Editor actions receive an `editor` relative path. Reading the file requires separate permission. Git actions receive only the `git` kind and never commit changes automatically. Task and detail actions can open panels or settings.

Request `desktop.observeLifecycle` separately in an interactive panel, preferably with `localOnly: true`. Call `await work.call('events', {subscribe:true})` using the declared action ID `events` to receive `{subscribed:true}`. Pass `false` to unsubscribe. The local host sends `hostState` with field `lifecycle` and value `{events:[{seq,kind}],dropped}`. A batch holds up to 64 events, dropping the oldest on overflow. Sequence numbers start at 1 per subscription. Navigation discards pending events. Unmounting, revocation or changing connection invalidates the subscription. Messages, paths, arguments and results stay private.

The event kinds are `session.opened`, `session.closed`, `session.archived`, `session.modelChanged`, `project.opened`, `turn.started`, `turn.completed`, `turn.failed`, `turn.stopped`, `tool.started`, `tool.completed`, `context.compacted`, `file.saved`, `git.changed` and `workspace.idle`. Turn boundaries follow the selected agent run and settlement. Tool completion signals termination regardless of outcome. Idle means no other visible session is running at settlement. Model and Git notifications reflect observed changes. File notifications require a confirmed editor save. These events support UI updates and can have gaps.

### Sessions, search and live items

The [quick tools example](../../examples/work-plugin-quick-tools/plugin.json) covers the 12 additions and requires host and installer `>=0.1.94`. One floating panel can be open per workbench. Close it with Esc or the close button. The host suspends native surfaces that could cover it. Local session row and tab actions select the clicked session first. The built-in New Conversation action stays available.

For `runAction`, `session` carries the target session ID. `composer` contains no draft text. `draftSelection` carries the selected text, UTF-8 byte offsets and revision, up to 16 KiB. IME composition suppresses selection actions. Changes to the range or revision invalidate the request. `tool` contains only `callId`, `name` and `status`. `turn` reports the final `row`, `calls`, `failed` and changed `files` counts. `search` provides only the selected result `id`, defaulting to the contribution ID for static results.

A compatible contribution can combine `showIf` with the existing `when` toggle. Set `kind` to `sessionPinned`, `sessionRunning`, `hasDraft`, `hasSelection` or `toolFailed`, or supply `{"kind":"model","id":"demo"}` or `{"kind":"fileExtension","extension":"rs"}`. Use session predicates with session-scoped live items, draft predicates with composer entries and failure predicates with tool actions. Extension filters match files, editors and diff actions. Display predicates grant no access.

With a separate `desktop.setUiItems` grant, an interactive panel can replace its own same-scope presentation in one batch. Look for `liveItems` in `plugins.slots`. Each batch holds up to 32 items and 64 search candidates. Pass `items: []` to clear. Labels and titles allow 120 UTF-8 bytes, details 240. `visible` defaults to true. Session rows and existing composer icons support `clock`, `workflow` and `chartColumn`. Invalid batches preserve previous values. Unmounting, revocation or a binding change retires prior updates.

For updates while the panel is closed, request `background.host.setUiItems` separately for the project worker. Once the user starts it on the local project, call `await ctx.call('desktop.setUiItems', {items: [{id: 'watch', label: 'Watching'}]})`. A worker can only update its own declared `project` or `session` entries in the current context. Panel and worker batches replace their own values independently. Panel values take precedence for the same entry. Stopping the worker, revoking permission or changing session, project or node retires the worker publication. This permission cannot claim panel actions, read drafts or access search terms.

```js
await work.call('publish', {items: [
  {id: 'tip', label: 'Right-click to count', visible: true},
  {id: 'help', results: [{id: 'selection', title: 'Selection help'}]}
]})
```

Opening workbench search takes a local snapshot and shows up to 32 matching plugin results. Command-only searches starting with `>` exclude these results. Plugins receive no query text and cannot change manifest action targets. **More plugin actions** holds overflow beyond three toolbar items, two regular context actions or one compact badge.

### Click actions and diagnostics

[Selection counter example](../../examples/work-plugin-context/plugin.json) · [Panel](../../examples/work-plugin-context/panels/count.html)

The new context actions require a host and installer at `>=0.1.94`. Set an entry's action to `{"type":"runAction","target":"main"}`. The target must be an interactive inspector, center, editor, floating or bottom panel in the same plugin and scope. File and message decorations and the empty conversation slot support display or static `openPanel` and `openSettings` actions only. Other new slots can also use static actions. The activity summary can display a label alone.

Declare `"take":{"capability":"desktop.takeUiAction"}` in the `actions` of `panels/component.json` and request a separate grant. A click mounts a fresh target panel. Once ready, call `await work.call('take', {})` to receive `{action,slot,context}` once. `action` identifies the contribution. See [SDK types](../../crates/foundation/work-plugin-api/sdk/work.d.mts) for `context.kind` and fields. The result is `null` without a pending invocation. Opening the panel normally or granting slash commands does not grant context access. Code and selections are capped at 16 KiB and may contain unsaved text. Project-relative paths convey no file access. Activity summaries provide counts only.

Reading attachment or image bytes requires the additional `desktop.readUiAttachment` grant. Supply the returned `reference` and a byte `offset` starting at 0 to receive `{base64,next,done}` in chunks of up to 24 KiB. The viewer exposes the current BGRA raster with its dimensions. Message attachments expose only inline data up to 10 MiB. The host never follows URLs or opens disk paths for this operation. Invocations and references expire within 30 seconds and become invalid on binding changes, revocation, closure or replacement. Never persist or log references.

Use the desktop tool `plugins.slots` to list the host version, slots, panel types and host outlet key types. Pass `plugin` to inspect contributions and states such as `hidden`, `scopeUnavailable`, `grantRequired`, `unknownSlot`, `keyMismatch` and `replaced`. `eligible` describes registration and static matching only. Actual rendering depends on the active view, key and data. The `slot` in `plugins.panels` identifies each panel position.

In **Plugin Management → Debug plugin**, inspect registration, action grant and actual mounting separately. The host checks existing roots and panel documents for loading, failure or a loaded panel. Non-panel items render on demand. Inspecting nested placements uses an isolated resolver and creates no visible mount.

For a local project worker, grant `background.run` and `background.host.receiveUiAction`, start it and subscribe. `plugins.slots` with `plugin` returns `workerAction.state` (`workerStopped`, `workerInactive`, `workerNotSubscribed`, `workerBusy`, `workerQueueFull` or `eligible`). `workerAction.lastReceipt` can be `null` and belongs to the live subscription. The click notice reports queue admission only. `queued` gives no execution result. `queueFull`, `busy`, `workerStopped`, `grantChanged` and `targetChanged` indicate failed delivery. An early refusal or retired subscription may leave no new stored receipt. Check the worker and target before another click. Never replay an uncertain write automatically.

### SDK and offline development

The [client SDK](../../crates/foundation/work-plugin-api/sdk/CLIENT.md) provides `panel.i18n`, `panel.theme.subscribe`, `panel.metrics()` and `panel.exportDiagnostics()`. The local schema 1 report covers aggregate timings and up to 64 recent outcomes without arguments, action names or result bodies. It does not fetch host logs or upload data. `migrateState` requires separate local state read and transaction grants. It verifies writes and can roll back only against the committed revision. Device scripts use `createServiceClient` with mutual connection grants and service permissions to check exact versions before calling.

Use the [offline CLI](../../crates/foundation/work-plugin-api/sdk/DEVELOPMENT.md) for `init`, `report`, `check`, `serve`, `simulate`, `test` and `pack`. The `--screenshots` check validates local PNG files outside the TAR. The preview simulates `desktop.notify`. A successful simulated grant check still needs validation against the actual host, panel and permissions.

### Left rail icons

Starting with 0.1.72, `sidebar.tabs` opens a 280–340 px column between navigation and chat. Each side can host one plugin panel with independent scope checks, grants and replies. Narrow windows may temporarily fold navigation to preserve conversation space. The left column docks at 922 px and above, leaving at least 600 px for chat. Above 700 and below 922 px the column folds automatically. Click the plugin icon to open a drawer. At 700 px or less the rail and left column are hidden. Changing projects or disabling the plugin releases the project panel.

Panel IDs and slots in `panels/component.json` must match the plugin contributions. The left column uses existing grants and has no access to the right inspector’s browser bindings, project subentries or Agent Flow context. Existing `inspector.tabs` plugins keep their original behavior.

Add this entry to `contributions` in `plugin.json`. Clicking the column chart opens the same plugin’s device-scoped `inspector.tabs` panel with ID `usage`. A scheduler plugin can keep `"icon": "clock"` and appear alongside it.

```json
{
  "type": "ui",
  "id": "usage-entry",
  "slot": "sidebar.rail.actions",
  "icon": "chartColumn",
  "scope": "device",
  "title": "Token usage",
  "action": { "type": "openPanel", "target": "usage" }
}
```

`sidebar.rail.actions` requires `icon`. Actions in `composer.actions` and `composer.footer.items` can optionally include an icon. For example, `"icon": "workflow"` displays a branch diagram in a 28 px toolbar button or a 24 px footer button with `title` on hover. Icon buttons require `action` and must omit `text` and `metric`. The desktop sets the size and theme color. The installer and desktop must support the chosen slot and icon. Omit the composer icon on older hosts.

### Nested slots

Declare `id`, owning UI `component` and `mode` (list or single) in `slots.declarations`. In `slots.contributions` set a unique ID, `target` with owner and slot, and a local nested component ID. Each placement has its own instance. Sort by descending priority, then plugin and contribution IDs. Default `add` appends, single selects the top addition, `replace` supersedes defaults and additions, and `wrap` composes highest priority outermost. Match `key` exactly. Omission matches unkeyed instances. Instances persist across frames until closure, binding change or disablement.

Reserved `workrpi.host` list slots include `home-cards`, `sidebar-footer`, `composer-controls`, `session-row-menu`, `session-view`, `inspector-menu`, `markdown-code-block` and `markdown-code-after`. Row keys are session IDs and code keys are fence languages. [Companion example](../../examples/work-plugin-slot-companion/README.md) · [Slot lifecycle](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/docs/subsystems/slots.zh.md#声明与生命周期)

### Tool progress

Key `tool-message-status` and `tool-message-progress` by exact tool name after stripping `functions.`. Replace either with session-scoped nested `toolProgressStyle` of `bar` or `ring`. Wrappers and fallback priority still apply. Tools can report actual progress through `partialResult.details.progressPercent` and `result.details.progressPercent`. Tools such as `subagent` retain the running indicator until they report progress. For `delegate_task`, `progressPercent` or final `details.progressPercent` must be an integer 0–100. Missing progress retains the running icon. Hover for the source, expand results for details or see a single running tool in the group summary. Completion shows a check. [Example](../../examples/work-plugin-tool-progress/plugin.json)

### Development reload

Set `RPI_WORK_PLUGIN_DEV_ARCHIVE` to an absolute local TAR before startup. Replace it to revalidate and update matching panels while retaining disabled state. Remove it to unload. Use isolated absolute `RPI_WORK_CONFIG_DIR` for desktop and CLI. Development reload supports declarative UI and modules without requested host capabilities. Import normally for native resources and grants.

## Local project workspaces (macOS preview)

On compatible Macs, choose an individual workspace release in the market. Background update checks verify only the TAR. A requested download retrieves the matching ZIP from the same release directory. Check its source, permissions, ZIP digest and runtime size before approval. Cancellation, withdrawal, platform mismatches and digest failures prevent registration. Workspaces require individual review and separate launch approval.

Updates from the same catalog can reuse verified compressed blocks while this window retains the previous successful installation. If the blocks or job are unavailable, or the server ignores the first range request, the full ZIP is downloaded. Invalid partial responses stop the update. A history rollback still needs the original runtime.

While a local plugin archive is being checked, `resources.status` returns `pending: true`. A visible confirmation form sets `form_open` to true. If both fields are false, check the installed list or error message to determine the outcome.

On supported Macs, use **Resource Catalog → Installed → Plugins → Import plugin TAR / ZIP** to select a complete workspace ZIP. Review permissions, runtime size and file count before approving both components. Alternatively, import the TAR and choose the matching `runtime` directory using **Import runtime folder** on the launch page. Installation never starts the service automatically. The `desktop.workspace.launch` grant allows sandboxed project writes and program execution. Interactive terminals require the separate `desktop.workspace.terminal` grant. Only approve trusted providers and projects. Opening an inspector entry shows a launch page. Confirm the launch and choose to keep the native tabs or use the provider as the project default. A ready default can handle file links, line numbers and working tree diffs. Restore native tabs to clear the preference. A preference never authorizes a new process.

Independent workspaces may request `desktop.workspace.follow` locally. Select an online conversation and choose **Follow session edits** to start automatic navigation, or **Stop following** to stop. The host sends only file locations from successful single-file edits and writes observed while enabled. Chat messages and tool output stay private. Hiding the workspace, switching conversations or disconnecting stops following.

Register the linked Git worktree as its own local project first. In another conversation column of this window, start its workspace and make it the default for that project. Save edits and finish any pending capture or review. In the original column, open an absolute file link to the linked checkout, inspect the read-only preview and choose **Open in worktree column**. The host checks both projects, Git membership and the file through the node, then sends only a relative path and line to the destination. If there is no unique matching instance or verification fails, the preview stays open. This action never creates a worktree, registers a project or starts a service.

The linked checkout and primary project use separate sandboxes, services and layouts. Git metadata under the main repository is outside the linked checkout’s sandbox, so some Git operations may be unavailable. The host verifies the approved project directory at launch and periodically while running. Removing, replacing or redirecting it can stop the service and lose unsaved edits. Save and stop the workspace before moving or removing a worktree.

On macOS 14 or later, compatible workspaces offer **Sleep when hidden**. This option starts off and applies to the running instance. After at least 45 seconds hidden, the host asks the workspace to check unsaved edits, terminals, runs and debug sessions. If idle, the page leaves the window and WebKit decides when to suspend execution. The main service and language processes keep running. Reopen the same tab to wake it and check save status before switching projects. Permission and service health checks continue while asleep. The descriptor must opt in with `idleSuspend: true`. The only result of `window.workrpiIdleReady()` is a boolean or its Promise.

In a compatible macOS workspace, select **Resource usage** to sample the main service process about every two seconds. CPU uses 100% per core and can exceed 100% across threads. The host also displays cumulative CPU seconds, resident memory, cumulative disk reads and writes when available, and the size of runtime files staged at launch. A separate total includes the service and its live descendants, such as attached language servers, terminals and tools. The host samples at most 64 processes and shows unavailable on a failed ownership check, process loss during sampling or a sample over budget. Shared memory can count twice. CPU seconds and disk totals can decrease as processes exit. This excludes the WebView, project files and cache storage. **Memory alert** cycles through 2, 4 and 8 GiB, then off. A warning appears at the threshold without stopping processes. Choose **Hide usage** to stop sampling. The host does not send these counters to the plugin or conversation.

On macOS, choose **Separate window** in a compatible workspace to move the current editor out of the inspector. Drag its title bar to another display or resize the window by its edges. Choose **Dock in sidebar** or close the separate window to return. Use **Stop** to end the service. The same page, project and process remain in use. The running instance remembers window placement and fits the window to an available screen after display changes. Switching projects or hiding the workspace dismisses the separate window. Confirmations, review and excerpt controls stay in the owning workbench. Opt in with `separateWindow: true` in the runtime descriptor. The default is off. A workspace can listen for `workrpi-presentation` to handle transient focus loss during the move.

Workspaces with split restoration can remember up to four editor groups, 32 tab positions and 16 distinct regular files. One file may appear in multiple groups. An empty workspace can restore horizontal and vertical splits, the selected file in each group, the active group and pane proportions. Existing files and manual navigation take priority. Oversized layouts fall back to ordinary tabs. Untitled documents, terminals, tasks and diffs are excluded from split restoration.

With `desktop.storage.get` and `desktop.storage.set`, a workspace can remember font size, zoom, font and keyboard preset IDs in the project layout. Layouts exclude custom keystrokes, tool commands and full settings files. Only supported presets are restored. If two windows edit the same old layout, the first write wins and the other window stops saving its layout.

A local workspace may request `desktop.workspace.recovery` separately. It starts off. Each project has four recovery slots. Use **Switch slot** to select a number, then choose **Local recovery…** and confirm the check for that slot. If empty, verify the active path and enable protection. To protect another file, open it and confirm another empty slot. Switching slots closes the preview and leaves other active files protected. The count shows how many slots are active. **Stop recovery** affects the selected slot only.

While visible, the workspace checks each approved UTF-8 file every two seconds. Each file has a 12 KiB JSON limit including its path, original and edits. Hiding the workspace, switching conversations or changing permissions stops all protection. Saving or stopping retains the last verified copy. The next confirmed check of a slot removes a copy at least seven days old. Keep the copy, delete it permanently or approve sending it to the current workspace for preview. Check all slots before upgrading, uninstalling or replacing the project directory. If the original is missing, a compatible workspace can compare edits with the saved original and recover into an untitled copy. The host adds `missing: true` to the `recovery` event. The workspace must not access or recreate that path.

A local workspace can request `desktop.workspace.context` separately. On macOS, a foreground conversation can request `plugins.workspace_context` through Desktop Tools with `{}`. Focus an existing project file. Review the relative path, cursor, selection lines, read-only and unsaved flags in the native prompt and choose **Allow once**. Lines and UTF-16 columns start at 1. No text, other tabs, terminals or drafts are returned. Paths over 512 UTF-8 bytes, hidden files, symlinks, diffs and background conversations are excluded. Cancellation, switching, revocation, timeout or changes during confirmation prevent release. Disable the action separately in Desktop Tools settings. The host pulls `workrpiEditorContext()` as a serialized object such as `{"path":"src/main.rs","line":1,"column":1,"selection":null,"dirty":false,"readOnly":false}`. Selection can also be a pair of inclusive line numbers.

A local workspace may separately request `desktop.workspace.review`. With layout storage enabled, open and save a project file in an idle online conversation. Select **Record next turn…** and confirm the path. When **Waiting for next turn** appears, you can open another file and select **Add current file…**. Approve up to eight paths individually before sending the task. After a successful turn and access refresh, the host checks each recorded write. Choose **Review in workspace…** beside a file in the latest turn and confirm. Both complete versions must match the tool records. Review one file at a time. A write in another column pauses review for the affected file only. A successful or unconfirmed write invalidates that file’s record. **Keep** records your decision. **Undo** requires native confirmation, a matching digest and read-back. To watch an absent path, select **Watch a new path…**, choose an unused name in an existing project folder and confirm the path. No file is created at this point. If you hide the workspace, switch conversations, change permissions or start another capture while the picker or prompt is open, the previous request expires. Select the path again. The path uses one snapshot slot. Review covers the first write and subsequent sequential edits in the next turn. Each operation needs a matching patch. Overlapping operations, a second whole-file write or incomplete receipts stop review. Keep the file or choose **Move to backup…**. After confirmation and a digest check, the host moves it to `<original-name>.review-backup` in the same folder without replacing an existing entry. The backup remains in the project and may appear in Git changes. Undo can restore a recorded empty file to zero bytes and leaves the file in place. A patch with only added lines cannot establish whether the file was newly created. Without matching snapshots only the original diff is available. **Discard all snapshots** clears the remaining records. The host discards them on hide, conversation switch, disconnect or revocation. The `review` event includes `verifiedSnapshots: true`. A view should withhold the ticket when that flag is absent.

Recording also checks other conversation columns in the same window, node, project and working tree for writes to this file. Review pauses during a detected write and resumes on a confirmed failure or cancellation. A successful write stops review and identifies the source conversation locally. Check the file again if the source column closes, switches or disconnects before the outcome is known. Completed decisions stay in effect. This check cannot attribute writes from other windows, unopened sessions, terminals or external editors. The provider receives only `reviewClose`, the ticket and `stale: true`. Source identity remains in the host.

With `desktop.insertDraft` granted, a compatible local workspace supports dragging ordinary project files from its sidebar or separate window to the message field of its owning conversation. Confirm the native preview to append up to 16 relative paths. Hiding, switching, cancelling or revoking access prevents insertion. This action does not send the draft or import attachments. After checking the native gesture and input area, the host pulls `window.workrpiDroppedPaths?.()` once. Return a JSON string containing an array of project-relative paths, up to 4,096 UTF-8 bytes, or `null` if unavailable. The host rejects releases older than 2.5 seconds, moved fields, directories, links and hidden paths.

WorkrPi asks the workspace to clear temporary draft previews when hidden or when switching conversations. Appending to a draft requires approval in the native preview. The `workrpi-context` event carries only `resetDraft: true` without session identifiers.

Switching tabs keeps the instance alive. Save before stopping, changing projects or uninstalling. WorkrPi periodically checks the running instance. Revocation, safe mode, a policy denial or an unreadable grant stops it at the next check. Unsaved changes may be lost. The built-in editor remains available. Uninstall can also remove a matching runtime. Disabled, revoked or modified copies may need separate cleanup. Remote projects cannot launch local services.

Providers with layout storage permission can restore up to 16 ordinary file paths, the active line and common tool geometry in the current local project. Snapshots exclude unsaved text. To quote code or diagnostics, select a project conversation, click **Quote selection** or **Quote diagnostics**, review the native preview and confirm. Each excerpt is limited to 4,096 UTF-8 bytes. Cancelling, switching conversations or revoking access aborts the request. Nothing is sent automatically. After a failed launch or timeout, reopen the inspector entry to retry with confirmation.

`desktop.workspace.launch` requires one project-scoped `inspector.tabs` entry, `localOnly: true`, and supports optional `desktop.workspace.terminal`, `desktop.workspace.follow`, `desktop.workspace.review`, `desktop.workspace.context`, `desktop.workspace.recovery`, `desktop.insertDraft`, and the pair `desktop.storage.get` and `desktop.storage.set`. All of these require `localOnly: true`. No other panel grants, background workers or `limits` are allowed. These grants have no JS call methods. The HTML entry contains one `application/json` script data block declaring `platform` (`macos-aarch64` or `macos-x86_64`), `sha256`, string array `arguments`, `cookie`, `readyPrefix` and exactly one of `credentialPrefix` and `tokenEnv`. Arguments are passed individually. `{project}`, `{web}` and `{profile}` expand to project, static assets and ephemeral profile directories. The service binds an ephemeral port on IPv4 loopback and writes `readyPrefix` followed by `http://127.0.0.1:<port>/` to stderr. For `credentialPrefix`, the private startup pipe then receives that prefix followed by `http://127.0.0.1:<same port>/?token=<random value>`. The credential is 32–128 ASCII letters, digits, hyphens or underscores. The host supplies a private HttpOnly cookie and keeps credentials out of browser URLs and logs. Legacy `tokenEnv` is available only without terminal access. Implement `window.workrpiWorkspace()` returning `loading`, `ready` or `dirty`. A `workrpi-open` event carries `{kind: "file" | "diff", path, line}` as its detail. Paths are project-relative and line numbers are nullable and one-based.

Automatic navigation uses `workrpi-open` with `kind: file`, `follow: true`, a project-relative `path` and a nullable `line`. Keep focus in place and skip navigation while there are unsaved edits.

A `workrpi-open` event of kind `review` carries `ticket`, relative `path`, `line`, `before` and `after`. Return the ticket from `window.workrpiReview()` only for the active visible read-only comparison with no unsaved edits. Otherwise return `null`. `reviewClose` retires only its ticket. No workspace-initiated host write is exposed.

At readiness and on appearance changes the host sends `workrpi-context` with `locale`, `theme` and an optional initial `resume` in `detail`. With paired storage grants, the host reads a JSON string from `window.workrpiSnapshot()` containing only `files`, `active`, `line`, `sizes` and `visible`, limited to 15 KiB. Snapshots are scoped to plugin, node, project and root. Conflicts preserve the stored value. With draft approval and a user click, the host reads plain text from `window.workrpiExcerpt(kind)` for `selection` or `diagnostics`. A null value means unavailable. The view has no general-purpose script bridge. Server startup allows 20 seconds and continuous page loading or reconnection allows 45 seconds.

Install `server` and `web/index.html` under `workspace-runtimes/<plugin ID>/<digest>/` in the configuration directory. Sort regular files by UTF-8 relative path bytes and hash the concatenation of each path, NUL, eight-byte big-endian length and content with SHA-256. Links are rejected. Limits are 1 GiB and 16,384 files. Only builds supporting the new capability can load providers. Ordinary panel grants and sandboxing remain unchanged.

### Local workspace ZIP

Use a single-volume standard ZIP up to 512 MiB with one common top-level folder, no comments and no directory entries. Directly under that folder, include one `.tar`, its `.tar.sha256` (lowercase digest, two spaces, filename and newline), `runtime.sha256` (lowercase digest and newline), and the service and web assets under `runtime/`. Packaging indexes, license and readme files and the offline installer can accompany them. The desktop never runs companion scripts. This format excludes ordinary panels, global resources, background workers and external dependencies.

Grants bind to the inner TAR digest. Review also binds to the whole ZIP SHA-256. After approval the desktop stages the runtime in a private directory and checks its descriptor digest. It rejects traversal, links, case collisions and platform mismatches. Matching existing runtimes are reused. Conflicting copies remain unchanged. A failed registration removes only a newly added, still-matching copy. The market, CLI, release history and export continue to use TAR. Keep the ZIP for migration.

## Rich panels

Include `panels/component.json` and referenced UTF-8 HTML. Use Bundle schema 1 with matching ID and three-part version. Each panel uses `inspector.tabs`, `sidebar.tabs`, `workspace.center.tabs`, `workspace.editor.tabs`, `workspace.floating.panel` or `workspace.bottom.panels`, protocol 1, matching contribution ID and entry relative to `panels/`. Maximum 16 panels, 64 KiB per entry, 2 MiB JSON bundle. Omit `runtime`.

```sh
COPYFILE_DISABLE=1 tar --format=ustar -cf review-workbench-panel.tar \
  -C examples/work-plugin-rich-panel plugin.json panels
rpi-work install ./review-workbench-panel.tar
```

Open the [example](../../examples/work-plugin-rich-panel/panels/component.json) from a project card or tab. Without actions or modules, desktop renders native headings, lists (nonnegative start), tables, code and formatted text. Links and images show text only. Scripts, styles and forms are omitted. Scope, visibility and ordering follow the contribution. Missing or empty documents fall back to its text.

### Interactive panels

Map action IDs to capabilities under `actions` for all tabs in the bundle. Device and optional-session tabs can open without a project. Draft and general node actions require a project or session binding. `localOnly: true` requires a local node. The host derives scope from navigation and the matching tab.

- `desktop.insertDraft` appends up to 4096 bytes from `{"text":"…"}` and returns `{"inserted":true}` for the user to edit and send.
- `desktop.usageNodes` takes `{}` and lists available IDs and names. `desktop.queryUsage` takes `nodeId`, inclusive `startMs` and exclusive `endMs` in Unix milliseconds. Check `sessions`, `incompleteSessions`, `skippedRecords` and `truncated`. Rows include session, project, requests and available provider, model, input/output, cache, tokens and recorded cost fields. Missing measures are omitted. [Dashboard](../../examples/work-plugin-token-usage/README.md)
- `desktop.queryUsageEntries` takes `nodeId`, `startMs`, `endMs`, optional `cursor` and optional `limit` (1–128, default 128).
- `desktop.readToolDefinitionUsage` requires `localOnly: true` and `{}`. It returns `{sessionId,count,estimatedTokens}` for the selected local session. The estimate covers active names, descriptions and parameter schemas. Missing, partial, mixed-generation or oversized catalogs (over 128 entries) yield a null estimate. No raw schemas or tool execution rights are returned.
- `desktop.readExtensionHistory` reads local cross-session records. Pass `{extension, watch?, startMs?, endMs?, after?, sinceMs?, cursor?}`. Omit times for settings and revision. The half-open interval spans up to 366 days. `watch` requests invalidation via the `extensionHistory` host state field on changes to `revision`.
- `desktop.setExtensionCollection` takes `{extension,history,context}` with two boolean settings. A separate grant permits atomic replacement of `collection.json` in the extension export directory.
- `desktop.readExtensionSnapshot` requires `localOnly: true`. Pass `{ "extension": "name" }` for an extension listed in `dependencies`. The host selects the current local session and returns `{sessionId, value}`. A missing snapshot has a null value.
- `desktop.storage.get` takes `{key}` and returns `{found, value}`. A missing key has `found: false` and `value: null`. `desktop.storage.set` atomically replaces a JSON value with `{key, value}` and returns `{stored: true}`. `desktop.storage.delete` takes `{key}` and returns `{deleted}` indicating whether the key existed.
- Session-only `desktop.readSessionTrace` takes `{}` for the latest page or a same-panel cursor for older messages. Check native-order `messages`, nullable `nextCursor`, `olderUnavailable` and truncated previews.
- Session-only `desktop.readLangfuseTrace` takes `type` of `traces`, `observations` with `traceId`, or `detail` with trace and observation IDs. Continue the same query with its cursor. The node reads `langfuse-read.json`, verifies ownership and queries Langfuse v2 read-only.
- Node actions like `node.sharing.read` require an enabled, authorized component with digest-aware invocation. Existing node auth and local restrictions apply.

The [desktop plugin SDK and host API guide](../../crates/foundation/work-plugin-api/sdk/README.md) documents the individual grants, arguments and limits for files, Git, background tests, HTTPS, model requests, tool state and notices.

#### Executable slash commands

Declare commands in `plugin.json` under `contributions`. Use up to 24 bytes of lowercase ASCII letters, digits and hyphens, starting with a letter. Separate subcommands by single spaces using the completion token syntax. One plugin may declare several subcommands under a root. Built-ins, native session commands and prompt templates take priority. Two plugins cannot register the same root.

```json
[
  {"type":"ui","slot":"composer.commands","scope":"project","id":"open","title":"/stats","action":{"type":"openPanel","target":"tools"}},
  {"type":"ui","slot":"composer.commands","scope":"project","id":"count","title":"/stats count","action":{"type":"runCommand","target":"tools"}}
]
```

`openPanel` and `openSettings` navigate to an in-scope target owned by the same plugin. `runCommand` opens a fresh interactive `inspector.tabs` panel. Declare `"take":{"capability":"desktop.takeSlashCommand"}` in the `actions` of `panels/component.json`. This requires a separate user grant at installation. Existing grants do not include it. After the panel is ready, `await work.call('take', {})` returns `{command:"/stats count",args:"hello"}` once, or `null` if no command is pending. Arguments are limited to one line of up to 4096 UTF-8 bytes. A session switch, unmount, revocation or registration change invalidates a pending command.

Show results in the panel. Notifications, files, networking and session operations retain their separate grant requirements. Commands do not send input to a model automatically. Dynamic suggestions from `desktop.setComposerCompletions` cannot grant execution rights. See the [text statistics example](../../examples/work-plugin-commands/plugin.json). Older hosts do not recognize this slot. Set `engines.work` to require a host release with this feature when publishing.

#### Device shortcuts and groups

In Plugin Management, choose **Group by access** to separate enabled plugins with and without recorded grants from disabled plugins. This changes the current list only. Actions still require live authorization. In **Entry settings**, find `command.shortcuts` and choose `mod-shift-j`, `mod-shift-k` or `mod-shift-u`, or select **Restore shortcut**. `mod` means Command on macOS and Ctrl elsewhere. Overrides are local to the device, plugin ID, archive digest and entry. Layout imports do not transfer them. Conflicting choices, stale revisions and safe mode prevent new overrides. Built-in commands take priority. Multiple matching plugins prevent shortcut dispatch. Older clients use manifest defaults.

#### Composer completions

Declare persistent choices in `plugin.json` under `contributions`. These work with the panel closed. Omit actions, icons, metrics, tools and settings fields.

```json
{"type":"ui","slot":"composer.completions","id":"reviewer","scope":"project","title":"@reviewer","text":"Review agent"}
```

An interactive panel bound to a project can publish live choices. Declare `"update":{"capability":"desktop.setComposerCompletions"}` under `actions` in `panels/component.json`, grant the capability and send the following message on the connected panel port.

```js
port.postMessage({type: 'call', id: '1', action: 'update', arguments: {items: [
  {token: '@design', description: 'Design agent'}, {token: '#layout'},
  {token: '/team'}, {token: '/team list', description: 'List members'}
]}});
```

- Static and authorized live lists can suggest relative paths such as `#src/main.rs`. Each segment must contain a letter or number and may also contain `-_.`. Empty segments, spaces, backslashes, colons and traversal are rejected. Selecting a path inserts the text without `#`. No file lookup, read or attachment occurs. Require at least 0.1.94 for this syntax. Older hosts reject these tokens.
- Each call replaces the entire list for this mount and returns `{count}`. Send `{items:[]}` to clear it. Unmounting discards the list. Supply up to 100 case-insensitively unique tokens within the panel argument budget. Invalid updates leave the previous list intact.
- Tokens are limited to 120 UTF-8 bytes and optional single-line descriptions to 240 bytes. Names after `@` and `#` accept Unicode letters and numbers plus `-_.:` and require at least one letter or number. Follow `/` with a valid command name and optional single-space-separated arguments using the same word rules. Register the command and its argument suggestions separately.
- Inline `@` and `#` prefixes match at the start of input or after whitespace. The `@` menu also lists project files. Quoted `@` references and `@` paths containing `/` only offer files. Slash commands match at the start of the draft. Existing commands and templates take priority. Live choices precede identical static tokens.
- Use arrow keys to select, Tab, Enter or a click to insert, and Escape to dismiss. Registration grants no access to keystrokes or draft contents. `desktop.observeInput` requires a separate grant. Completion inserts the visible token only. Sending, dispatching agents and invoking skills are separate operations. Use `/skill:name` for native skill invocation.

See the [example manifest](../../examples/work-plugin-completions/plugin.json) and [panel](../../examples/work-plugin-completions/panels/choices.html). Both the desktop and installer must support this slot and capability.

#### Project actions and sessions

These `contributions` can open a `project` inspector, center, editor, floating or bottom panel in the same plugin. The normal Add Project button keeps its behavior. In the Add Project dialog, a plugin destination opens only after successful registration with unchanged navigation and skips automatic conversation creation. The context menu targets the clicked project. `desktop.observeWorkspace` exposes the source contribution ID in `projectAction`, or null for an ordinary open. A `home.cards` contribution does not populate these slots.

```json
[
  {"type":"ui","id":"setup","slot":"project.create.actions","scope":"project","title":"Review","action":{"type":"openPanel","target":"overview"}},
  {"type":"ui","id":"reviews","slot":"project.tree.actions","scope":"project","title":"Reviews","action":{"type":"openPanel","target":"overview"}},
  {"type":"ui","id":"new-review","slot":"project.row.menu","scope":"project","title":"New review","action":{"type":"openPanel","target":"overview"}},
  {"type":"ui","id":"overview","slot":"inspector.tabs","scope":"project","title":"Review"}
]
```

Request each capability separately in `panels/component.json` under `actions`. Both require `localOnly: true` and a live panel bound to the current local project.

```json
{
  "models":{"capability":"desktop.listProjectModels","localOnly":true},
  "review":{"capability":"desktop.openProjectSession","localOnly":true}
}
```

- `desktop.models.capabilities` is a separately granted local project panel operation accepting `{}`. It returns `{models,revision,truncated}`. Entries contain only `provider`, `id`, `text`, `reasoning`, `contextWindow` and `maxTokens`. The last four fields are `null` when unknown. It honors `limits.models` and excludes service URLs, credentials and custom labels. `desktop.models.list` is unchanged. Project workers cannot obtain this permission. Older hosts reject the unknown declaration. See [Agent Team](agent-team.md).
- `desktop.listProjectModels` accepts `{}` and returns `{models:[{provider,id}],truncated}` without a project conversation.
- `desktop.openProjectSession` asks for native approval before creating or reopening a local RPI conversation. It returns `{opened:true,inserted:boolean}` and leaves sending to the user. Check the sidebar and draft before retrying an uncertain request.

```json
{"key":"weekly-review","title":"Review","tools":"read","draft":"Review the changelog.","onlyIfEmpty":true}
```

`key` accepts 1–96 ASCII letters, digits, underscores or hyphens. Plugin, project, directory, tool scope and key identify the session. `title` accepts up to 120 bytes. `tools` must be `none`, `read` or `edit` (no tools, read only or file editing). Optional `model` takes `{provider,id}` without changing defaults. Optional `draft` accepts up to 8192 UTF-8 bytes. `onlyIfEmpty` defaults to `false` and when true restricts draft insertion to conversations without messages. Existing drafts are protected. Paths, project IDs, session IDs and automatic sending are unavailable to callers.

#### Dynamic sidebar entries

A project-scoped panel with `desktop.setProjectEntries` may replace its window-local list with `{ "items": [{ "id": "weekly", "title": "Weekly review" }] }`. The response is `{ "count": 1 }`. An empty array clears the list. An enabled `sidebar.entries` contribution must open this project panel. Up to 16 unique IDs may contain 1–96 ASCII letters, digits, underscores or hyphens. Titles accept up to 96 bytes without control characters. Entries are scoped to the node, project, plugin, panel and registration revision. Republish when switching projects.

A click reveals the owning panel and updates `projectEntry` in `desktop.observeWorkspace` with the selected `id` and an increasing `sequence`. Entries cannot specify commands, session IDs or automatic execution.

#### Time ranges and incremental usage

`desktop.queryUsage` optionally accepts `ranges`, up to 168 nonempty `{startMs, endMs}` intervals inside the outer window. Ranges can overlap. One scan returns the original summary plus `buckets` in request order. Each contains the two bounds, `requests` and available token and cost totals. An empty bucket has zero requests. Omitting `ranges` preserves the old response. Summary limits remain 1,024 messages per session, 16,384 messages total, 256 sessions and 15 seconds. Buckets take priority over session rows when the panel response budget forces truncation.

Grant `desktop.queryUsageEntries` separately and select a node from `desktop.usageNodes`. Omit `cursor` on the first call. A subsequent response can look like this.

```json
{
  "nodeId": "rpi-work://local",
  "entries": [{"sessionId":"s1","entryId":"e1","timestamp":100,"provider":"example","model":"m","input":8,"output":4,"cacheRead":0,"cacheWrite":0,"totalTokens":12,"cost":0.01}],
  "removed": [{"sessionId":"s1","entryId":"e0"}],
  "nextCursor": "opaque", "hasMore": false, "reset": false,
  "incompleteSessions": 0, "skippedRecords": 0, "truncated": false
}
```

- Use inclusive start and exclusive end in Unix milliseconds. Delete `removed` first, then upsert `entries` by `(nodeId, sessionId, entryId)`. The earliest registered copy owns a native UUIDv7. If a later batch discovers an earlier copy, it removes the old assignment. Legacy IDs deduplicate within their session. Missing metrics are omitted. Responses exclude message bodies, tool output and paths.
- Apply at most `limit` changes per page and persist `nextCursor` after applying them. While `hasMore` is true keep both bounds fixed and continue even after an empty page. Once false, use the last cursor for the next poll and optionally move or widen the window. A plugin can load the latest hour before widening to seven days. Native source fingerprints detect backdated changes and branch replacements.
- A node retains four in-memory feeds. On first use, eviction or node restart, `reset` is true. Build a replacement snapshot while displaying the cached data. Replace it only after a complete scan without truncation, skipped records or incomplete sessions. Read failures alone do not issue removals. Each feed supports 4,096 sessions, 16,384 messages per session and up to 16,384 usage entries or 8 MiB. Check `truncated` and narrow the window for record or byte limits. Only one usage read at a time runs on a node.

#### Plugin storage

Declare and grant each storage operation separately. The host derives the namespace from the admitted plugin ID. Panels, nodes and versions of that plugin on the same device share values across restarts. Include `nodeId` in cache keys. Use 1–128 UTF-8 bytes without control characters per key, up to 2,048 keys and 15 KiB of serialized JSON per value. The overall argument limit remains 16 KiB. Write chunks first and publish the index and cursor last. The plugin owns expiry, aggregation and charts. Keep credentials and chat content out of this store.

#### Live host state

`desktop.storage.get/set/delete` accept optional `scope: "panel"` for memory local to one panel document. Up to 32 keys use the same key and value limits as device storage. This state survives webview suspension on blur and expires on document close or replacement. Permissions are rechecked and subscriptions, handles and in-flight calls do not survive suspension.

Both actions require `localOnly` and a declared extension dependency. The extension owns the exported `stats.db` with `user_version=1`, `panel_events(seq,at_ms,session_id,body)` and `panel_events_time(at_ms,seq)`. Return up to 128 records and about 48 KiB per page. Continue the same window with `nextCursor`, which fixes the upper revision. Pass the previous `revision` as `after` and previous end time as `sinceMs` for sliding reads. Publish only JSON summaries intended for sharing. Panels cannot pass paths or SQL.

Extensions can atomically publish a JSON object of up to 32 KiB at `$RPI_CODING_AGENT_DIR/extension-snapshots-v1/<extension digest>/<session digest>.json` (default agent root `~/.rpi/agent`). Both digests are lowercase SHA-256 hex of the UTF-8 identifier. Every authorized panel declaring the dependency can read the selected session’s export. Omit credentials, headers and raw messages. Panel arguments cannot select a path or another session.

Declare and authorize each subscription. Send `{"subscribe":true}` for `{field,value,subscribed}` and receive `{type:"hostState",field,value}` changes. False reads and unsubscribes. Subscriptions end on closure or revocation.

| Capability | Window projection |
| --- | --- |
| `desktop.observeContext` | `context` with `sessionId`, `local`, `tokens`, `window`, `percent`, `threshold` and `estimated`. Missing numbers are null. No selection returns null. |
| `desktop.observeSession` | `session` identity, project, title, activity and archive state or null |
| `desktop.observeWorkspace` | `workspace` connection, `local` flag (optional on older hosts), node and project |
| `desktop.observeChat` | `chat` with up to 12 loaded user/assistant messages, ID, role and 768 bytes of text each |
| `desktop.observeInput` | `input` draft text up to 4096 bytes and truncation flag |
| `desktop.observeTheme` | `theme` ID, mode and colors |

The `desktop.` prefix is reserved. Confirm permissions per archive SHA-256 or pass one `--grant-panel` per capability. Bulk updates skip plugins needing renewed grants.

```sh
COPYFILE_DISABLE=1 tar --format=ustar -cf review-workbench-interactive.tar \
  -C examples/work-plugin-interactive-panel plugin.json panels
rpi-work install ./review-workbench-interactive.tar \
  --grant-panel desktop.insertDraft --grant-panel node.sharing.read
```

Open [Review actions](../../examples/work-plugin-interactive-panel/panels/review.html) for draft insertion and sharing status. The isolated iframe permits packaged inline scripts, styles, modules and data images. Send `{type:"rpi-component-ready",protocol:1}` to parent. Read `ports[0]` from `rpi-component-init` and send `{type:"call",id,action,arguments}`. Expect a result with matching ID and value or error. IDs allow ASCII letters, digits, underscores and hyphens up to 64 bytes. Limit outstanding calls to 8, arguments to 16 KiB and node results to 64 KiB. Handle errors and render untrusted strings via `textContent`.

Theme messages include ID, light/dark mode and values for `--bg`, `--card`, `--fg`, `--muted`, `--line` and `--accent`. Newer hosts also send `--red`, `--green` and `--gold` status colors. Tab closure, lost focus, disabling or strict binding changes revoke the bridge. Replacing or removing an archive invalidates grants. Revocation falls back to text. Reimport to grant again. Accepted node work may finish after closing, with results discarded.

#### Bundled client modules

In `panels/client.json` associate each entry with one bundled UTF-8 ES module under `panels/client/` and named assets, 64 KiB combined. Access `globalThis.workPluginAssets` for text, JSON and CSS strings or PNG, GIF, JPEG and WebP data URLs. No filesystem or network loader is provided.

```json
{
  "usage.html": {
    "module": "client/usage.mjs",
    "assets": { "labels": "client/labels.json" }
  }
}
```

Use these platform checks from the root. If isolation cannot start, the host uses declarative fallback text.

**Windows** requires WebView2 Runtime. Test invocation, revocation and handshake timeout.

```powershell
cargo test --locked --manifest-path apps/work-desktop/Cargo.toml --test panel_windows_smoke
```

**macOS** uses WKWebView. Test isolation, ports, round trips, timeout and disposal.

```sh
scratch=$(mktemp -d "${TMPDIR%/}/work-plugin-panel.XXXXXX")
xcrun clang -fobjc-arc -I apps/work-desktop/src/plugins \
  tests/e2e/verify-desktop-plugin-panel.m -framework AppKit -framework WebKit \
  -o "$scratch/verify"
"$scratch/verify" apps/work-desktop/src/plugins/panel_bridge.js
"$scratch/verify" apps/work-desktop/src/plugins/panel_bridge.js --no-handshake
```

**Linux X11** needs Xvfb, GTK 3 and WebKitGTK 4.1 development libraries. Test isolation, theme, events, request limits and focus restoration.

```sh
scratch=$(mktemp -d "${TMPDIR:-/tmp}/work-plugin-panel.XXXXXX")
cat > "$scratch/Cargo.toml" <<EOF
[package]
name = "work-plugin-panel-linux-test"
version = "0.0.0"
edition = "2024"

[[bin]]
name = "verify"
path = "$PWD/tests/e2e/verify-desktop-plugin-panel-linux.rs"

[dependencies]
gdkx11 = "0.18"
gtk = "0.18"
javascriptcore = { package = "javascriptcore-rs", version = "=1.1.2" }
raw-window-handle = "0.6"
serde = { version = "1", features = ["derive"] }
serde_json = "1"
tempfile = "3"
webkit2gtk = { version = "=2.0.1", features = ["v2_40"] }
wry = { version = "=0.53.5", default-features = false, features = ["os-webview", "x11"] }
x11rb = "0.13"
EOF
xvfb-run -a cargo run --manifest-path "$scratch/Cargo.toml" --bin verify
```

## Register panel buttons and background actions

The [panel button example](../../examples/work-plugin-controls/plugin.json) requests only `desktop.setUiControls`. From the repository root, run `python3 examples/work-plugin-controls/build.py example.controls.tar` and import the archive in the resource catalog. Open the counter in a local conversation, find `加一` with `ui.find`, click its returned ID and approve the prompt manually. Withdraw with `注销按钮`. Find the new ID after registering again. `dispatched` confirms dispatch only. Check the counter in the panel for the result.

Declare `"publish":{"capability":"desktop.setUiControls"}` in the `actions` of `panels/component.json` and request its separate grant. `registerUiButtons` replaces the mounted panel’s button list. Supply at most 32 unique IDs following the plugin ID rules, with labels up to 120 UTF-8 bytes. Only the current mount can receive individually approved `uiControl` events. Replacement, unmount, conversation changes, revocation and reload invalidate previous IDs. This grant does not give plugins control of the host UI. Older hosts do not recognize this grant. See the [SDK example](../../crates/foundation/work-plugin-api/sdk/README.md).

Background `work.tools.register` still requires `background.tools.provide`. Discover `action` and `registration` with `plugins.tools`. Pass `registration` and `input` to `plugin/<plugin ID>/<tool name>`. Older hosts without an `action` field support `plugins.call_tool`. Both routes check the foreground session, registration and one-time approval.

## Release directories and migration

[Release browsing and recovery](desktop-user-guide.md) starts on the stable channel. Official preview tags use `<id>-v<version>-preview`. The `releaseTag` in `plugin-index.json` must match the tag, while the archive remains `<id>-<version>.tar`. Local directories and HTTPS sources can supply an index with `schemaVersion` set to 2 and a `plugins` array. Each entry requires `id`, `version`, `size` in bytes and `sha256`. Optional fields are `author`, `tags`, `releaseNotes`, `permissions` and `dependencies`. Keep TAR files next to the index. Use a SemVer prerelease for previews. All entries remain subject to archive verification and explicit grants. Schema 1 catalogs remain supported.

Preference migration exchanges non-sensitive settings only. Review pins the device preferences revision, registration revision and the exact import snapshot. Source or channel changes invalidate earlier selections. Batch updates skip check-only and pinned plugins. Rollback requires an exact previous digest and retains node resource verification.

### Offline rollback and switching to stable

Open Resource Catalog → Installed → Plugins → Browse releases and sources. Select installed plugins and enable local archive history. History is off by default. Only verified TAR files retired by future upgrades are eligible. Development packages and plugin data are excluded. Limits are three copies per plugin and twelve copies or 128 MiB per device. Older entries are evicted first. Uninstalling or changing source clears the corresponding history.

Use List local archives to review a previous package and its permissions. Pinned, disabled and safe-mode plugins cannot roll back from cache. Turning off history stops retention and review. Individual archives can still be deleted after confirmation.

To switch a preview to a stable release with the same version, include previews and load both releases from the official repository. Review stable release appears only for matched sources, IDs, versions, tags and digests with the preview digest installed. Confirm both digests and the new permissions. If publication evidence is missing, choose a newer version. Normal installation continues to reject different bytes at the same version.

### Tracked project worker clicks

Request `background.run`, `background.host.receiveUiAction` and `background.host.reportUiAction` separately. After approval, call `ctx.call('desktop.receiveUiAction',{subscribe:true,track:true})` for an `invocationId` on each `uiAction`. Legacy subscriptions omit `track` and keep the same event shape. Each worker tracks up to eight concurrent actions and rejects another click on the same action, slot and instance while pending.

Use `ctx.call('desktop.reportUiAction',{invocationId,status:'progress',progress:30})` with strictly increasing integer percentages from 0 through 100. A terminal report contains only `invocationId` and `status` set to `completed`, `failed`, or `cancelled` after a cancellation request. Omit content and error messages. The management debugger sends `uiActionCancel` for the chosen operation. Cancellation needs acknowledgement. After five minutes without a terminal result the status becomes `unknown`, with no replay. Expired, completed and revoked operations reject further reports.

[Plugin Studio, manifest validation and templates](../../crates/foundation/work-plugin-api/sdk/STUDIO.md)

## Editor and offline plugin examples

[Editor suggestions](editor-services.md) require the independent `desktop.offerEditorServices` grant. The panel responds to a gesture bound to a specific document, panel, selection and authorization on a local project node. Package just `plugin.json` and `panels/`. Keep documentation outside the archive.

- [Model Lab](../../examples/work-plugin-model-lab/plugin.json) accepts manually entered capabilities and prices. Compare cost estimates, budgets, routing and existing result scores without changing models or running inference.
- [Agent Lab](../../examples/work-plugin-agent-lab/README.md) manages local roles, dependencies, reviews and handoffs. A draft requires an explicit request and is never sent automatically.
- [Knowledge Lab](../../examples/work-plugin-knowledge-lab/README.md) separates project and session memory in panel documents. It supports confirmed writes, vector retrieval and context suggestions. Closing a panel discards unexported content.
- [Tool Lab](tool-lab.md) offers parameter forms, validation, dependency graphs and offline tests. Live operations are limited to reviewed local reads.

See [worker lifecycle and quotas](plugin-runtime.md), [release security, publishers and offline distribution](plugin-market.md) and [mobile native views](mobile-plugins.md).

## Local data and release policy

- [Project and session data](plugin-data.md) require individual `desktop.data.*` and `desktop.scopedConfig.*` grants. The existing `desktop.config.get` retains its semantics. Keep credentials, conversation bodies and private information out of these non-sensitive records.
- [Signature and organization policy](plugin-policy.md) is managed on the local device. It can restrict installation and execution by digest, version and source. Without a policy, existing behavior is preserved.
- [Scheduled checks and project recommendations](plugin-discovery.md) provide information only. They never install updates automatically.
- [Mobile requests](mobile-owner.md) require approval by the local owner. Invitations and scoped logins cannot use this feature.
