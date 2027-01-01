# Mobile installation audits and task continuity

[简体中文](mobile-tasks.zh-CN.md)

Open **Plugin settings** and select the audit status item. The phone subscribes only while the panel is open and an audit is running. Tap **Start audit** and confirm to begin. The node checks each granted mobile action of this installation against the current package digest, action binding, mobile scope and grants. Progress counts checks that passed. Tap **Cancel audit** and confirm to stop this specific run. A check that has already finished reports its final state.

Closing the panel stops observation. To check an uncertain result, reopen the panel with the same login. The phone never resends a write on reconnect. A session switch, hidden item or connection change invalidates the old panel. Logout, expiration or revocation ends access. The node stops the audit on lease loss and checks registration again for every step. A catalog change, including reinstallation with identical bytes, invalidates the old reference. Login-specific receipts expire ten minutes after start or when replaced by a new run. They live only in memory, with a limit of 64 across the process.

## Enable individual permissions

All permissions start disabled. Save this [mobile component](mobile-plugins.md) document as `mobile.json`. Use the local owner installation procedure with the node stopped.

```json
{
  "schemaVersion": 1,
  "items": [
    {"id":"audit.status","title":"Check installation","slot":"mobile.settings.sections","operation":"audit"},
    {"id":"audit.start","title":"Start installation audit","slot":"mobile.settings.sections","operation":"audit"},
    {"id":"audit.cancel","title":"Cancel installation audit","slot":"mobile.settings.sections","operation":"audit"}
  ]
}
```

```sh
rpi-work mobile-install demo.audit 1.0.0 mobile.json --allow audit.status --allow audit.start --allow audit.cancel
```

Omit `--allow audit.cancel` to disallow stopping. Omit `--allow audit.start` to disallow starting. `audit.status` is required for every operation. Each item requires the matching explicit grant. Only an unrestricted owner login may use these controls. A normal `show` declaration with the same ID confers no audit permissions. No script, model, message content, project file or general job capability is involved. Existing local-only jobs remain local.

## Protocol and compatibility

Version 1 clients receive read-only `show` items with a native details block containing the item ID and catalog generation. Earlier nodes reject the new `audit` declaration. A missing route or invalid reply disables task interaction. There is no fallback to generic component execution.

All three requests use `POST /api/v1/components/mobile/tasks/` followed by the action name. `item` is the exact projected `audit.status` item. The body for `start` is the item itself. For `status` send `{"item":…, "taskId":"", "after":0}` to read the current state. Supply the returned ID and completed count to wait up to 12 seconds for a change. For `cancel` send only `item` and the exact `taskId` after confirmation. Responses contain only `plugin`, `generation`, `taskId`, `state`, `completed` and `total`. States are `idle`, `running`, `completed`, `cancelled` and `failed`. The node checks at most one action per second per audit and never returns action payloads.

## Continue a desktop task on the phone

Review the [board example](../../examples/mobile-actions/board.json) and follow [local installation](mobile-plugins.md). Stop the node holding the data directory and grant just the board action.

```sh
rpi-work mobile-install demo.board 1.0.0 examples/mobile-actions/board.json --allow tasks.board
```

Restart the node and connect as its owner. In the session sidebar choose **Workspace plugins**, select the authorized board and tap **View project tasks**. Filter by approvals and questions, active tasks, tasks to resume or results. Tap a row to open the original conversation. The plugin receives no session content or permission to approve actions.

The board uses the workspace project filter, then the open session's project, then the welcome project. It lists unarchived sessions from that project, six per page. It follows existing catalog refreshes. Tasks continue on the original node. Review the actual prompt inside its conversation. Session access and the live connection govern replies. Existing notification settings control alerts.

The v1 catalog projects the board as `show`. Older phones display read-only details. New clients require a tracked catalog. Before showing tasks and again before opening a conversation, the phone posts the original item with `operation=board` to `POST /api/v1/components/mobile/invoke`. Under its registration lock the node checks the original declaration, grant, digest and generation. Plain `show` entries cannot grant board access. No project, session, input or output accompanies the request. Hiding, reinstalling, reconnecting, revocation or switching sessions invalidates old controls. Reopen if the selected row changes event sequence, update time or category during verification.

The board supports session work on the same node. Panel-private model streams, offline Agent Graph runs and local persistent jobs remain in their original environments.
