# Tag editor details

Setting `multiRename.tagEditor` (boolean, default off). On, the tags open in a Tags window of their own: File > Edit
tags… (`file.editTags`, ⌘⇧E) over the focused pane's selection, or the Multi-Rename sheet's "Tags…" button
(`TagsButton`) over the sheet's files. Files in `tag-editor/`:

- **Window**: `open-tags.ts` (main window only: opens a NEW Multi-Rename session, from the selection with
  `openTagsSession` or as a copy of the sheet's with `reopenForTags`, holds it with `holdTagsSession`, then opens the
  window; no track, a failed hold, or a window that won't open gives the session back; a selection the listing moved
  past toasts as ⌃M does), `tags-window.ts` (the opener: label `tags-<sessionId>`, `/tags?session=…&folder=…`, raises
  the window a session already has), `TagsWindow.svelte` (the body: `TagsContent` plus the close; Escape is `tags.close`
  in scope `Tags window`) and the route `routes/tags/+page.svelte` (the shell, and the red button through
  `onCloseRequested`, answered by `tags-close-request.ts`: null-safe, never throws, lets the close go when in doubt).
  The route's error boundary closes the window only after `tagsWindowMayClose` says nothing would be lost (no unwritten
  edit in the session, no tag write running): otherwise it keeps the window and remounts the body, which reads the same
  backend session back, edits and all (`closeAfterBodyFailed`; toast `tags.window.bodyReloaded`). A body that throws on
  every remount stops the boundary after three resets (`DialogBoundary`'s `gaveUp`): the toast says it stopped
  (`tags.window.bodyStopped`), the window shows a worded line with a Close button, and that Close and the red button go
  through `closeBrokenWindow`, which asks ⌘W's discard question unless the backend says nothing would be lost, then ends
  the sessions and closes. Closing releases the hold, then `closeTagEditor`, `closeMultiRename`, `closeSelfWindow()`,
  which DESTROYS the window after the hide and wait, so the page's own close listener can't veto it (a veto once left
  the window hidden and alive for good). Opening a Tags window takes down any `tags-*` window whose session is no longer
  held (`tag_editor/window.rs` `close_orphans`), and a Dock click brings back a hidden or minimized one whose session is
  held (`app_lifecycle.rs`). The Window menu lists every open window (`menu/macos_appkit.rs`). **Why a copy from the
  sheet**: the sheet closes its session on Cancel, Rename, and Undo; a shared one would die under the window. **Why the
  hold**: Multi-Rename evicts idle (30 min) and least-recently-used (cap 4) sessions, and a window left open over lunch
  must keep its edits. The backend also ends a `tags-*` window's session on `Destroyed`
  (`src-tauri/src/tag_editor/window.rs`), so a window that dies without its own close leaks nothing. Capability:
  `src-tauri/capabilities/tags.json` (its description says why each grant). **Same files twice**: Edit tags on the files
  a Tags window already shows (same volume, folder and names, in any order) raises that window and gives the new session
  back (`TagsSessionInfo.alreadyOpen`, from `held_twin`). Other files of the same folder open their own window; a write
  there is still checked per file by fingerprint. **Closing during a write**: while a write or an undo runs
  (`tags.writing`), a close request (Escape, ⌘W, the red button) neither asks "Discard?" nor ends anything: the Write
  dialog says "Writing tags… wait until it's done", then shows the per-file outcome, and the next close goes through the
  guard as usual. Discarding edits already on their way to disk would be a lie, and ending the session mid-write would
  lose the outcome. **Quitting** asks about unwritten Tags windows and waits for a running write: the quit gate
  (`src-tauri/src/quit/`, `src-tauri/src/tag_editor/at_quit.rs`). File > Edit tags… is greyed and the palette row hidden
  while the setting is off (`edit-tags-menu-gate.ts`, palette condition `tagEditorOn`); with nothing selected the
  command says "Select the audio files to tag first." The window's session reads no media (`openTagsSession` /
  `reopenForTags` seed it empty), and held sessions never count against Multi-Rename's cap, so open Tags windows never
  push out a sheet's live session.

