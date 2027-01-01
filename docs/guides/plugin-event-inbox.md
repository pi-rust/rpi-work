# Event Inbox for local webhooks

[简体中文](plugin-event-inbox.zh-CN.md) · [Plugin](../../examples/work-plugin-event-inbox/plugin.json) · [Standalone adapter](../../examples/work-plugin-event-inbox/adapter.py)

Event Inbox lets you review one signed status from a local application (T11) and return a signed read receipt to that application (T16). The included `send` mode acts as a manual external application. No account, task runner, public endpoint or background service is involved. The panel starts off. Installing or opening it never starts Python or contacts a service.

## Install only the panel

From the repository root, build the uncompressed USTAR with the three declared files. Keep `adapter.py` separate. Packaging the entire directory fails archive validation.

```sh
out=$(mktemp -d "${TMPDIR%/}/event-inbox.XXXXXX")
COPYFILE_DISABLE=1 tar --format=ustar -cf "$out/example.event-inbox-1.0.0.tar" \
  -C examples/work-plugin-event-inbox plugin.json panels/component.json panels/inbox.html
printf '%s\n' "$out/example.event-inbox-1.0.0.tar"
```

Check the source, digest, ID `example.event-inbox` and version `1.0.0`. Import the TAR under **Settings → Integrations → Resource Catalog → Installed → Plugins**. Open the **Event Inbox** project tab on a desktop supporting `workspace.editor.tabs` and panel protocol 1 (`>=0.1.93, <0.2.0`). An unsupported host may reject the package or leave the controls unavailable. The plugin requests no grants. It has no host actions, network, clipboard API, storage, tools or access to project or session data. Even with a remote project, the exchange stays on your desktop.

## Exchange one status

Use two private interactive POSIX terminals on the same trusted machine with Python 3.9+ and a UTF-8 locale. Use a password manager to generate a fresh random 256-bit shared key (64 lowercase hex digits). Enter it **only at the hidden key prompts**. Keep it out of shell commands, environment variables, logs, recordings, the panel and chat. Avoid clipboard history and discard the key after this exchange. Run this command once in each terminal from the repository root.

```sh
python3 -I -B examples/work-plugin-event-inbox/adapter.py
```

1. In the sending terminal, choose `send`, `task`, enter the key, then choose `done`. Wait for the invitation prompt. To review a check instead, choose `check` in both terminals and the panel. Allowed states are `running`, `done` and `failed`.
2. In the receiving terminal, choose `listen`, the matching type and the same key. Type `listen` to confirm. The adapter binds an OS-assigned port on `127.0.0.1`. Finish the entire exchange in at most 120 seconds.
3. Copy only the printed `port.expiry.id` invitation to the sender. Check the destination and status, then type `send`. The receiver verifies the request, closes its listener immediately and displays one `E1` line.
4. In **Event Inbox**, select the matching type and click **Allow one event**. Paste only the `E1` line. Click **Preview**, compare the entire line with the receiver and click **Confirm read and create receipt**. The panel checks structure, type, expiry and duplicate IDs. It cannot authenticate pasted data. Only the receiver verifies the webhook signature.
5. Copy the `R1` line into the receiver. Check the event again and type `read` to authorize the response. The sender verifies the signed `read` response on the original connection. Only **Verified read receipt** confirms receipt at the sender. This indicates a manual acknowledgment and makes no claim about task execution.

Click **Stop and clear** to discard the panel contents. Press **Ctrl+C** in both terminals to cancel. Closing, disabling or uninstalling the panel cannot stop a separately launched process or invalidate a copied receipt. The adapter still requires the exact receipt and terminal confirmation before expiry. On disconnect or failure the result may be unknown. Never retry automatically. Start a new exchange with a new key if needed. The panel retains up to 32 unexpired IDs per mount in memory to reject duplicates, including after clearing. Remounting clears that memory. Replay protection at the receiver is independent of panel state.

## Local protocol and limits

The invitation includes a Unix expiry in seconds and a fresh 128-bit lowercase hex ID. Both are public. One subscription permits 12 connection attempts, a two-second request frame deadline and one matching signed event. Each frame is bounded to 512 bytes. The private HTTP/1.1 profile accepts only `POST /event`, exact `Host: 127.0.0.1:<port>`, `Content-Type: text/plain`, canonical `Content-Length`, `Connection: close` and `X-Inbox-Signature`. All `Origin` headers, cookies, extra or duplicate headers, transfer encodings, queries and alternate targets are rejected. Rejections close the connection without echoing input. The sender makes a single manually confirmed loopback connection. No redirects, proxy or callback destinations are supported.

The ASCII body is exactly `type.state`. A successful response uses `HTTP/1.1 200 OK`, omits Host and appends `.read` to the body. Both signatures are lowercase HMAC-SHA256 over the ASCII strings `inbox-v1`, exact HTTP start line, invitation and body joined by single LF bytes, without a trailing LF. See `frame` and `signature` in the adapter. The panel receives only `E1.expiry.id.type.state` and returns `R1.expiry.id.type.state.read`. Manual lines contain no keys, signatures or port. Loopback HTTP provides no confidentiality. Use only these non-sensitive enums. Never send commands, URLs, paths, free text or private data.

## Offline checks

```sh
node tests/e2e/event-inbox.cjs
python3 -B tests/e2e/event-inbox.py --cli /path/to/rpi-work --browser
```

On macOS arm64, Python 3.15 and offline Chromium 156, the existing desktop bridge with a simulated native handler passed old-protocol, language, narrow layout, malicious input, expiration, teardown and remount tests. Temporary CLI installation, rejection of undeclared files, removal, reinstallation, two pseudo-terminals, real loopback, manual panel actions, rejection and signed receipt checks passed. Native desktop WebView interaction and other operating systems remain untested. The example uses existing extension points (OCP-01), restricts access and inputs (SEC-01–04, DAT-01–03), and documents offline and lifecycle coverage (QA-01, QA-02, QA-04, GOV-01, GOV-02).
