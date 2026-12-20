# Tag editor (the Tags window)

A tag session per Multi-Rename session: the supported audio files' tags, as on disk and as edited, in memory. Opt-in
(`multiRename.tagEditor`); the engine is `crates/cmdr-tags`.

## Module map

- `remote.rs` / `remote_write.rs` files on a volume without `std::fs`; `session_layout.rs` where a session's files are; `session.rs` the store (`SESSIONS`), `open` / `edit` / `tool` / `changes` / `close`; `error.rs` `TagEditorError`.
- `czech_encoding.rs` the Czech encoding repair (`fix_czech`) and its preview.
- `field_values.rs` each scoped track's values of one field (read-only; per-file copy of a «multiple values» row).
- `sort.rs` the track order (`TrackSort`): reorders only the rename session's names via `set_order`, never a file or an
  edit; opens in disc/track order (file name when no track has a number), once.
- `history.rs` the pending-edit undo/redo (⌘Z, ⇧⌘Z): one step per edit call (batch, tool run, text-tool run, cover change), only the files it changed, `EDIT_HISTORY_LIMIT = 200`; a write, a restart, or a reload under the edits clears it; a sort is no edit. `TagEditorView.can_undo_edit`/`can_redo_edit`.
- `view.rs` the pure `TagEditorView`; `cover*.rs` covers; `apply.rs`, `undo.rs`, `last_apply.rs`, `at_quit.rs` the
  write, ⌘Z and the quit gate; `side_files.rs` Audiobookshelf's `reader.txt` / `desc.txt` (opt-in, replaced only as listed); `text_tools.rs` find/replace (also `Steps`: a saved list as ONE edit) and format-from-mask; `replace_presets.rs` F4's saved lists in `tag-replace-presets.json` (append-only built-in `SEEDS` counted by `seedVersion`, a deleted built-in never returns; schema 1, never bump); `window.rs` the window's hold on its
  session and menu-key routing; `repair.rs` "Repair cover marker" (MP4 `covr` type marker, see `crates/cmdr-tags`); `playback.rs` audio tokens and the "Open in <app>" launch; `activity.rs` log lines.
  IPC is in `commands/tag_editor.rs`. Each file's story is in `DETAILS.md`.

## Must-knows

- **Edits are keyed by PATH.** The view walks the rename session's CURRENT names, so a reorder never moves an edit. An
  unknown or unreadable path refuses the batch (`UnknownTrack`). A file whose fingerprint moved since the read is never
  written.
- **Tools run on a scope** (selected tracks, else all), in session order; an unknown path refuses.
- **The no-track rule is about the BOOK**: only a one-track book loses its track number, counting all its audio tracks.
- **Only `root` and a share with atomic replace (SMB) are editable**; other volumes are `editable: false` and `edit` / `tool` / `apply` refuse with
  `ReadOnly`. A volume `std::fs` doesn't reach is read through `Volume::read_range` and written staged (`remote.rs`, `remote_write.rs`), ❌ never through its OS mount path; a remote write has no undo (`undoUnavailable`). An empty list always carries `emptyReason`.
- **Every lofty call goes through `contain_panics`**; a panic is a `readError` or `failed` row, never a crash.
  Unreadable rows are never written.
- **A drop's read is stall-watched** and the edit follows only its awaited answer: a late read from a hung mount must
  never set a cover afterwards.
- **❌ No file read under `SESSIONS`' lock**; ❌ never log a path, error message, or tag value unmarked (`LogPrivate`, `activity.rs`); every refusal and every file not written logs at `warn`.
- **Record before write**: `apply` records the old tags first, then seals the record with post-write fingerprints, so
  undo touches exactly those files, and only while unchanged. `WouldDrop` is never auto-accepted. The store is the
  outermost lock (`undo.rs`).
- **The stored sort is only true while the order is**: a Multi-Rename move clears it (see `DETAILS.md`).

Details: `DETAILS.md` (full module map and every must-know in long form).
