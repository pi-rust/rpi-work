# Node providers

**English** · [简体中文](provider-management.zh-CN.md)

Check the node in Settings → Models. Credentials, provider definitions and global defaults are independent per node. You can configure them before creating projects or sessions.

## Models and reasoning

In **Settings → Models**, check the node first. The desktop shows saved providers first on updated nodes. Model counts for providers without saved model definitions appear as discovery finishes. Search by provider, model ID or display name. Click the count to expand a provider. Each provider shows up to 5 models per page. Filter by **Recent** or **Favorites**.

1. Open **Settings → Models → Add Provider**. In **Basic mode**, enter the provider's key or choose **Sign in to subscription** or **Sign In** under **Subscriptions & Sign-in**. If the extension is missing, check the target node and click **Install rpi-provider**. For browser approval, click **Open Authorization Page**. WorkrPi discovers sign-in options from the current node. Follow the extension's instructions if it requests browser approval or a code. For ChatGPT / Codex, sign in on this computer and return to WorkrPi. The node saves the subscription automatically. For Google Antigravity, paste the callback URL or code and click **Finish Sign-In**.
2. In **Advanced mode**, choose **Add custom provider**. Enter its ID, URL, protocol and credentials. Select **Fetch Models**, check the models and click **Add to Draft**, or enter them manually. Each provider supports up to 128 custom models. **Select results** works across filtered pages and adds new models in list order until the remaining slots are filled. Updating existing models uses no extra slots.
3. Edit a model to check input types, reasoning and token limits. **Test connection and model** sends a short request that may incur charges. Select **Done Editing Model** or **Finish batch** to return to the form.
4. **Save Changes** and **Save Only** write the configuration. **Save and switch this session** also requests a switch after verification and updates the node default. For reasoning alone, apply the change to the session. The RPI composer lists both saved and loaded models. Selecting a new model reloads only the target session if it needs the new catalog and is idle. ACP sessions use their own agent’s model list.

On the RPI welcome screen, selections stay with the new draft for this node and project. Browsing creates no session. Sending the first message creates one and verifies the model, then the reasoning level. If verification fails, keep the draft and use **Verify New Conversation** before retrying.

The panel lists the selected agent’s models on the right and marks the current one with a check. Click or drag the slider at the bottom to adjust reasoning. In an RPI session, changing the model or reasoning level also updates the corresponding node default. Other sessions keep their selections. During a run, settings wait until idle. Click the undo icon (**Discard pending settings**) to cancel. To change only the default for new conversations, click **Change** beside **Global Default Model**.

[Message delivery and recovery](codex-interactions.md)

## Sign in or add a service

The picker combines the model catalog, the `/providers` inventory and OAuth registrations reported by the selected node. A provider can appear before sign-in even with no saved models. Refresh the Models page after updating extensions.

- Check the preset ID and choose **Save API Key** or save and choose a model. Standalone credentials for built-ins go into `auth.json`.
- Under **Subscriptions & Sign-in**, choose the provider, verify the node and click **Sign In**. The extension may reuse an existing login. Otherwise, verify the displayed domain and follow the browser instructions. For a device code, click **Check Sign-In** after approval. WorkrPi verifies the saved credential status and reloads the model list.
- Install any dependencies required by the extension on the execution node. A registration indicates that a sign-in flow exists. The extension checks account access during login. Older nodes that omit OAuth capabilities retain their original login options.
- For Codex, keep the dialog open while signing in. WorkrPi receives the redirect on this computer’s loopback port `1455`, even when you use a remote node. If the port is busy, close other Codex sign-in windows and retry.
- Node-side rpi handles OAuth. The entries are `openai-codex` and `antigravity`, separate from the `openai` key. Antigravity requires `RPI_ANTIGRAVITY_OAUTH_CLIENT_ID` and `RPI_ANTIGRAVITY_OAUTH_CLIENT_SECRET` in the extension build or node environment.

On the same connection the picker keeps its last list visible during refresh. Switching nodes or reconnecting starts a new lookup. The node shares overlapping model scans and checks the registration again at sign-in. After a timeout, refresh Models to verify the current state before retrying.

### WorkBuddy China subscription

Check the `rpi-provider` version loaded on the node running `rpi`. WorkrPi and the extension update independently. An entry in the picker confirms registration only.

