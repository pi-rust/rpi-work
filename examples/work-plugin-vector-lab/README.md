# Vector Lab

[简体中文](README.zh-CN.md)

This local WorkrPi project tab ranks small, sanitized excerpts using vectors you enter. It demonstrates retrieval and citation review for a knowledge base. It has no enterprise connection, embedding service, answer generator, background process or host actions. It never reads files or conversations, injects context, creates drafts or sends data.

## Try a search

1. In **Local excerpts**, enter `Guide §1`, `Store the kit indoors.` and `[3,4]`. Choose **Add entry**. Add `Guide §2`, `Keep the kit dry.` and `[1,0]`.
2. Enter `[1,0]` as the query and choose **Search**. `[V2]` scores 1 and `[V1]` scores 0.6. Expand either citation under **Ranked matches** to inspect its saved text and vector. The labels are plain text. Verify the source and any quoted instructions yourself.
3. Try a minimum cosine of `0.7` or filter sources by `§1`. Changing a query field clears the previous results. Search again after changing a filter or saving a change.
4. Choose **Edit** beside an entry to update it under its existing ID. **Reset form** discards unsaved fields. To remove the saved entry select **Delete this entry…**, check the source and confirm. IDs are never reused in this document. Deleting the last entry releases the dimension constraint.

## Limits and interpretation

- Use JSON arrays of 2–256 finite numbers from the same vector space. The first entry fixes the dimension for all edits and queries. The panel cannot check model compatibility. Values use JavaScript double precision. All-zero vectors are rejected. Scaling before the cosine calculation avoids overflow for large finite values.
- Each source and optional source filter allows 160 UTF-8 bytes, each excerpt 4,096 and each raw vector 8,192. Source and excerpt are trimmed and required. The library holds up to 32 entries and 65,536 UTF-8 bytes of serialized JSON including IDs and vectors. A failed save leaves the library intact.
- Source matching uses a case-insensitive substring. The inclusive minimum ranges from −1 to 1 (default 0). Matches are sorted by decreasing cosine and then increasing ID. Top K is 1–32 (default 5). Ranking uses unrounded scores. Each numeric option allows 24 characters.
- The preview takes whole citations in rank order within the top K. A citation that does not fit is skipped and shorter ones can still fit. The budget is 1–8,192 Unicode code points (default 1,200), including IDs, sources, quote markers, separators and newlines. The summary also counts distinct included source labels and UTF-8 bytes. These measurements do not estimate model tokens or fees.
- Only the current panel document holds data. Hiding the tab may retain it. Page exit or port closure clears the view. New instances start empty. Enter only information you have already sanitized.

## Package and verify

Use a local WorkrPi desktop host `>=0.1.94, <0.2.0`. Package from this directory using POSIX ustar. No `pack.py` or build step is required.

```sh
COPYFILE_DISABLE=1 tar --format=ustar -cf example.vector-lab-1.0.0.tar plugin.json panels
```

The project tab uses `workspace.editor.tabs`, protocol 1 and an empty action map. The port receives theme and locale changes. The desktop plugin settings can import the archive without any panel capability grants.

Run `node tests/e2e/vector-lab.cjs` from the repository root with the existing tools Playwright Chromium installation. The offline test uses the desktop sandbox bridge, a simulated native handler and synthetic data. It covers validation, scoring, quotas, editing, deletion, citation review, language, layout, lifecycle and instance isolation. Native installation and desktop rendering require separate verification.
