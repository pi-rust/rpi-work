# Generate a desktop plugin manifest

[简体中文](plugin-authoring-desktop.zh-CN.md) · [Plugin specification](work-plugin-spec.md)

In the current project, choose **Developer tools → Plugin authoring** in the workbench header. Developer tools appears when a terminal, debug or test plugin entry is available in the project. Only choosing **Plugin authoring** opens the directory. The workbench stays unchanged without a matching plugin.

## Build a single-file scaffold

1. Choose an area and search by canonical slot ID or by an English or Chinese area name. For example, select **Browser**, enter `toolbar` and click `browser.toolbar`. Clear the query and select **All** to restore the full list.
2. Review the purpose, scope and support for native components, live items and context actions. The directory uses the running host’s `UiSlot::ALL` registry of 277 top-level slots. The count is independent of installed or visible contributions. The nested component example also uses `slots.contributions` to target home cards.
3. Edit the plugin name and inspect the read-only preview and `plugin.json`. Each edit regenerates the file and runs `Manifest::validate` against the current desktop version. The name must be nonblank and at most 120 UTF-8 bytes. Copy is unavailable when validation fails. Slash commands, completions and shortcuts retain sample values that meet their syntax requirements.
4. Click **Copy plugin.json**. Create a new directory and save the clipboard contents as `plugin.json` in UTF-8. Replace `demo.*` with your unique ID. Review the name, commands, shortcuts, sample tool name and `engines.work`, which pins the sample to the current desktop version. Follow the [plugin specification](work-plugin-spec.md) to review and package the file at the archive root.

The generator prefers a single static entry. When an action is required, it adds an inspector panel in the same scope and an `openPanel` action pointing to that panel. The browser toolbar example also declares an icon. The template requests no background script, external dependencies or extra permissions. The preview shows a sample label and behavior summary. Actual visibility depends on the active view, binding, enablement and grants.

## Inspect parameters and exit

Choose **Simulate read access** to inspect the selected row from the local `plugins.slots` registry with empty arguments `{}`. This reads only host definitions and passes no plugin ID. **Revoke simulation** clears the result. The switch affects only the current preview and leaves actual grants unchanged. The workbench never runs plugin code, populates templates with observed arguments, accesses the network, writes project files or installs plugins.

**Slot directory** preserves the filter and discards the current template. **Back to calls** exits authoring. Press `Esc` or close the drawer to discard temporary edits. Reopen the tool after changing the project, node, session or plugin registry revision. A manifest you copied remains on the system clipboard.