- **State**: `tag-editor-state.svelte.ts` (the view from the backend's `TagEditorView`, edits sent by path, `busy`,
  `settled()` so a cell that just lost focus is in before a close/apply, Undo, `writing` and `editing`);
  `last-tag-apply.ts` (the last write's applies, which "Undo tag changes" reverses). **The last write is the backend's**
  (`src-tauri/src/tag_editor/last_apply.rs`), per folder for the app's lifetime, not persisted: a Tags window opened
  later over the same folder offers ⌘Z for it, and the window only mirrors it (asked on open and after every write and
  undo). Why: Undo outlived the Multi-Rename sheet before the window existed, and a write's Undo dying with its window
  broke "undo first". `discard-guard.ts` asks only about edits: a read stuck on a stalled share closes without a
  question.
- **Track column widths** (`track-columns.ts`, `ColumnResizeHandle.svelte` inside `TrackSortHeader`, wiring in
  `TracksPane`): Title and File are flexing tracks `minmax(25%, Nfr)`, so each keeps a quarter of the pane and both are
  in view in a narrow window; Disc, #, Length are fixed (`calc(Npx * var(--font-scale))`, pixels once dragged). Every
  header cell has a grab edge on its right (a focusable `separator`: drag with pointer capture, ←/→ 8 px, ⇧ 32 px,
  double-click or Enter fits the column to its widest cell). A Disc/#/Length drag changes that column alone; a Title or
  File drag moves their boundary (what one gains the other loses, from the widths measured when the drag began) and
  stores both as flex weights, so the pair keeps filling the pane. Widths are remembered in `app-status.json`
  (`tagTrackColumns`, validated by `parseColumnWidths`; a lone Title or File is dropped), loaded when a pane mounts,
  saved on release. Not built: moving columns by dragging their headers (no table here has a reorder pattern; the
  Disc-before-# order is fixed).
- **Parts**: `AlbumPane` (one row per shared field, Name | Value; a "multiple values" row is untouched until changed;
  the cursor row's Values… and Clear under the list; `CoverPanel` as the last group, inside the list's scroll),
  `TracksPane` (☐ ▶ Disc # Title Length File; the # column is hidden for a one-file book, Disc (narrow,
  `data-col="disc"`, before #) is always drawn; ←/→ move the active cell Disc → # → Title and typing, Delete, F2, a
  double-click and ⌘C/⌘V act on it; Disc # Title Length File are `TrackSortHeader` buttons that call `onSort`, the
  active one flipping direction and any other starting ascending, from `view.sort` (Disc sorts `discTrack` like #, but
  only # shows the state, so a screen reader hears one sorted header); the header pads by the scroller's scroll bar
  width, and a double-click edits # or Title). Every header cell is one grid cell with its column's `data-col` and
  alignment: the ▶ header's `.sr-only` label sits inside a span, since an `.sr-only` grid child is `position: absolute`,
  takes no column, and moved every label after it one column left (the labels didn't sit over their cells),
  `TagValueEditor` (the box F2 lays over a row), `TagsFunctionKeyBar` (the foot), `TagToolDialogs` (each tool's dialog),
  `WriteDialog` (`ApplyPanel` + `ApplyOutcome`: what will change, the per-file result, Undo; `WouldDropDialog`: items a
  format would lose, Write anyway or Skip).
- **Covers** (`CoverPanel`, `CoverViewer`, `cover-choices.ts`, `cover-drop.ts`): every distinct cover as a tile with how
  many files carry it and its size, the files without one counted (`listTagCovers`, asked again on each new view; a new
  view also clears the section's notice). Tiles show `getCoverThumbnail` (asked once more when none came, then "No
  preview"; a small PNG the backend makes once per cover key); a click opens the cover large in `CoverViewer` (a
  `ModalDialog` owned by `TagsContent`, so `hasDialog()` keeps the window keys out), which fetches the full picture;
  "Use for all files" there is `useCoverForAll` (on for a merged look even when it holds every file: the bytes differ).
  Covers that look the same come merged (`nearDuplicates`); when that is the only cover tile, with or without a "No
  cover" tile (`oneLookForAll`), the section says "24 covers look almost the same; 26 files have none" with "Use it for
  all 50 files" (`useCoverForAll`, one edit; it fills the files without a cover too). Past `MAX_COVER_TILES` (8) covers
  the rest fold under "N more", a toggle ("Show fewer", `aria-expanded`) that stays put so focus stays; the "No cover"
  tile always shows.
- **Paste**: ⌘V is the native Edit > Paste (`paste:` to the webview); WebKit enables it on a focus that isn't a text box
  only when the page `preventDefault`s `beforepaste`, and its `paste` targets the selection, not the focus, so both are
  listened to on the document and taken only while focus is in the section (which is focusable and takes focus on a
  click). No registry key is added, and ⌘V in a text box stays its own. The Paste picture button is the mouse road
  (`navigator.clipboard.read()`; WebKit shows its own Paste callout) and the fallback if ⌘V proves dead. The section
  refuses over 10 MiB before sending, except a TIFF (up to 40 MiB), which the backend converts to PNG or JPEG.
- **IPC cost of a paste**: the bytes cross as a JSON number array: the repo's IPC is JSON throughout
  (`src-tauri/src/commands/DETAILS.md`; `viewer_get_bytes` does the same). At the 10 MiB cap that is about 80 MB of
  transient JS array and a 40 MB body, for a one-shot user action. A raw `tauri::ipc::Request` body would be the
  codebase's first and bypass specta, so it isn't used.
- **Drop**: Tauri's `dragDropEnabled` turns file drags into the webview's `onDragDropEvent` (never an HTML5 `drop`),
  hit-tested as Ask Cmdr does, against the section's rect cut to the Album scroller (`data-cover-clip`), so a drop on
  what shows where the section is scrolled out of view (the rows' strip, the status line, the bar) is never the cover's.
  One path goes to `setCoverFromPath` (the backend waits as long as the read moves, and gives up on a stalled drive),
  two or more ask for one. While a dialog is open the section takes no paste or drop.
- **Decision**: the section sits inside the Album list's scroll after the rows, so its tiles can grow without pushing or
  resizing the panes. Not yet checked in a built app: that ⌘V reaches a focused section; which image type a copied
  picture arrives as (Preview ⌘C, Safari Copy Image, Finder ⌘C on a .jpg, a real .tiff); and that drop positions match
  `getBoundingClientRect` in the Tags window.
- **Layout and keys**: panes | a one-line status | the function-key bar, top to bottom; only the panes flex. The status
  line is always there (empty or not) and its notices cut with a tooltip, so a notice never moves the panes; every tool
  and the write open in a `ModalDialog` rendered beside the content, never in its flow. Decision/Why: the tools bar
  above the panes and the Apply panel under them pushed the table around and hid the write's answer in a small box (the
  user's report, 2026-10-27). The bar (`tags-function-keys.ts` holds its slots) mirrors the main window's
  `FunctionKeyBar` look but not its code, which is wired to the file commands: F2 Edit, F3 Play, F4 Replace, F5 Format,
  F6 From name, F7 Number, F8 Clear, then ⌘⏎ Write; Shift shows ⇧F2 Edit #, ⇧F3 Open in player, ⇧F4 Case, ⇧F5 Clean up,
  ⇧F8 Remove extras, and ⌘⇧S Review in Write's place. Its chips are the commands' live bindings
  (`getFirstShortcutReactive`), its buttons never take focus, and a disabled slot is a command that can't act (read-only
  leaves Play and Open in player). The window's keydown (`TagsWindow`) answers the same `Tags window` commands through
  `TagsContent.runCommand`, skipping a key a box, a pane or a dialog already claimed, every key while a dialog is open,
  every key but ⌘⏎ / ⌘S / ⌘⇧S (which the value box commits first) while a value is typed (⌘Z stays the box's text undo),
  and Enter on a focused control. "A dialog is open" is one check for every road (keys, menu keys, ⌘A / ⌘⇧A, ⌘X / ⌘C /
  ⌘V): `hasDialog()` is the content's own dialogs or any `role="dialog"` in the page (`dialogIsOpen`, which the panes
  use too), so the Values… popover holds them all back; in its list a plain Enter or Space acts (a pick, or on a
  multi-value field a tick and then the ticked list), F2 renames the value, Esc closes the list only. While a write at
  once runs, only `tags.play` runs: its answer may open a dialog, and two must never be up at once. Clean up (⇧F5,
  `tags.cleanUp`) is not in the plan's key list: it holds the one-press tools the old bar had (Remove diacritics,
  Renumber, Strip track prefix, Album artist = Artist, Narrator from text, Clear title = album, Disc from folder, Keep
  only the disc number; a Disc tool that changes no disc says "No disc changed." in the status line). Clear (F8) empties
  one field, starting on the cursor's, on the selection (`setOne` per readable selected track) or every file (`setAll`).
  Each tool takes the field the user was on when it opened, since focus then moves into the dialog. The text tools stay
  open to run again; Case, Clean up, Remove extras and Clear close once run. ⌘⏎ and ⌘S (`tags.write`) write at once
  (`write-now-status.svelte.ts`): `TagEditorState.writeNow` is the Write dialog's own write without its list. It first
  waits for an edit started but not yet handed to the state (a paste reading the clipboard, an Album commit flushing its
  scope: `edits-coming.ts`), as ⌘Z and ⇧⌘Z do, so the edit just made is the one they see. Then it waits for the edits
  out, lists as the remembered kind, writes nothing when nothing would change, and sends the same apply request. ❗ When
  the kind would remove a field from any file (`removes`, an MP3's conductor for Audiobook) it writes nothing and opens
  the list instead (`reviewFirst`, worded in the status line): a removal is only ever written from the list that names
  it. The backend enforces it (`ApplyRequest.allowRemovals` → `wouldRemove`, backend `DETAILS.md` § Write and undo): ⌘⏎
  allows none, the dialog's write only the files it listed with a removal, and a file held back at the write opens the
  list again, continuing the press. With `multiRename.tagEditor.absSideFiles` on, the list also names Audiobookshelf's
  `reader.txt` / `desc.txt` under the files (`side-files.ts`; asked only with the setting on and a file to change, the
  setting read once per press and sent as `sideFiles`, so off changes nothing): side files ride along with a tag write,
  never alone; ⌘⏎ creates a missing one but opens the list for one that says something else (`reviewFirst.replacing`),
  and the dialog's write sends back only the replacements it showed with their old and new text (`allowSideFiles`); one
  held back at the write is listed as not written (backend `DETAILS.md` § Write and undo). An edit landing between ⌘⏎'s
  list and its write writes nothing and lists again (`changed`). The player stops first, a second press while it runs
  does nothing, would-drop files ask in a `WouldDropDialog` over the panes ("Write anyway" is `answerWriteAnyway`,
  shared with the dialog: an edit landed meanwhile opens the list, continuing the press so Undo keeps both applies), and
  the status line says how many files were written and how many weren't, until the next edit or 10 s. Refusals reuse the
  dialog's words (`refusalOf`). ⌘⇧S (`tags.review`) opens `WriteDialog` listing the changes (`ApplyPanel.start()`),
  where ⌘⏎ or Write tags writes; it can't close while a write is out. ⌘Z with a write to undo opens it on the undo
  question (`ApplyPanel.undo()`; a "no" closes it), and without one says so in the status line. ⌘W reaches the window as
  the native Close tab item, which closes a focused child window through its close request, so it meets the same discard
  guard as Esc. A text tool runs again on each press while its dialog stays open (a second Format re-applies the mask to
  the value the first one made), as the in-flow panels did. A command that can't act (tags still being read, read-only,
  no extras, a dialog open) does nothing: the reading notice or the status line already says why. Closing the Write
  dialog on a write that left files unwritten keeps "Some files weren't written" in the status line.
- **Keys the native menu takes first** (macOS): this window installs the main menu (greyed), whose File / Select items
  register F2–F8, ⇧F2, ⇧F4 and ⇧F8, and Edit > Search files ⌘F (`tags.filter`). Those accelerators fire ahead of the
  page and the file-scoped guard would drop them, so `menu_handlers.rs` sends each to the focused `tags-*` window as
  `TagsMenuKey` (`tag_editor::window::menu_key_command_of`: the item's Tags command, plus the item's own command).
  `menuKeyCommand` acts only while that item's first key is still one of the Tags command's keys (a rebound file command
  never runs a tag tool), under the keydown's rules (no dialog open, no value being typed). If the page sees the key
  too, the press acts once: `TagsContent`'s `createTagsKeyEcho` (per command, `createKeyRoadEcho`'s 300 ms) drops the
  other road's twin; the panes ask it for F2, ⇧F2 and F3 (never Enter or ⌥Space, which no menu item holds). Main
  focused: no Tags window is, and the items run as before. ❌ View > Switch pane's Tab is never routed. Decision/Why:
  the page sees Tab despite that accelerator (main's dialogs and inline rename move focus with it, and main's keydown
  resolver leaves Tab unclaimed in a dialog for exactly that, `routes/(main)/DETAILS.md` § The dialog gate); a routed
  Tab would switch panes from a dialog or a field where Tab must move focus. The panes answer Tab themselves; elsewhere
  it is the browser's and the dialog focus trap's. Edit > Undo (⌘Z) is a predefined item, so it can't be routed: its key
  reaches the page's keydown (as ⌘G does in main, both roads fire for a ⌘ chord), which runs `tags.undo` (the last
  pending edit at once when `view.canUndoEdit`, else the last write after asking; ⇧⌘Z is `tags.redo`) outside a text box
  and leaves ⌘Z to the box's text undo inside one; the native `undo:` may then also run, with no text edit to undo. ⌘S,
  ⇧F3, ⇧F5, ⌥Space and Esc have no menu item and reach the page directly; ⌘W is Close tab. Pinned: `menu_bar_test`'s
  `every_main_menu_key_a_tags_window_command_holds_reaches_the_tags_window`. ❗ Not yet checked by hand in a built app:
  F2–F8, ⇧F2–⇧F5, ⇧F8, Tab (panes, a tool dialog, the value box), ⌘S, ⌘Z (in and out of a box), ⌘W, Esc (Plan 2c Task 4b
  fix rounds 1–2, 2026-10-28).
- **Damaged cover marker**: `view.damagedCovers` (files whose MP4 cover has a broken type marker, local only) puts "N
  files have a damaged cover marker; it's repaired automatically when you write." in the status line on open. A write
  repairs it by itself: `TagApplyReport.repairedCovers` becomes `ApplyOutcome.repairedCovers` (the written files that
  were repaired, each once across a press's applies), said in the done line (`doneRepairedSummary`, when nothing was
  left unwritten) or as its own sentence (`coversRepairedSummary`, also a line in `ApplyOutcome`). The Repair button
  stays for files a write refused for another reason or that nothing else changes.
- **Invalid date flag**: `AlbumPane` takes the view's `badDates` and marks the Date row `invalid` (red row, the
  `multiRename.tags.date.invalid` hint under the list, `aria-describedby` on the row and its editor) while it is above
  zero. It is on open and follows every edit, so correcting the Date clears it. Why: an existing date such as
  `2010-20-09` made every write fail; the user now sees the cause before writing. The write's own per-file refusal is
  `multiRename.tags.write.error.badDate`. Backend side: `tag_editor/DETAILS.md` § Invalid dates.
- **A value box with text in it settles before any other command** (`runCommand` → each pane's `settleEditor` →
  `TagValueEditor.commit()`): sendable text is sent, as a click away does; refused text («multiple values» marker left
  in) keeps the box open with its hint and the command doesn't run. A click away from refused text takes focus back,
  except into a dialog (its focus trap would fight it, a loop the round-1 review found).
- **Panes** (`tags-panes.svelte.ts`: the active pane, each pane's cursor, Tab's switch). Decision: the rows use the file
  panes' classes directly (`.full-list-container` › `.file-entry` with `.is-striped` / `.is-selected` /
  `.is-under-cursor`, `.is-focused` on the container) rather than `ColumnList`. Why: `ColumnList` draws its own cursor
  fill (`--color-accent-subtle`), font (`--font-size-md`) and padding, and takes one static `rowClass` for every row, so
  per-row selection and stripes can't reach `app-file-list.css`; overriding it all would be a second look to keep in
  step. `FullList`'s box rules (header, gutter, row padding, descender room) live once, in `tag-pane.css`, imported by
  both panes. Rows carry no `tabindex` and a row's mousedown is prevented and refocuses the list, as in `FullList`: a
  focusable row would take focus on a click, and the pane answers keys only from its listbox. Keys go to the focused
  pane's listbox only (`e.target === list`), so Tab is the browser's anywhere else (tools, cover, Write). F2/Enter
  (`tags.editValue`) and ⇧F2 (`tags.editNumber`) open `TagValueEditor` over the cell, placed from the cell's box in the
  scroller (`pane-cursor.ts`'s `editorBox`), re-placed when the scroller resizes, and scrolled into view on open so a
  multiline box at the pane's foot isn't cut off. Enter commits, Esc cancels (claimed, so it never closes the window), a
  click away commits, ⌥Enter adds a line in Comment and Description. A value too long for its cell (cut with …, or
  holding a line break) opens instead as a large wrapping panel (`large`, `needsLargeEditor`): 8 rows, the keys named
  under it, same keys (Enter saves, ⌥Enter a line in Comment and Description only, Esc cancels); a short value, and a
  typed-character start, keep the cell-sized box. A text the row can't send (`sharedEditBlock`: the «multiple values»
  marker or the «…and N more» tail still in it) keeps the box open with a hint saying what to delete, on Enter, ⌘S and a
  click away alike (the box takes focus back, so the typing is never dropped without a word; Esc gives it up). The hint
  follows the typing, goes once the text can be sent, and is scrolled into view when it appears. Case, Replace and Clear
  take the Album cursor row's field while that pane is active, the Tracks pane's active cell (# after ←, else Title)
  while that one is, none once focus leaves both. Delete and ⌘X on a Tracks row act on every selected row when the
  cursor row is one of them, as ⌘V does (`cursorTracks`), else on the cursor row. ⌘A / ⌘⇧A: Select all and Deselect all
  are registered accelerators that fire before the page sees the key, so `menu_handlers.rs` sends `tags-select-all` /
  `tags-deselect-all` to the focused `tags-*` window (`focused_tags_window`); `TagsWindow` selects the text of a text
  box with focus (never a checkbox), else every track, and clears the track selection.
- **⌘X / ⌘C / ⌘V on a field**: Edit > Cut, Copy and Paste go to the focused `tags-*` window as `tags-clipboard`
  (`TagsContent.clipboard`, `tags-clipboard.ts`). A focused text box, or focus in the cover section, gets the same
  action back as the native `cut:` / `copy:` / `paste:` (`tagsNativeEdit`), so the box's own clipboard and its typing
  undo, and the cover's picture paste (`beforepaste` / `paste`, below), work as before; under a dialog nothing else
  happens. Otherwise Copy puts the cursor field's text on the clipboard (Album: the row; a «multiple values» row goes
  FILE BY FILE, one line per scoped track in track order with a file's several values joined by "; ", Mp3tag style:
  `tags.fieldValues` asks the backend (`get_tag_field_values`) and the copy is remembered as `FieldCopy`, a failed ask
  falling back to the distinct values joined by "; " without the marker; Tracks: the active cell, # or Title; an empty
  field copies ""), Cut copies then empties it as Delete does (not when the copy didn't go through), and Paste sets the
  clipboard's plain text (`field-clipboard.ts`: one trailing line break dropped; a one-line field takes the first line,
  a multi-value field joins the lines with "; " and splits on ";" with any spaces, "A;B" being two values, never on a
  comma; Comment and Description keep them) on the Album row in Clear's scope, or on the Tracks cursor row, or on every
  selected row when several are and the cursor is on one. Pasting Cmdr's OWN per-file copy (the clipboard text still
  equals it) onto an Album row gives each file its own values by path in ONE edit (`perFilePaste`: only files in both
  the copy and the scope; a file's two values stay two; any other text pastes as above, so foreign text never goes line
  by line). Each is a pending edit (⌘Z). The clipboard goes through the backend (`copyToClipboard`,
  `readClipboardText`), ❌ not `navigator.clipboard`: the menu's action is no user gesture in the page, so WebKit would
  refuse the read or show its Paste callout. A read that fails, a clipboard with no text (or only blanks), and text over
  the field's limit (`pasteRefusal`: 64 KiB for Comment and Description, 4 KiB for the rest) say so in the status line
  and change nothing.
