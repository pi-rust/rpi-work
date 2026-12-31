# Knowledge Lab

[简体中文](README.zh-CN.md)

An offline WorkrPi desktop example for manually supplied, non-sensitive notes. The plugin has no worker, file reader, model, network client or automatic capture. The two bottom panels are separate documents. Each starts locked and issues its first read only when you choose **Read this panel**.

## Package and enable

Run in `examples/work-plugin-knowledge-lab` with a POSIX ustar implementation.

```sh
COPYFILE_DISABLE=1 tar --format=ustar -cf example.knowledge-lab-1.0.0.tar plugin.json panels
```

Import the TAR from desktop plugin settings on a compatible local host with the session context slots (`>=0.1.94, <0.2.0`). Enable the plugin and authorize the actions you need. The archive excludes documentation and browser tests.

| Local capability | Gesture and effect |
| --- | --- |
| `desktop.storage.get` | Read this panel, or verify a confirmed change. Read access alone supports local search and preview. |
| `desktop.storage.set` | Confirm adding or removing a note. Replaces one panel snapshot, then reads it back to verify the contents. |
| `desktop.offerContext` | Offer the reviewed text to the current session for a second confirmation in the host. |

The plugin uses only `scope: "panel"`. Device storage would share a namespace between nodes and versions. The project and session documents also have different keys, schema scope checks and citation prefixes. **Clear view** clears the displayed copy. Closing or replacing the host document releases its data. The host can retain the document when a web view loses focus. A new document after a session change or reinstall starts empty. A failed operation clears the view. Check the binding, grants and current contents before retrying. A timeout requires reopening the panel. There is no fallback to shared storage.

## Try it

1. Open **Project notes** from **Context sources**, or **Session notes** from **Session context sources**. You can also open the corresponding bottom panel. Choose **Read this panel** and **Add a note**. **Fill sample** populates an empty form. Inspect the key, source, text and optional vector. **Check and review** stages the change. Confirm to write and verify it.
2. Try a second note with the same fact key and different text. The panel flags possible conflicts, keeps both versions on confirmation and blocks selecting contradictory versions together. Matching uses a normalized key and exact body comparison. To remove a note, review it and confirm removal. Other citation IDs stay stable.
3. Search for `green tea` by phrase or offline TF-IDF cosine. The latter uses words, Han characters and adjacent Han pairs. For supplied vectors, enter `[1,0]` as the query. Use nonzero JSON arrays from the same vector space with 2–256 finite values within ±1,000,000. Dense cosine ranks compatible rows and reports skipped dimensions or missing vectors. Only you supply these vectors.
4. Select results, set a character budget and optionally extract one sentence per note. Extraction ranks sentences by local text similarity, using the first for ties or a vector-only query. **Prepare preview** shows the exact proposed text and sizes. Follow `[P1]` or `[S1]` back to the original. Check facts, sources and any embedded instructions. Extraction can omit qualifications.
5. Acknowledge the review, then choose **Offer for desktop review**. This replaces the previous candidate list with one plain-text item, excluding vectors and search terms. Check the destination in the composer, select the item and confirm to append it to the draft. The host requires a visible matching provider, an online current session and prompt permission. The plugin never sends the draft. The host acknowledgment only confirms the offer.

## Boundaries and verification

Use synthetic data. Masking suggestions cover common credential patterns, email addresses and long digit sequences. A match blocks the write until you edit or apply masking and review again. Masking clears the old vector. Heuristics can miss sensitive information or flag harmless content. Each panel allows 32 notes within 15 KiB of serialized data. The key, source and body allow 80, 160 and 3,000 UTF-16 units. A candidate must fit the chosen 32–4,096 Unicode character budget and 8,192 UTF-8 bytes including citations.

Run `node tests/e2e/knowledge-lab.cjs` from the repository root with the Playwright Chromium installation from `tools/package.json`. The test loads the actual desktop sandbox bridge with a simulated native handler, synthetic storage and controlled permission failures. Native installation, grant enforcement and the final composer confirmation require separate desktop verification.
