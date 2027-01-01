# Review two model tasks and hand selected results to a third agent

[简体中文](agent-team.zh-CN.md) · [Manifest](../../examples/work-plugin-agent-team/plugin.json) · [Panel](../../examples/work-plugin-agent-team/panels/team.html) · [SDK](../../crates/foundation/work-plugin-api/sdk/README.md)

Agent Team is a standalone local project panel. Each role runs a single text request. The panel uses no tools, reads no sessions or project files, stores no answers and never forwards results automatically. Enter only material you can share with the selected provider. Approving a request may incur charges.

## Setup and use

Follow the [SDK packaging guide](../../crates/foundation/work-plugin-api/sdk/DEVELOPMENT.md) for `examples/work-plugin-agent-team`. Use a host in `>=0.1.94, <0.2.0` with all four capabilities below. Review the archive and origin before installing. Open it from the project menu or inspector. Agent Graph remains available offline.

1. Click **Read saved models**. `desktop.models.capabilities` returns allowed saved provider and model IDs, text and reasoning flags, context size and output limits. Unspecified limits show `?`. The panel filters out known incompatible inputs and insufficient limits. **Require reasoning support** keeps only explicit matches. Configuration alone cannot verify service availability.
2. Choose models for the author and critic and enter their exact prompts. Set the estimated cost ceiling per request. Each prompt allows 6,912 UTF-8 bytes. The output allowance is 1,024 tokens within a total budget of 8,192 tokens. Estimates use configured prices. Missing rates cause rejection. Providers determine actual charges. Running all three roles incurs separate charges.
3. Choose **Request both tasks**. Each `desktop.models.stream` request requires host confirmation. The node can process the approved calls concurrently. Rejecting one leaves the other independent. `desktop.models.read` reads only streams owned by this panel, using byte cursors. The panel shows reported usage and cost estimates or indicates missing usage.
4. Select completed outputs and click **Copy selected outputs to review draft**. Review and edit the draft, select a model and request review separately. Only the final reviewed text is sent. Clear any existing draft manually before copying.
5. Use **Request cancellation** through `desktop.models.cancel` during generation. Check the actual outcome after timeouts, disconnection or incomplete responses. No request is retried automatically. Use **Clear panel** after settlement to start another round. Closing the panel discards results.

## Offline verification

Run `node tests/e2e/agent-team.cjs` to exercise handoff, cancellation and late replies using offline Chromium and the production bridge. Run `python3 tests/e2e/agent-team.py CLI DESKTOP_TEST_BINARY` with absolute paths to the local CLI and the desktop test executable built with `ui-tests`. The fixture isolates configuration and uses a loopback server which waits for both requests before responding. The test supplies approval decisions. It requires no real account or paid service.
