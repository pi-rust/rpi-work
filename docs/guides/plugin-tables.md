# Native trees and tables in desktop plugins

[简体中文](plugin-tables.zh-CN.md) · [Component slots](work-plugin-outlets.md) · [Plugin SDK](work-plugin-spec.md)

## Choose the interaction

- `tree` starts expanded. Click a branch to hide its descendants. Expanding it again preserves nested folds. Rows use preorder, with the first root at depth 0. Depth can increase by one per row up to 4. Equal labels are independent.
- `table` is read-only. The header stays above the scrolling GPUI list. Only visible rows and rows needed to measure the list are rendered.
- `tablePreview` lets the user try local changes in `workspace.tasks.items` and `plugin.detail.sections`. It accepts the same rectangular data as `table`, with extra checks for sensitive prompts. Older hosts reject this new kind. Target a compatible host in `engines.work` or keep using `table`. Rust consumers with exhaustive matches on `UiComponent` need a `TablePreview` arm.

For example, add this entry to the manifest's `contributions` array.

```json
{
  "type": "ui", "id": "estimate", "title": "Estimate",
  "slot": "workspace.tasks.items", "scope": "project",
  "component": {
    "kind": "tablePreview", "columns": ["Task", "Hours"],
    "rows": [["Review", "2"], ["Test", "3"]]
  }
}
```

Select a cell to open the editor. **Preview** changes the displayed value on this device. **Cancel** discards the open edit. **Reset all** restores the supplied rows. Finish IME composition before previewing. Use nonempty, single-line values of at most 160 UTF-8 bytes. This limit also applies to headers and tree labels. Trees and tables accept 1–24 rows. Tables accept 1–5 columns and require every row to match the header width.

The editor has no submit action. It never writes back to the source or passes changes to a plugin, tool or session. Keep secrets out of the editor. Edits last only while the same component is mounted. Changes to the title, columns, binding, connection, registration, grants or active publication invalidate the preview. Republishing identical content also resets it.

## Show the actual data state

An authorized publisher can replace the same contribution using the existing `desktop.setUiItems` or `desktop.patchUiItems` protocol. Use `empty` for a confirmed empty result, `alert` with `level` set to `info` during an actual load, and `alert` with `level` set to `error` for a reported failure. Publish the table again after recovery. The host does not infer progress or retry a request. A rejected update leaves the last accepted publication intact. Revoking publication access removes the override and restores the visible manifest component if present. Static previews require no new grant.

## Group and inspect rows

`pivotTable` is an optional static component for `workspace.tasks.items`, `plugin.detail.sections` and [message cards](plugin-message-cards.md). Declare `engines.work` as `>=0.1.94, <0.2.0`. Older hosts reject this kind. Use `table` for an older target. Rust consumers matching every `UiComponent` variant need a `PivotTable` arm.

```json
{"kind":"pivotTable","columns":["Team","Status"],"rows":[["API","Open"],["API","Done"],["UI","Done"]]}
```

Supply 2–5 distinct column names and 1–24 rows of matching width. Each heading and value must be a nonempty single line of at most 160 UTF-8 bytes. The first column groups equal text. Group names are sorted case-sensitively. Bars show the fraction of all rows in each group. Select a name to view matching records in source order. Groups and records use four rows per page. Return to the group page or click the column name to cycle through axes. Selection stays local to this mounted view. Live replacement and submission are unsupported. The [sample](../../examples/work-plugin-message-cards/plugin.json) needs no additional permission.