- **Earlier values suggested** (`field-history.ts`, `ValueSuggestions.svelte`, `TagValueEditor`'s `suggestions`): a
  committed Album edit, a Values… pick, an Album paste and a Title commit/paste remember what was set per field (newest
  first, once each, 50 per field, never Comment or Description; `tagFieldHistory` in `app-status.json`, loaded once per
  window, `rememberValues` fire and forget). The open box lists up to 8 values fitting what is typed (the segment after
  the last ";" in a multi-value field; case and diacritics ignored; prefix before substring; the files' own values
  before the history). Nothing is taken unless ↓/↑ moved to an entry: Enter then takes it and commits, Tab takes it and
  keeps the box; Enter with none highlighted commits the typed text; Esc closes the list first. The input is the
  combobox (`aria-activedescendant`); options are never tab stops. Multiline fields have no list.
- **Tags from file names (F6, `NamePatternPanel`)** opens ready: the last pattern taken (else `%track% %title%`,
  `firstPattern`) is in the box and previewed at once; an error shows only for a Preview or Take of the user's own text,
  never for the preview made on open. The placeholders are listed (`NAME_PLACEHOLDERS`) with a sample each, a click
  inserts one at the caret. Switching to regex mode swaps a stock text for the last regex taken, else a sample
  (`patternForMode`), never the user's own text. A multi-value field's match splits on ";" like typed text
  (`cmdr_tags::tools::from_file_name`).
- **Several values in one box**: a multi-value field's text splits on ";" with any spaces (`MULTI_SPLIT`,
  `parseFieldText`), and its editor says under the box how many values it reads (`valueCountHint`, `TagValueEditor`'s
  `hintOf`) or how to add one. Format field on a multi-value field (backend `text_tools.rs`) copies a lone
  `[=tag.<multi-value field>]` value by value and splits any other rendered text on ";".