- **Native integration** ([upstream PR #682](https://github.com/pi-rust/rpi-extension/pull/682)) connects to Tencent over HTTPS without Node.js, npm or the Agent SDK. Sign in once after upgrading because a legacy SDK account identifier cannot authorize a direct request. This integration targets the public mainland service. Follow the requirements of the installed extension until the native build is available on your node.
- **SDK bridge** (for example `rpi-provider 0.1.20`) requires Node.js 22 on the node process’s `PATH` and a compatible SDK under the agent directory’s `workbuddy` subdirectory. See the [legacy instructions](https://github.com/pi-rust/rpi-extension/blob/rpi-provider-v0.1.20/packages/rpi-provider/README.md). The old `rpi-providers 0.1.10` lacks this registration.

Refresh Models, select WorkBuddy, verify the domain, approve in the browser and click **Check Sign-In**. Check again if approval is still pending. After switching accounts reload the model list in existing sessions.

### Custom providers

Use a unique ID, display name, base URL and `anthropic-messages`, `openai-completions` or `openai-responses`. Ollama, llama.cpp and LM Studio may appear locally. Leave the key empty for unauthenticated services. For a remote node, save the address first and fetch models from Manage so the node can reach it.

Filter by ID and selected or missing models, select across pages and opt into updating existing parameters. Verify names, reasoning, ordered levels, text/image inputs, context and maximum output. Missing capability fields preserve values. Batch editing handles reasoning, context and output. Saved credentials test from the node and newly entered keys test from desktop. Save changed protocols or addresses before testing with node credentials.

## Verify and remove

Wait for readback of revision and fields. Refresh before retrying unknown writes. Credential status indicates source and type only. For older nodes or changes to existing models and credentials, choose **Reload Idle Hosts** once runs and queues have cleared. Environment, launch arguments and built-ins can affect it. Confirm the intended session after switching.

**Delete Configuration Credentials** clears only `models.json` / `apiKey`, keeping headers, models and settings. **Delete Authorization Credentials** clears the corresponding `auth.json` entry. Confirm the source first. Replacing an authorization key may overwrite subscription login. Revoke OAuth separately at the provider. Undo a pending model removal before saving. Removing a custom provider deletes its definition and embedded credentials while preserving independent authorization.

## Files, concurrency and privacy

The owner captures absolute `RPI_CODING_AGENT_DIR` or the native default `~/.rpi/agent` at creation. Invalid configuration fails. Definitions and credentials replace one file atomically per operation. Unknown fields, object order and advanced fields for matching model IDs survive. Comments and layout may change. IDs cannot be renamed directly. Removed or replaced IDs lose advanced fields. Unsupported protocols, missing metadata, incompatible types and duplicate keys block editing. Correct the node file first. Saving leaves the runtime version untouched.

The opaque revision covers both files and an owner salt. External writes or restarts invalidate old revisions. Owner gates, leases, cross-owner locks and pre-write checks coordinate cooperating writers. Private staged files are synced before replacement. Unix files use 0600 and Windows inherits ACLs. Protect plaintext credentials. Links, reparse points, special files, oversize inputs and invalid paths are rejected.

Remote model providers require HTTPS. HTTP is limited to `localhost`, `127.0.0.1` and `[::1]`. You can still edit a saved remote HTTP address. Change it to HTTPS before saving, fetching models or testing the connection. Keep any API path prefix. Omit credentials, whitespace, backslashes, queries and fragments. Saving checks the URL locally without contacting the service. If a previously saved URL fails validation, correct it in the provider form before saving changes. New API keys go into the node’s system credential store. `auth.json` and `models.json` contain a native `!command` reference to the WorkrPi executable and an opaque account identifier. The key itself never enters the command. The node reads back the new entry before replacing the file and verifies the published configuration before removing the old entry. If the system credential store is locked, unlock it and refresh the catalog to check the result. After an interrupted cleanup, the next authorized write to the same provider and credential location checks the current configuration and resumes cleanup. The recovery record contains only account identifiers. After a move on the same computer, clearing or rotating a key still checks the original config directory, provider and credential location before cleaning up the old entry. Cleanup never runs the previous executable. Existing literals, OAuth records and custom headers remain in place until explicitly replaced or removed. To migrate a literal, re-enter the key in its original location and save. If you move the executable or the agent directory, save the key again. Restart active native hosts after rotation to discard cached credentials. Existing keys and headers stay redacted. Secret drafts are cleared on submit, cancellation, target change or unmount. Recover only nonsecret drafts. Timeouts block further writes pending refresh. Use trusted HTTPS or a secure tunnel for remote administration.

## API and tests

Under `/api/v1/providers`, GET returns the redacted catalog and revision. Add `savedOnly=1` to read saved configuration and defaults without scanning runtime models. Older nodes ignore this flag and return the full catalog. POST requires `expectedRevision`. Use `?modelCapabilities=1` for full metadata. POST `/probe?modelCapabilities=1` with `models` returns capabilities or IDs on older nodes. GET `/available` lists supported IDs. With `?authCapabilities=1`, a new node returns `providers` and `oauth`. An empty OAuth list indicates no registrations. A null value indicates missing runtime support. POST `/subscription/oauth` with `begin` or `exchange` to receive `interaction` or `authenticated`. Use `/subscription/cancel` to cancel. Keep authorization URLs, codes and callbacks out of logs. POST `/release-idle-hosts` with `{}`, `/install-extension` with explicit consent or `/subscription/{start,exchange,cancel}` for OAuth.

[Contract](../../crates/foundation/work-node-api/src/api/providers.rs) · [Owner](../../crates/node/work-node-runtime/src/workspace/providers.rs) · [Client](../../crates/client/work-client/src/providers.rs) · [Desktop](../../apps/work-desktop/src/provider_settings.rs) · [File tests](../../crates/node/work-node-runtime/src/workspace/providers/tests.rs) · [Service tests](../../crates/transport/work-node-service/tests/provider_management.rs) · [Workspace tests](../../tests/README.md)

Check real account authorization, model availability and costs on the target node.
