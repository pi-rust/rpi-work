# Device policy for plugin archives

[简体中文](plugin-policy.zh-CN.md)

A device administrator opts in by placing a regular UTF-8 JSON file named `gpui-plugin-policy.json` in the host settings directory beside `gpui-plugin-archives*.json`. Protect the directory and its parents from untrusted writers, including plugins. Publish changes by atomic replacement. Deleting the file restores the previous unmanaged behavior. To suspend all archive approvals, keep the file in place with an empty `allow` array. Missing, unreadable and expired policies have different effects. Only a missing file disables enforcement. A malformed, linked, unreadable or expired file blocks admission.

## Approve a release

1. Review the final uncompressed USTAR archive and its root `plugin.json`. The publisher runs the offline tool with the exact ID, full version and archive path. Supply an Ed25519 PKCS#8 PEM through standard input from a protected source outside the project. Keep private keys out of command arguments, plugins, repositories and logs.

   ```sh
   node scripts/ci/plugin-sign.mjs example.plugin 1.0.0 ./example.plugin-1.0.0.tar < "$PROTECTED_KEY_FILE"
   ```

2. The tool prints five public fields. It signs bytes with the supplied identity and does not parse the manifest. Independently authenticate the publisher's raw public key and compare the SHA-256, ID and version with the reviewed archive. Use only the administrator-approved key. Never import trust from an archive or catalog.
3. Replace all placeholders below. Set `expiresAt` to the intended UTC Unix timestamp in seconds. Use a reliable device clock. Set a `versions` requirement for each exact approved release. The example expiry is illustrative.

```json
{
  "schemaVersion": 1,
  "expiresAt": 1893456000,
  "deny": ["blocked.plugin"],
  "allow": [{
    "id": "example.plugin",
    "versions": ">=1.0.0, <2.0.0",
    "version": "1.0.0",
    "source": "https://catalog.example.invalid/private/plugin-index.json",
    "sha256": "<lowercase SHA-256 of the entire tar>",
    "publicKey": "<trusted raw Ed25519 public key in standard Base64>",
    "signature": "<detached Ed25519 signature in standard Base64>"
  }]
}
```

## Enforcement and limits

- Denials cover published ID aliases and take precedence. Unlisted identities and development reloads are denied. Each allowed version must satisfy its Rust `semver` requirement and match the signed identity exactly, including build metadata. Add a separately signed entry for every update or rollback. Duplicate canonical ID and version pairs, unknown fields and invalid signatures invalidate the whole file. The file limit is 256 KiB with at most 128 approvals. Each version and requirement is limited to 64 bytes.
- `source` must exactly match the registration identity. Use the canonical HTTPS index URL for an official or private catalog, `local:` followed by the selected directory's lowercase SHA-256 identity, or `direct` for an archive without a registered source. URLs cannot contain credentials, query, fragment, percent escapes, traversal or path parameters. Keep secrets out of paths. The source restriction compares registration metadata and makes no network requests.
- The signed ASCII payload is `workrpi-plugin-v1\n<ID>\n<version>\n<sha256>\n`, with each `\n` representing one LF. The administrator controls source, expiry, key binding and version constraints locally. Policy does not grant plugin capabilities or replace host archive validation. Anyone able to remove the policy can disable it. Protect against rollback with device administration.
- Replace the file to revoke a key or release. Every check rereads the policy and tests expiry and the current registration. Checks do not cancel previously accepted work. Stop active plugins when immediate termination is required.

Run `node --test scripts/ci/plugin-sign.test.mjs` and `cargo test --locked -p work-host --lib plugins::policy::` offline with dependencies already available.