- **Why edits are keyed by path**: the session's order can change under the view; every edit stays with its file.
  `open()` fetches the view again (`openTagEditor(id)`, never a restart) when asked, so the list follows the order; the
  unwritten edits live in the backend session and come back with it. A view answer older than one already shown is
  dropped.
- **`settled()` is bounded** (`SETTLE_LIMIT_MS`, 5 s): a call that never answers (a stalled network mount) can't hold
  the window. It answers `false` then, and the discard guard asks "Discard tag changes?" anyway, so Cancel and Esc
  always end in a question or a close.
- **A write press always answers** (`ApplyPanel`, in `WriteDialog`): it waits up to `WRITE_WAIT_LIMIT_MS` (30 s,
  `write-wait.ts`) for the calls out, showing "Finishing the last change…" after `WAITING_SHOWN_AFTER_MS`; a wait that
  gives up, a list that can't be made, and a refused write are worded next to the buttons (`notice`, the `refused`
  step), once: `changes` and `apply` leave the state's shared `error` (the window's top line, for edits) alone. A press
  runs once (`oncePressed`), so a double click or ⌘⏎ before a step shows starts no second write. A write where no file
  was written says "No file was written." first, each file with why. Regression anchor (2026-10-27): on a real 22-file
  audiobook every file was refused for a bad date and the write looked like nothing happened.
