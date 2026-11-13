# Command line details

## Decision: history persists in its own backend list

Why: the ⌘G recents already use the generic `RecentsFile<T>` store. The line gets `COMMAND_LINE_HISTORY`
(`command-line-history.json`, entries `{ id, timestamp, text }`, dedupe by text, cap 50) through the same machinery, and
`get`/`add_command_line_history` commands. The TS history keeps injected `load`/`save` so the cursor walk is testable
without IPC.

## Cursor walk

`older()` stops on the oldest line. `newer()` returns `undefined` once past the newest: the UI restores what the person
was typing. `push` and `resetCursor` put the cursor back before the newest.

## Completion output

One option replaces the path. Several extend it to their longest common prefix and come back as `options` for the UI to
list. None, an error, or a non-`cd` line leaves the text unchanged. Names come back as on disk (possibly NFD).

## The bar

`CommandLine.svelte` is a single row under the panes: the prompt (the focused pane's folder, home as `~`, then `>`) and
the input, with a one-line hint above it (`aria-live="polite"`). It stops only the keys it handles (Enter, Esc, Tab, ↑,
↓), so ⌘ shortcuts still reach the document dispatcher; bare keys don't, since `global-keydown.ts` leaves typing keys to
a focused text input.

The hint (`command-line-hint.ts`): "Enter runs: {label}" for an exact command; "Did you mean {label}? Press Tab." for a
fuzzy suggestion (Enter then does nothing); the shell refusal, naming `file.openTerminalHere`'s live shortcut from the
shortcut store; "No Cmdr command matches"; or the folders a `cd` Tab found, joined by spaces and cut to one line. The
two refusals appear only after Enter, so typing a word isn't scolded letter by letter.

Running: a command closes the line first (focus goes home), then runs down the palette's dispatch road, so the dialog
gate treats it like a palette row. A `cd` goes through `goToPath`; only `'done'` closes the line and adds the canonical
line to history.

## Decision: → in the Full view opens the line

Why: the Full view is one column, so → had nothing to move between and duplicated End. `cursor-nav-keys.ts` turns a bare
→ into `openCommandLine()`; ⇧→ does nothing there. The quick filter treats → as a fall-through key, so the pattern and
its committed state survive. The registry entry for the old jump (`nav.lastInFull`) is gone; End stays "go to last
file".

## Decision: the open state lives in a module, not in `+page.svelte`

Why: two callers outside the page open it (the `pane.commandLine` handler and the pane's own → key), and the page only
mounts the bar while `isCommandLineOpen()`. A dialog or an inline rename keeps ⌘L: `pane.commandLine` is
`BLOCKED_BY_DIALOGS`, and a rename reports as a dialog (`+page.svelte` § `isExplorerOverlayOpen`).
