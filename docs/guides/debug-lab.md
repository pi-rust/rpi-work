# Debug Lab

[简体中文](debug-lab.zh-CN.md) · [Plugin files](../../examples/work-plugin-debug-lab/)

Debug Lab runs small integer programs in an isolated desktop panel. A DAP client and a built-in adapter exchange messages over a private `MessageChannel`. Programs, breakpoints and watches stay in panel memory. The plugin declares no host actions or permissions. It has no file, network, account, process, model or session access.

## Install and open

Package the three files from the repository root with a fresh output directory.

```sh
out=$(mktemp -d "${TMPDIR%/}/debug-lab.XXXXXX")
COPYFILE_DISABLE=1 tar --format=ustar -cf "$out/example.debug-lab-1.0.0.tar" \
  -C examples/work-plugin-debug-lab plugin.json panels/component.json panels/debug.html
printf '%s\n' "$out/example.debug-lab-1.0.0.tar"
```

Use a local desktop supporting panel protocol 1 and `>=0.1.94, <0.2.0`. Import the archive in **Settings → Integrations → Resource catalog → Installed → Plugins** and enable it. In a project, open **Debug Lab** in the inspector. Under **Developer tools → Debug**, selecting a recorded call exposes the toolbar shortcut. Selecting a parameter also exposes the variable shortcut. Both open the same panel. The selection and recorded values stay with the host.

## Step through a program

1. Choose **Insert example** on an empty panel or type the program below. Set the breakpoint to `3` and watch `x,y`.
2. Choose **Start at entry**. The stack shows `main` at line 1. Both watches are unset. **Continue** stops before line 3 with `x = 3` and `y = 4`.
3. Choose **Step** to multiply. Line 4 is next and `x = 12`. **Continue** finishes with `x = 14` and `y = 4`.
4. Run again and choose **Pause** during continuous execution to inspect the next instruction. Edit the comma-separated breakpoint lines or watch names while paused, then choose **Apply changes**. An empty field clears that list. **Stop** ends the run and keeps the inputs. **Clear** discards the whole run, inputs and message history.

```text
set x 3
set y 4
mul x y
add x 2
```

Each line contains an operation, target name and operand separated by spaces or tabs. `set` assigns. `add`, `sub` and `mul` update an assigned target. Operands are assigned names or decimal integers from −9007199254740991 to 9007199254740991. Use an optional minus sign and omit leading zeros. An unassigned read or overflow ends execution at the reported line. A watch only looks up a name and may show an unset value.

- Use 1–128 lines, up to 8192 UTF-16 code units. One trailing newline is allowed. Blank instructions, loops, functions and arbitrary expressions are unsupported.
- Names are case sensitive, start with an ASCII letter and contain up to 24 ASCII letters, digits or underscores. Use up to 32 distinct one-based breakpoint lines and 8 distinct watch names.
- The adapter stops at entry even with a line 1 breakpoint. Resuming executes that line once. Continuous execution schedules one instruction every 350 ms. The browser may delay timers.

## Protocol and lifetime

The host port handles the protocol 1 handshake and theme or language changes. The adapter port carries structured DAP objects. Each run uses `initialize`, `launch` with an inline `program`, `initialized`, `setBreakpoints` and `configurationDone`. The adapter completes launch and emits `stopped`. The client uses `continue`, `pause`, `next`, `terminate`, `stackTrace`, `scopes`, `variables` and watch-only `evaluate`. The adapter also supports `threads`. It has one thread and a single `main` frame. `continued`, `stopped`, `output`, `exited` and `terminated` report progress and outcomes. Expand **DAP messages** for the latest 64 message names and sequence numbers. External adapters, attach, byte stream framing and arbitrary code execution are unsupported.

Each launch gets fresh ports. Each stop gets a new frame and variable reference. The client checks sequence numbers, response identity, deadlines and result shapes. Clearing or leaving the page cancels pending work. A bridge message error disables the panel. Chromium does not signal a silent peer port closure, so the host should dispose of the panel to end its lifetime. Reopening starts empty.

## Offline verification

With the existing `tools` Playwright and Chromium installed, run `node tests/e2e/debug-lab.cjs` from the repository root. The test uses offline Chromium, the desktop sandbox and bridge script, and a simulated native message handler. It checks the actual DAP traffic, calculations, stop races, invalid input, stale references, late or corrupted replies, language changes and remounts. Native package installation and desktop shortcut clicks require separate host validation.
