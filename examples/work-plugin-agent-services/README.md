# Agent desk

[简体中文](README.zh-CN.md) · [SDK guide](../../crates/foundation/work-plugin-api/sdk/AGENT-SERVICES.md)

Build from the repository root using Python's standard library. Choose a fresh output directory. The packer refuses to replace existing archives.

```sh
out=$(mktemp -d "${TMPDIR%/}/agents.XXXXXX")
python3 examples/work-plugin-agent-services/pack.py "$out"
```

On a desktop with background support, import the two providers, then the consumer. Review the exact grants separately. All three require `background.run` and activate on demand. For CLI installation repeat `--grant-background` per background permission and use `--grant-panel desktop.runtime.message` only for the desk.

| Archive and plugin ID | Additional background grants |
| --- | --- |
| `clean.tar` · `example.agent-clean` | `background.services.provide`, `background.services.bind`, `background.connect.example.agent-desk` |
| `count.tar` · `example.agent-count` | `background.services.provide`, `background.services.bind`, `background.connect.example.agent-desk` |
| `desk.tar` · `example.agent-desk` | `background.services.call`, `background.services.resolve`, `background.connect.example.agent-clean`, `background.connect.example.agent-count` |

Open **Agents · 协作** in a local project's inspector. Opening the tab makes no calls. **Discover** binds the three required capabilities for up to 45 seconds. Filter by plugin or capability, select one and click **Run selected**. Alternatively enter `  two   words  ` and click **Run team**. Check `two words`, then confirm the word and character counts separately. Expect `2` and `9`. Word boundaries are whitespace. Character counts include spaces and use Unicode code points.

Only the entered sample (up to 1024 UTF-16 units) and the cleaned result go to the selected providers. The panel keeps results until the next discovery or close. Each panel has its own random ticket. Up to eight pending tickets share the device worker. Cancellation drops further steps and ignores late replies. Closing the panel clears the UI and leaves abandoned work to expire without execution. A provider reload or revoked grant can invalidate the next step. Check outcomes and rediscover manually. No storage, models, project reads, network, messages to other users or external commands are used.

## Offline checks

```sh
node --test crates/foundation/work-plugin-api/sdk/agent-services.test.mjs
node tests/e2e/agent-services.cjs
cargo test --locked -p work-host --features background --test plugin_workers
```

The browser test requires preinstalled Playwright and Chromium. It runs the packaged modules and desktop bridge with simulated device transport. The last command runs the actual isolated QuickJS workers, including asymmetric denial, reload, cancellation and revoked grants.
