# Local project index

[简体中文](README.zh-CN.md) · [Host vault contract](../../docs/guides/plugin-data.md)

This offline desktop plugin turns manually entered project memory into cited excerpts for retrieval-augmented generation (RAG). It can condense selected entries into sentences. It never scans files, reads conversations or drafts, calls models, connects to the network, injects context or runs session compaction. Use non-sensitive examples and keep credentials out of the panel.

## Install and open

From `examples/work-plugin-local-index`, use a tar implementation with POSIX ustar support. Package only the manifest and panel files.

```sh
COPYFILE_DISABLE=1 tar --format=ustar -cf example.local-index-1.0.0.tar plugin.json panels
```

Use a local desktop host with vault support (`>=0.1.94, <0.2.0`). Import the TAR in plugin settings, enable it and grant individual capabilities as needed. Open Local Index in the bottom panel or under Context sources in the composer. Both `workspace.bottom.panels` and `composer.context.providers` are project scoped. Session entries in `context.source.providers`, `context.memory.sections` and `context.compression.actions` only navigate to the same project panel. The compression action appears when supported. Sessions in this project share one document. Navigation does not pass session contents.

## Try it

1. Click **Read / verify** and confirm `desktop.vault.get` in the host. A new partition starts empty. Each new panel requires an explicit read.
2. Enter “Guide §3” as the source, “Brewing temperature” as the fact key and “Water quality matters. Brew green tea at 70°C.” as the text. Review changes, confirm the document and approve `desktop.vault.set` in the host. Click **Read / verify** to compare the saved version and contents.
3. Reusing a source and fact key replaces the text and keeps its citation number. Identical text for the same fact is deduplicated across sources. A different source suggesting “Brew green tea at 90°C.” for that fact is flagged as a conflict. Both versions remain available. Source and key comparison uses Unicode NFKC, lowercasing and collapsed whitespace. Changing either field looks up or creates the new pair. Remove the old entry separately if needed.
4. Search for “green tea” or leave the query blank to list all entries. The in-memory inverted index covers source, key and text. It weights rare terms more heavily and matches words, Han characters and adjacent Han pairs. Edits reindex only changed entries. A fresh panel rebuilds from the document on explicit read. Choose only one version of a disputed fact.
5. Select results, adjust the character budget and preview full text or one sentence per entry. Extraction picks the sentence with the most query terms, breaking ties in reading order. Follow citations such as `[P1]` back to the panel text. Check for missing qualifications and embedded instructions before acknowledging the preview. **Offer for host preview** calls `desktop.offerContext` with one plain-text candidate matching the preview. This replaces the previous batch. Verify the current session, select the item and confirm in the composer to append it to the draft. The host requires a visible provider and an online session with prompt access. The plugin never sends a message.
6. **Review removal** removes one entry after saving the remaining document. **Review deletion** shows the entire document. Confirm deletion and approve `desktop.vault.clear` in the host to delete only this partition’s document. Its version remains. Click **Read / verify** to verify deletion. **Clear view** discards local edits and the in-memory copy. It leaves stored data intact and cannot cancel a request already submitted.

## Limits and verification

- The local configuration, plugin archive digest and project identify a partition with one encrypted document. The host controls partition selection and manages the key in the system credential store. Uninstalling retains the data. Reinstalling the same archive and granting access again can restore access. A different archive starts empty. Approve reads only for trusted plugins because the panel receives the decrypted document.
- Each save sends `expectedVersion` and replaces the whole document. The compact JSON request including the version must fit in 15 KiB. Up to 48 entries are supported. Source, key, text and query accept up to 160, 80, 6000 and 160 UTF-16 units respectively. The candidate including citations and warning must fit in 32–4096 Unicode code points as budgeted (default 800) and 8192 UTF-8 bytes. Reduce the selection if necessary.
- Older hosts may reject unknown capabilities at installation. Remote bindings, revoked access, version conflicts, invalid replies and verification mismatches prevent further use. Failed requests clear the view including unsaved edits. Reopen the panel after a timeout or clearing the view during a request. Read again to check what happened before retrying. There are no automatic reads, retries or plaintext fallbacks.
- Run `node tests/e2e/local-index.cjs` at the repository root with the Playwright installation under `tools`. Offline Chromium loads the desktop sandbox bridge with simulated native storage, permissions and replies. Tests cover incremental changes, conflicts, budgets, hostile documents, late replies after revocation, partition isolation, reinstall and unsupported actions. Verify native installation, encryption, system confirmation and final draft insertion separately on desktop.
