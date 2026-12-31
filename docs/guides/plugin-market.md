# Release browser

[简体中文](plugin-market.zh-CN.md)

In **Settings → Integrations → Resource Catalog → Installed → Plugins**, open **Browse releases and sources**, select one source and choose **Load releases**. Start with stable releases. Preview versions require a separate choice. Changing source or channel discards the previous selection. No alternate source is queried when a request fails.

- **Publisher page** groups the same displayed name and verification status in this snapshot. **Official repository verified** means the bundled GitHub releases API provided a publishing account and TAR digest. It does not establish legal identity, code safety or the authenticity of a similarly named publisher elsewhere.
- **Collection** shows releases grouped by the selected source. **Compatibility matrix** compares versions of one plugin with the current WorkrPi version, OS and architecture. Search and filters still apply. Return to all releases to review a version. A missing constraint remains unknown. A declared mismatch blocks download. Every TAR still needs to pass the normal manifest and component checks.
- **Source security advisory** and release notes are plain text. A withdrawal disables download, review and offline export for that release. The browser rechecks the same source before transfer and after verification. Reload after a change or error. There is no continuous revocation feed. Existing installations and completed offline copies remain separate.
- The initial risk estimate is high for withdrawals, advisories or a declared background worker, elevated for other declared permissions or dependencies, and unknown otherwise. After reviewing a TAR, return to its card for the checked assessment. Background execution and native extensions are high risk, other requested capabilities and local resources are elevated, and the rest require standard review. No grade grants access. Review each plugin and permission independently.
- **Copy feedback template** puts the plugin ID, version and empty prompts on the clipboard. Review and redact the text before sharing. Verified repository releases also offer a button to open a blank issue form on GitHub. Opening it sends no draft or catalog data. Nothing is submitted automatically.

## Transfer a stable release offline

Choose **Download offline package** and select an existing destination directory. WorkrPi creates a new `workrpi-offline-…` subdirectory with the verified TAR and a minimal `plugin-index.json`. Transfer the entire subdirectory using an appropriate secure channel. The TAR, advisory, collection names and compatibility hints may contain private information. The export excludes account verification, source paths, release notes, user settings and grants.

On the second device, choose **Choose directory**, select the subdirectory, load releases, then download and review the local entry. Installation still requires confirmation. Dependencies are not bundled automatically. Check the original source for newer advisories before distributing a copy. A disconnected directory cannot learn about later withdrawals.

## Index authors

Schema 1 and previous schema 2 entries continue to work. For a local or HTTPS schema 2 `plugins` entry, the optional `review` object can contain the following fields. Older strict readers may reject an extended index. Keep a separate legacy index for those readers.

```json
{
  "review": {
    "work": ">=0.1.37, <0.2.0",
    "platforms": ["macos-aarch64", "linux-x86_64", "windows-x86_64"],
    "collections": ["Editors"],
    "advisory": "Update to the latest patched release.",
    "withdrawn": true
  }
}
```

Use the same SemVer requirement syntax as `engines.work` (128 bytes). Platforms use Rust `OS-ARCH` names, up to 16 entries of 48 bytes. Collections allow eight unique names of 48 bytes. Advisories are a single line up to 1,024 bytes. Omit absent values. An empty platform list adds no platform constraint. Unknown fields, control characters and bidirectional overrides are rejected. Only the selected directory is affected.

In the bundled GitHub repository, attach a release asset named `workrpi-advisory` with a plain text GitHub asset label for an advisory. Attach `workrpi-withdrawn` to withdraw that tag. The browser reads only the release metadata for these markers. Release body text and asset links cannot set the badge or withdrawal status. These rules apply to the release browser and its archive API. Other distribution paths require their own withdrawal handling.
