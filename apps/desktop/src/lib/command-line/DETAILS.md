# Command line (logic) details

## Decision: history persists in its own backend list

Why: the ⌘G recents already use the generic `RecentsFile<T>` store. The line gets `COMMAND_LINE_HISTORY`
(`command-line-history.json`, entries `{ id, timestamp, text }`, dedupe by text, cap 50) through the same machinery, and
`get`/`add`/`clear_command_line_history` commands. The TS history keeps injected `load`/`save` so the cursor walk is
testable without IPC.

## Cursor walk

`older()` stops on the oldest line. `newer()` returns `undefined` once past the newest: the UI restores what the person
was typing. `push` and `resetCursor` put the cursor back before the newest.

## Completion output

One option replaces the path. Several extend it to their longest common prefix and come back as `options` for the UI to
list. None, an error, or a non-`cd` line leaves the text unchanged. Names come back as on disk (possibly NFD).
