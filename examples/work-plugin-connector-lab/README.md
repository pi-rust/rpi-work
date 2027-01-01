# Connector Lab

[简体中文](README.zh-CN.md) · [SDK, service map and limits](../../crates/foundation/work-plugin-api/sdk/CONNECTORS.md)

Open **Connectors** in the desktop inspector. The device panel uses synthetic counters for 11 development, 11 office and 9 AI candidates. It has no text input, host actions, network, background process, credential access, model use or storage. Only the language and theme come from the desktop. A grant affects one pair of sample service and sample account in this open panel.

1. Select GitHub and A, leave **Total** and 30 seconds selected, then click **Grant sample access**. The subset stays disabled.
2. Choose **Prepare · Total**. **Check receipt** shows a pending review. **Confirm preview** reveals 12 sample pull requests. No action is delivered, even after confirmation.
3. Switch to B. Its history starts empty. Choose **Total + subset** and grant access. Prepare the detailed view and confirm to see 13 pull requests, including 4 awaiting review. Return to A to see its own history while its grant lasts.
4. Prepare three requests within 60 seconds to see the rate limit. Replacing the grant clears receipts and retains the limit. Expand **Recent local events** for the latest eight event codes. **Revoke**, expiry and **Disconnect** discard receipts. **Reconnect** requires another explicit grant. Closing the panel clears all state.

## Package and verify offline

From the repository root with Python 3, Node 22 and the project's existing Playwright and Chromium installation, write to a fresh temporary directory. The packer embeds the SDK directly and emits deterministic USTAR on standard output. Import the TAR as a local desktop plugin without granting permissions.

```sh
out=$(mktemp -d "${TMPDIR%/}/connector-lab.XXXXXX")
python3 examples/work-plugin-connector-lab/pack.py > "$out/connector-lab.tar"
node --test crates/foundation/work-plugin-api/sdk/connectors.test.mjs
node tests/e2e/connector-lab.cjs
node tests/e2e/connector-lab.cjs target/debug/rpi-work
```

The final command requires an existing compatible CLI. It uses a separate temporary home, checks refusal of an undeclared network grant, compares the installed compiled document byte for byte, then removes and reinstalls the archive. The browser test mounts that archive through the desktop bridge in offline Chromium at 320 px, checks both languages and protocol mismatch, and requires zero browser requests and zero host actions. These checks do not cover native WebKit or any external provider.
