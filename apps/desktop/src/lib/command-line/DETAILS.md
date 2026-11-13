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
the input, with a one-line hint above it that the input's `aria-describedby` points at. A `LiveAnnouncer` says a changed
hint once typing pauses (500 ms), never once per keystroke. Bare keys never reach the panes: the pane keydown sits on
the explorer container, and `global-keydown.ts` leaves typing keys to a focused text input.

The hint (`command-line-hint.ts`): "Enter runs: {label}" for an exact command; "Did you mean {label}? Press Tab." for a
fuzzy suggestion (Enter then does nothing); the shell refusal, naming `file.openTerminalHere`'s live shortcut from the
shortcut store; "No Cmdr command matches"; or the folders a `cd` Tab found, joined by spaces and cut to one line. The
two refusals appear only after Enter, so typing a word isn't scolded letter by letter.

Running: a command closes the line first (focus goes home), then runs down the palette's dispatch road (`+page.svelte` §
`runFromCommandLine`), so the dialog gate treats it like a palette row. The bar waits for `handleCommandExecute`'s
outcome: only `'ran'` adds the line to history, never one the dedup, the dialog gate, or the pane's capabilities
refused, or whose handler threw. A `cd` goes through `goToPath`; only `'done'` closes the line and adds the canonical
line to history.

Tab captures the line it was pressed on; typing during the 150 ms wait cancels it, and a result for a line that changed
meanwhile is dropped. A completion or an accepted suggestion ends any history walk: it becomes the new draft.

## Decision: modifier combos stay in the bar unless their command may run over a dialog

Why: macOS text fields edit with ⌘⌫ (delete to line start), ⌥⌫, and ⌘/⌥ arrows, while the same combos are Move to Trash,
Delete permanently, the parent folder, and cursor moves in the panes. ⌘⌫ in the bar trashed the selected files. The
allow-list is the registry's own `whileDialogOpen` rule, so it can't drift: a combo goes on to the app only when its
command is `always` (Settings, zoom) or `inTextInput` (cut, copy, paste, select all, whose handlers edit the text). ⌘L
in the bar closes it. Two layers, since a native-menu accelerator never passes through the bar's keydown:

- `CommandLine.svelte` § `keepsInInput` stops propagation of the rest (no `preventDefault`, so the native edit happens).
- `isCommandLineFocused()` is part of `dialogOpen` in `+page.svelte` § `dialogsOnScreen`, so the dispatch core refuses
  the same commands from the menu road, and the menu greys them while the bar has focus.

## Focus return

`closeCommandLine` restores the element focus came from. When that element is gone (opened from a palette row: the
palette's input unmounted) or nothing was focused, it puts focus home (the focused pane's list) instead of leaving it on
`<body>`, where keys reach no pane.

## Decision: → in the Full view opens the line

Why: the Full view is one column, so → had nothing to move between and duplicated End. `cursor-nav-keys.ts` turns a
plain → into `openCommandLine()`; ⇧→ still extends the selection to the last row. The quick filter treats → as a
fall-through key, so the pattern and its committed state survive. The registry entry for the old jump (`nav.lastInFull`)
is gone; End stays "go to last file", and the `pane.commandLine` description names the → road.

→ in the search-results and network views does not open the line, on purpose: `pane-key-router.ts` hands those views'
keys to their own handlers before the Full-view split. ⌘L opens it there. The Sync folders dialog keeps ⌘L ("copy to the
right", `sync-keys.ts`): it's a registered dialog, so the global ⌘L is refused and left unclaimed.

## Decision: the open state lives in a module, not in `+page.svelte`

Why: two callers outside the page open it (the `pane.commandLine` handler and the pane's own → key), and the page only
mounts the bar while `isCommandLineOpen()`. A dialog or an inline rename keeps ⌘L: `pane.commandLine` is
`BLOCKED_BY_DIALOGS`, and a rename reports as a dialog (`+page.svelte` § `isExplorerOverlayOpen`).
