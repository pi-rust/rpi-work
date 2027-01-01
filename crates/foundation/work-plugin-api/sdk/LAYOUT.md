# Visual workbench for WorkrPi plugins

[简体中文](LAYOUT.zh-CN.md) · [Studio](STUDIO.md) · [SDK setup](DEVELOPMENT.md)

Use a trusted checkout with Node 22.13+ and the locked offline Rust dependencies. Start with any valid source directory, including a panel project. To make a disposable example from the repository root, run the following commands.

```sh
sdk=crates/foundation/work-plugin-api/sdk
scratch=$(mktemp -d "${TMPDIR%/}/cards.XXXXXX")
node "$sdk/dev.mjs" init "$scratch/demo" --id example.demo --template card
node "$sdk/dev.mjs" studio "$scratch/demo" --against 1.0.0
```

Open the private loopback URL and select **Visual workbench**. The initial Package view and Manifest editor still work as before. Studio selects English or Simplified Chinese from the browser locale. A tar input is read-only. Switch to a directory for validation and downloads. Keep the URL private and press Ctrl+C to stop the server.

## Build a card project

1. Set a lowercase dotted plugin ID, a name and a stable `major.minor.patch` version. This draft starts empty and independently of the source package. Switching tabs, disconnecting or replacing the source clears it.
2. Click **Tasks** on the desktop map to add progress. Search across 18 presets by name, canonical slot, alias or scope. The map shows presets present in this checkout. **Slots** lists the full registry. Each preset chooses a fixed device, project or session scope.
3. Drag **+ Badge** onto **Goal status**. Click a component to add it at the selected location. With no selection, the first available preset is used. Drag a card onto a location to move it, or onto another card to reorder it. For keyboard editing, focus the card title button, press Enter, then use **Location**, **Up**, **Down** or **Remove**. Manifest `order` starts at zero. The desktop decides when each slot is visible.
4. Select the progress card and bind `build.percent`. Bind the badge to `build.state`. Change **Build stage** and watch both cards. **Append stage** adds the selected stage to a mock workflow of up to 32 steps. **Undo stage** removes the last one. **Step through** shows one step per click and wraps to the beginning. The arrow indicates the next step. No jobs run.
5. Review **Generated plugin.json** and select **Check & download source**, or choose **Validate project** to see the result first. Both check the generated plugin with the existing inspector. Downloads require primary-host acceptance and a matching SHA-256. Additional `--against` results are reported separately. Editing the project or changing the sample stage invalidates the result.

| Component | Editable values | Sample fields |
| --- | --- | --- |
| Progress | Integer from 0 to 100 | `build.percent` |
| Badge | Label | `build.state`, `build.tasks` |
| Metric | Label and value | `build.tasks`, `build.state` for the value |
| Alert / empty state | Message, plus level for alerts | `build.state` |
| List | 1–24 items, one per line | `build.steps` |

Only fixed local samples are available. Returning to **Static value** restores the manual value. Export captures the displayed literals. There are no expressions, live bindings or workflow definitions in the plugin. Use at most 32 cards. UTF-8 bounds are 64 bytes for ID and version, 120 for name and title, 160 for a cell, 512 for a message, and 64 KiB each for the request and manifest. Use single-line fields, except for list separators.

## Download and check

- `project.tar` contains `plugin/plugin.json`, `plugin.test.mjs`, `README.md`, `LISTING.md`, `PERMISSIONS.md` and `acceptance.json`. The fixed Node tests check structure, identity, order and locations. Review and run them yourself. Keep the documentation and tests outside `plugin/`.
- `plugin.tar` is the inspected POSIX ustar plugin with only `plugin.json`. The manifest and report are also available separately. The digest covers `plugin.tar`. The report includes the host matrix, declared slots, empty permissions and dependencies, and unrun test and unsigned status. It cannot establish runtime placement or historical binary compatibility.

After extracting `project.tar` to a fresh directory, set `project` to its path. Run from the checkout root with `sdk` set as above, using the primary host version recorded in `acceptance.json` when overriding the default.

```sh
node --test "$project/plugin.test.mjs"
node "$sdk/dev.mjs" check "$project/plugin"
node "$sdk/dev.mjs" pack "$project/plugin" --out "$scratch/plugin.tar"
```

Studio sends only the generated card values and project properties in a versioned JSON tuple on the existing same-origin `validate` route. The service checks the source revision and reconstructs the standalone archive in memory. It returns inspection metadata only. The browser independently builds the same archive. Avoid sensitive display text. Studio never imports dropped files, executes generated or plugin scripts, writes the project to the server, installs, uploads, signs, publishes or runs inference.

For offline regression checks with the repository's Playwright and Chromium, run `node --test "$sdk/layout.test.mjs" "$sdk/dev/studio.browser.mjs"`. Browser tests use a fixture inspector unless `WORK_SDK_CONTRACT=1` is set. The separate `dev/studio.contract.mjs` suite requires the Rust toolchain.
