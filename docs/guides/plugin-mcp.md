# Review a local MCP server

[简体中文](plugin-mcp.zh-CN.md) · [Desktop guide](desktop-user-guide.md)

The review appears alongside a visible `mcp.tool.actions` entry such as Checklist in the [outlet example](../../examples/work-plugin-outlets/plugin.json). Only the user can start the check in the host. The plugin receives no probe permission.

Open **Settings → Integrations → Tools & MCP → MCP Servers** on the computer running the local node. Choose **Review tool policy** on a server. Opening the review reads saved settings without contacting the server. A remote workspace cannot inspect the desktop's local services.

## Read the policy

The preview covers the fixed `mcp_call` entry for the selected server in `mcp.json`. For example, this policy admits `get_docs` at the policy step and blocks both `get_private` and `write_docs`.

```json
{"toolPolicy":{"readOnly":["get_*"],"deny":["get_private"]}}
```

- `readOnly` (alias `readonly`) restricts names. Omitting it leaves names unrestricted by this field. An empty list blocks all names. The adapter rejects an `allow` field.
- `deny` takes precedence. The `database` preset also blocks `*_execute_*`, `*_open_table` and `*_rollback_*`. The adapter defaults to that preset for `kind` set to `database` or the `dbx-mcp` executable, including `dbx-mcp.exe`. Explicit `preset` values are `database` and `off`.
- The preview recognizes up to 32 rules, each up to 128 ASCII characters. It supports letters, digits, dots, hyphens, underscores, `*` and `?` with case-sensitive matching. Unsupported patterns such as `**` or character classes and malformed policies show an unknown result. The review never rewrites the policy.

A matching name cannot establish that a tool is read-only. Session resource grants and approval checks still apply. Check the loaded adapter before use. This preview makes no claim about direct URLs, raw requests or dynamically registered tools.

## Check a running service

For an enabled server with no configured headers, select **Check connection and list tools**. Only canonical `http://127.0.0.1:PORT/mcp` and `http://[::1]:PORT/mcp` addresses with ports 1024–65535 are eligible. User information, query strings and fragments are excluded. The desktop never starts a command or scans ports.

The check sends `initialize`, `notifications/initialized` and `tools/list` directly to that endpoint. It accepts stateless MCP `2025-06-18`, a `202` acknowledgement with zero content length and a single JSON tools page. It uses no proxy, redirects, credentials or retries. Session IDs, event streams and pagination are unsupported. The entire check has four seconds, each JSON body has a 64 KiB limit and the list accepts at most 64 unique names of 1–128 ASCII letters, digits, dots, hyphens or underscores.

Success confirms the endpoint returned a valid list at that moment. The check never calls a tool or adds it to a session. Close the review to discard the result. If the configuration changes, reopen MCP Servers. The adapter's optional automatic discovery and reconnect setting is independent and may send configured headers when enabled.

## Plugin scope

`mcp.server.status`, `mcp.server.actions` and `mcp.tool.actions` keep the existing opaque per-server instance key. These UI slots receive no endpoint, headers, policy or discovered names from the check. They grant no authority to start a check, invoke MCP tools or approve a call. Desktop automation continues to list only configured names and transport types.
