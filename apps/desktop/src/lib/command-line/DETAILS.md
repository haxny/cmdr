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

Running a command moves focus to the pane first (`focusHome()`, so the gate no longer sees a focused line and a dialog
the command opens remembers the pane), then runs down the palette's dispatch road (`+page.svelte` §
`runFromCommandLine`), so the dialog gate treats it like a palette row. The line stays open until the outcome is in:
`'ran'` adds the canonical line to history and closes; a refusal (the dedup, the dialog gate, the pane's capabilities,
or a handler that threw) puts focus back in the line, keeps the text, and says "That command isn’t available right now."
Naming "Command line" itself does nothing and keeps the line open.

A `cd` goes through `goToPathReporting`, which says whether the pane went anywhere. Only a navigation that happened (or
a sign-in sheet that took a server address over) closes the line and enters history; a resolve that timed out, an
invalid path, a folder with no volume, or a refused navigation keep the text and say "Cmdr couldn’t go to that folder."
Work started for one opening never closes the next: `submit` carries `getCommandLineGeneration()`, so a slow `cd` that
lands after Esc and a new ⌘L leaves the new line alone.

`cd` takes the no-space habits too: `cd..`, `cd/x`, `cd~/x`, `cd./x`. An exact name ignores a trailing "…" or "...", so
"go to folder" runs "Go to folder…".

Tab captures the line it was pressed on; typing during the 150 ms wait cancels it, and a result for a line that changed
meanwhile is dropped. A completion or an accepted suggestion ends any history walk: it becomes the new draft. Tab
completes only on a pane whose folders are on this Mac (`local`, or a mounted `smb` share): the backend reads the local
disk, so on a server, phone, bucket, or archive pane it would offer folders that aren't there. There the hint says "Tab
completion works on local folders."

While an input method composes (`isComposing`, or keyCode 229), the bar leaves every key alone: Enter confirms a
candidate, Esc cancels it, and Tab and the arrows move through the candidates, as in `lib/ui/list-cursor.ts`.

## Decision: modifier combos stay in the bar unless their command may run over a dialog

Why: macOS text fields edit with ⌘⌫ (delete to line start), ⌥⌫, and ⌘/⌥ arrows, while the same combos are Move to Trash,
Delete permanently, the parent folder, and cursor moves in the panes. ⌘⌫ in the bar trashed the selected files. The
allow-list is the registry's own `whileDialogOpen` rule, so it can't drift: a combo goes on to the app only when its
command is `always` (Settings, zoom) or `inTextInput` (cut, copy, paste, select all, whose handlers edit the text). ⌘L
in the bar closes it. Two layers, since a native-menu accelerator never passes through the bar's keydown:

- `CommandLine.svelte` § `keepsInInput` stops propagation of the rest, bare F-keys and Delete included (no
  `preventDefault`, so the native edit happens).
- `isCommandLineFocused()` is part of `dialogOpen` in `+page.svelte` § `dialogsOnScreen`, so the dispatch core refuses
  the same commands from the menu road, and the menu greys them while the bar has focus.

A click is not a text edit. The F-key bar's mousedown keeps DOM focus in the line, so a click there would meet the
focused line in the gate and do nothing. The `explorer` and `mouse` dispatchers call `leaveCommandLineFor(source)`
first: a focused line closes and the command runs normally.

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
