# Offline plugin bulletins and publisher profiles

[简体中文](plugin-bulletins.zh-CN.md)

Use `rpi-work` on the device with the installed plugin. Subscriptions are off by default. These commands have no timer, remote node, network fetch, plugin execution or automatic update. Each successful command prints one JSON object. An error goes to stderr and returns a nonzero exit code.

## Inspect a publisher

Use the exact registered ID from `rpi-work list`. The examples assume a stable release installed from a [local market](plugin-market.md) in `/opt/team-market`. Replace both the ID and directory with your own.

```sh
rpi-work plugin-publisher example.plugin
rpi-work plugin-publisher example.plugin /opt/team-market
```

The first form shows the registered ID, version and SHA-256. With an admitted [device policy v2](plugin-policy.md) record, `policyV2` also shows the pinned Ed25519 `rootKey`, delegated `publicKey` and `expiresAt` in Unix seconds. Compare keys independently. With no policy or an admitting v1 policy, `policyV2` is `null`. Denial, invalid policy or expiry stops the lookup. The command checks the registration without rehashing the installed files.

The optional absolute directory reads `author` from the matching local index row. Without a directory or author, the value is `null`. **`identity` is always `unverified`.** Release signatures cover the ID, version and archive digest. They provide no evidence of legal identity, authorship or the accuracy of catalog text. This command never subscribes or returns bulletin text.

## Subscribe and refresh manually

An administrator must first approve the installed release and its exact `local:` source in device policy v2. Use a protected local directory and protect the configuration directory and its parents against writes by plugins and untrusted users. Confirm the root key and review the original source independently. No command here edits trust, policy, grants or registrations.

```sh
rpi-work plugin-bulletins subscribe example.plugin
rpi-work plugin-bulletins status example.plugin
rpi-work plugin-bulletins refresh example.plugin /opt/team-market
rpi-work plugin-bulletins unsubscribe example.plugin
```

- `subscribe` creates `gpui-plugin-bulletins-v1-<ID>.json` under the device configuration directory. It stores a digest of the registration and keys plus a subscription generation. It stores no directory path, author or notice. A second subscription cannot overwrite the first.
- `status` reports whether the subscription exists (`subscribed`) and whether the current registration and policy still match it (`active`). It does not read the market.
- Each `refresh` reads `plugin-index.json` from the original absolute local directory. It requires the exact registered stable ID, version and SHA-256. It rechecks the registration, policy and subscription before printing. There is no cached fallback. `advisory` is plain text or `null`, and `withdrawn` reports the directory's withdrawal flag. **`verification: "unverified"` applies to both claims.** Treat text as data. Never execute commands or follow links from it. A missing advisory gives no assurance of safety. Withdrawal does not disable the installed plugin.
- `unsubscribe` removes the subscription even after uninstall or policy denial. After a key change, reinstall or registry revision change (including changes to another plugin), review the publisher again, unsubscribe and explicitly subscribe again. If the policy expires or denies access, consult the administrator. Do not remove policy to bypass a denial.

For an offline regression with a built CLI, Python 3 and Node.js, run `python3 tests/e2e/plugin-bulletins.py /path/to/rpi-work`. It uses an isolated temporary profile, a static TAR and ephemeral signing keys.