- **Apply / undo**: the old tags are recorded before any write; failures are per file and the rest are written; Undo
  restores exactly the written files after asking, and leaves one that changed since (its fingerprint moved) alone.
  Other open sessions keep their unwritten edits, rebased per field.
- **Tag canon**: no diacritics except Comment and Description; ContentKind is Audiobook on first run, then the last
  pick, remembered in `app-status.json` (`write-kind.ts`; Ruling 22, decided without the user: per user, not per
  folder); `getTagChanges` takes the kind and lists what it removes beyond the fields (`removes`, an MP3's `TPE3` under
  Audiobook), so the list matches the write; M4A genre is written only as freeform GENRE (the engine does it); a
  single-file book has no track number.
- **Player** (`track-player.svelte.ts`, `TracksPane`'s ▶ column, F3 and ⌥Space (`tags.play`), `TagsContent`): one
  `HTMLAudioElement` and one `cmdr-media://` URL at a time. `toggle(path)` mints a URL
  (`tagTrackAudioUrl(sessionId, path)`), plays it, and releases it when playback ends: another track, the same track
  again, `stop()`, `ended`, a decode error, or a URL that arrives after a stop (released unused). `TagsContent` stops it
  on destroy, which covers the window closing. A failure (`failed`) shows `multiRename.tags.play.failed`. The audio
  tokens are per tag session on the Rust side (`playback.rs`), and `closeTagEditor` drops what is left. The CSP's
  `media-src 'self' cmdr-media:` lets `<audio>` load them. "Open in <app>" (⇧F3, the footer button) calls
  `openTagsInPlayer` with the selected tracks (or every track), through `runScoped`, and the
  `multiRename.tagEditor.player` setting (`'default'` or a bundle id; hidden, set only by the menu). The label names the
  app (`tag-player.svelte.ts`: the default app's name from `tagPlayerChoices`, else "Open in player"); the arrow beside
  the button opens the menu (default app, other candidates, Choose… via the system's open panel); a pick is remembered
  and opens at once. A chosen app that is gone opens the default and the status line says so (`fellBack`);
  `playerUnavailable` and other failures are worded there too.
- **Scope**: `track-selection.svelte.ts` holds the Tracks pane's selection as the file panes do (`createSelectionState`,
  indices over the view's order; `sync` carries it across a reload by path) and answers `all` (nothing selected), `some`
  (the selected paths, in session order) or `gone` (everything selected vanished in a reload: the run is refused with a
  notice, then the next takes all). Every tool and "Open in <app>" take the scope from `TagsContent.runScoped`, after
  `settled()`. The Album pane follows the selection too: `TagsContent` sends it to `setViewScope` 120 ms after it last
  changed (one call for a run of ⇧↓; sorting doesn't change it, being keyed by path), the backend sums up only those
  tracks in `shared` and says how many in `scopeCount` (the header's "5 of 42 tracks"; `null` for all), and every Album
  edit road (typing, a picked value, Clear, Delete, paste, cut) goes through `editAlbum`, which turns each `setAll` into
  a `setOne` per selected readable track. The track list, cover, dirty marks and bad dates stay over every track. A
  scope is no edit (no undo step). The pane never shows one scope while an edit goes to another: `editAlbum` reads the
  selection before any await (`runScopedFrom`), so a ⌘- or ⇧-click that blurs an open box (its commit) and changes the
  selection in the same mousedown never redirects the value, then `flush`es a selection change still waiting (the view
  shows the new scope before the edit is sent), the scope sender waits for `settled()`, and `replaceView` keeps the
  newest view by the backend's `viewSeq` (stamped under the session lock), not by ask order, so a late answer never
  hides a later scope or edit. A newest view whose `scopeCount` doesn't match the selection sends the scope again, once.
  The editor's and Clear's accessible names say "for 5 of 42 tracks" while scoped (`editLabelScoped`,
  `clearRowLabelScoped`).
- **Filter** (⌘F, `tags.filter`, also routed from Edit > Search files): `TrackFilterBar` above the Tracks header,
  matched by pure `track-filter.ts` (any column, or `title:` / `disc:` / `#:` / `track:` / `file:` / `length:`; case and
  diacritics folded, NFC first for macOS names; a number on # or Disc matches the value's first number; an unknown name
  is plain text). `TrackRow` has no other tags, so Album fields can't be filtered on. `TagsContent` holds the text and
  derives `shown` (indices); the pane draws those rows with their absolute indices, so the cursor, the selection and the
  editor stay on the whole list, and a hidden cursor row moves to the next shown one. `TrackSelection.setShown` makes
  the selection filter-aware: hidden selected tracks stay selected (`hiddenCount`, said beside the field), ⌘A selects
  exactly the shown ones, invert and the header box (add / remove) act on the shown ones and keep hidden ones, ⇧ fills
  skip hidden rows; the header box reflects the shown rows alone. Scope: the selection if any (hidden included), else
  `shown` (the filter's paths, passed explicitly to every tool, the Album pane's `setViewScope` and its edits, paste and
  Delete), else all. A filter showing nothing refuses the run (`filter.noneShown`) rather than widen to all, and the
  Album pane shows no rows and "0 of N tracks (filtered)". Esc in the field or on the list (while the filter is on)
  clears and closes it; ⌘⏎ still writes every changed file. A cover still goes to every file: the cover section and the
  viewer's button say so while the filter hides tracks. The count's live region sits in `TracksPane` from mount (empty
  while closed), so its first count is announced; F3 with no row shown plays nothing.
- **Totals and normalization**: TrackTotal and DiscTotal are tag fields (the numbering wizard sets them; a write keeps
  them). The backend's `store` runs every edit through `cmdr_tags::normalize_for`, so the window shows what the format
  will hold (M4A integers). The one-file-BOOK rule (no track number) is decided on every audio track the session lists
  (`session_files`, readable or not), not on the scope.
- **Text tools live in the app**: find/replace and format a field run in `src-tauri/src/tag_editor/text_tools.rs`,
  reusing Multi-Rename's `Transform`/`Replace`/`Mask`, so the wildcard, case and regex rules match Multi-Rename's; the
  pure tag tools (file name → tags, `cmdr_tags::TagTool::FromFileName`, among them) stay in `cmdr-tags`.
- **Clean up's layout**: the dialog is a `growDownward` panel (body scrolls, footer never does). The Text group's Run
  lives in the FOOTER beside Close (it was in the body, where a tall dialog in a short window pushed it out of sight); a
  failed run's notice stays in the body and is scrolled into view. `.tool` and its rows carry `min-width: 0`, wrap, and
  the column clips sideways overflow (`overflow-x: hidden`), so a wide row (a long field name, the option controls)
  can't add a horizontal scroll bar to the body. Guarded by a stylesheet test, since jsdom does no layout; not seen in a
  real window by the agent that made it.
- **Fix broken Czech characters** (Clean up's Text group, first option; `tags.view.mojibake`, which counts the Tracks
  pane's selection like Run does, per field in `byField`): the dialog ticks it ONCE when anything would change and says
  why (`èert` would become `eert` under Remove diacritics); unticking it with Remove diacritics on makes the first Run
  ask (one sentence, a second press runs). Otherwise it is off until ticked, and ticking it shows how many values would
  change and up to five before → after pairs (the whole session's, not the scope's), and Run repairs them first, then
  the other ticked options. The Apply panel shows a notice with one example and a "Fix Czech characters" button when the
  evidence is strong (`view.mojibake.strong`), and holds Remove diacritics back until then (`èert` would become `eert`);
  nothing is ever repaired unasked. Method and limits: `crates/cmdr-tags/DETAILS.md`.
- **Strip trailing dot and Pad numbers to N digits** (`PadNumbersControls`, in Find and replace and in Clean up's Text
  group): one-shot steps on the values when the tool runs, never a stored state (the next run starts from what the tags
  hold; padding again changes nothing). Pad brings every standalone number in the field (or only the first) to N digits:
  `1` → `01`, `10` stays, `H2O`, `mp3`, `3.14`, `9:5`, `1/2` are left. The backend order in Clean up is Czech repair →
  closing dot → padding → Greek → diacritics → NFC, so `èást` is repaired before any search and "Tasmansky cert" comes
  out of the diacritics step last. In Find and replace the order is search/replace → closing dot → padding, and a step
  may have an empty search when it only strips or pads.
- **F4 saved lists**: `ReplacePanel` collects steps ("Add as step"), saves them by name (`tag-replace-presets.json`,
  backend-seeded built-ins "Czech part words → numbers" and "Kapitola N. - část M. - X → Kapitola NN X - MM": drop a
  closing dot, move the part to the end (`Kapitola 2. - část 1. - X` → `Kapitola 2 X - 1`), then pad every number to two
  digits), and runs a list as `TagTextTool` `steps`: one edit, one ⌘Z. Steps saved with all fields store `fields: null`,
  so a later new field is covered.
- **Strings**: `multiRename.tags.*` in `messages/en/multiRename.json`; other locales hold untranslated skeletons (Czech
  comes with the Czech locale port). `sync-locale-keys.ts` copies a plural message's English branches only, so the extra
  CLDR categories i18n-plural asks for (`many` in es, fr, pt; `few` and `many` in ru, for
  `multiRename.tags.clearField.some`) are English copies added by hand: deliberate, not stale.

- **Values… fills the box, never commits.** A pick (or the ticked list of a multi-value field) goes into the open value
  box through `TagValueEditor.setText`, and with no box open the cursor row's box opens holding it; Enter then makes it
  an edit and Write writes it. The list and its button carry `data-tag-choices`, which the box's `keepsOpen` reads so a
  focus move to them isn't a click away (the button's mousedown is prevented: WebKit gives a clicked button no focus).
  «Change…» renames one whole value through the Replace tool (`^value$`, regex, case-sensitive, in the scope Replace
  uses, `$` doubled in the replacement): ONE pending edit, ⌘Z undoes it; it also changes that value inside lists, so its
  file count can be lower than the files it touches. A combination of values has no «Change…».
- **Tab in a value box** (`TagValueEditor` `onTab`) commits and opens the next (⇧Tab: previous) row's box, in the Tracks
  pane the same cell of the next editable track; past an end the list keeps focus. Without it the browser's Tab went to
  the next control in the DOM, the cover area, which follows the box. The box is keyed by row, so a new one is a new
  box.

## Switching between Multi-Rename, Tags, and the player

One key shape for the three: ⌥M (Multi-Rename), ⌥T (tags), ⌥P (player), in the main window and between the two windows.
⌃M and ⌘⇧E stay as second keys. ⌥ letters were picked over ⌘⇧ ones because ⌘⇧T and ⌘⇧P are upstream's.

The Tags window hands its files back through `switch-to-rename.ts`: a fresh sheet session (`reopen_for_rename`), sent to
the main window, then the Tags window closes. Unwritten tag edits block it and open Review, since a rename would strand
them.

## Comparing two sources

`CompareView` shows the window's files beside the other pane's (`compare-request.ts` asks the main window for the second
session; the window gives it back on leaving). Tracks pair by order (`compare.ts`), a length differing by more than 2 s
is flagged. Both tracks play at once with one muted, so switching the audible side keeps the place. A copy is a pending
edit and an empty source value never removes anything; covers are not copied. Each side writes through the Write dialog.
