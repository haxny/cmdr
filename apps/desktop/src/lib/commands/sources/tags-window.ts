/**
 * The Tags window's own keys (`Tags window`, fork, behind `multiRename.tagEditor`). Pure data; the window's keydown
 * asks `eventMatchesCommand` for each (`multi-rename/tag-editor/TagsWindow.svelte`). Every key is fixed (`fixedKey`):
 * Settings doesn't rebind them; the window still reads the shortcuts store, so lifting that is a flag per entry. See `../command-registry.ts` for how the
 * scope arrays are concatenated.
 */
import type { CommandSource } from '../types'
import { cmdOrCtrl, concatShortcuts, macOnly, sameOnAll } from '../platform-shortcuts'
import { BLOCKED_BY_DIALOGS } from '../while-dialog-open'

/** Every entry shares these: the window answers them itself, never the dispatch spine. */
const tagsWindowKey = {
  scope: 'Tags window',
  showInPalette: false,
  whileDialogOpen: BLOCKED_BY_DIALOGS,
  fixedKey: true,
} as const

export const tagsWindowCommands: CommandSource[] = [
  // Asks "Discard tag changes?" first when edits are unwritten. ⌘W also reaches the window as the native Close tab
  // item, which closes the focused child window through its close request: the same guard.
  {
    id: 'tags.close',
    nameKey: 'commands.tagsClose.label',
    shortcuts: concatShortcuts(sameOnAll('Escape'), cmdOrCtrl('⌘W')),
    ...tagsWindowKey,
  },
  // The two panes (Album | Tracks) switch like the main window's file panes (`pane.switch`). Answered by the pane
  // that has focus (`AlbumPane` / `TracksPane`), so Tab stays the browser's anywhere else in the window.
  { id: 'tags.switchPane', nameKey: 'commands.tagsSwitchPane.label', shortcuts: sameOnAll('Tab'), ...tagsWindowKey },
  // Edits the cursor row's value in place, as F2 renames a file: the Album pane's value, the Tracks pane's Title.
  {
    id: 'tags.editValue',
    nameKey: 'commands.tagsEditValue.label',
    shortcuts: sameOnAll('F2', 'Enter'),
    ...tagsWindowKey,
  },
  { id: 'tags.editNumber', nameKey: 'commands.tagsEditNumber.label', shortcuts: sameOnAll('⇧F2'), ...tagsWindowKey },
  // Plays or stops the Tracks pane's cursor row. Plain Space selects (`selection.toggle`), as in a file pane, so the
  // second key is ⌥Space (macOS sends a non-breaking space for it, which `TracksPane` claims when it acts).
  {
    id: 'tags.play',
    nameKey: 'commands.tagsPlay.label',
    shortcuts: concatShortcuts(sameOnAll('F3'), macOnly('⌥Space')),
    ...tagsWindowKey,
  },
  // The function-key bar's tools (`TagsFunctionKeyBar`): each opens its dialog over the panes and runs on the Tracks
  // pane's selection. The window's keydown answers them (`TagsWindow`), never while a value is typed.
  {
    id: 'tags.openInPlayer',
    nameKey: 'commands.tagsOpenInPlayer.label',
    shortcuts: concatShortcuts(sameOnAll('⇧F3'), sameOnAll('⌥P')),
    ...tagsWindowKey,
  },
  { id: 'tags.replace', nameKey: 'commands.tagsReplace.label', shortcuts: sameOnAll('F4'), ...tagsWindowKey },
  { id: 'tags.case', nameKey: 'commands.tagsCase.label', shortcuts: sameOnAll('⇧F4'), ...tagsWindowKey },
  { id: 'tags.format', nameKey: 'commands.tagsFormat.label', shortcuts: sameOnAll('F5'), ...tagsWindowKey },
  { id: 'tags.cleanUp', nameKey: 'commands.tagsCleanUp.label', shortcuts: sameOnAll('⇧F5'), ...tagsWindowKey },
  { id: 'tags.fromName', nameKey: 'commands.tagsFromName.label', shortcuts: sameOnAll('F6'), ...tagsWindowKey },
  { id: 'tags.number', nameKey: 'commands.tagsNumber.label', shortcuts: sameOnAll('F7'), ...tagsWindowKey },
  { id: 'tags.clearField', nameKey: 'commands.tagsClearField.label', shortcuts: sameOnAll('F8'), ...tagsWindowKey },
  {
    id: 'tags.removeExtras',
    nameKey: 'commands.tagsRemoveExtras.label',
    shortcuts: sameOnAll('⇧F8'),
    ...tagsWindowKey,
  },
  // Writes at once, no list first; the status line says how many files. From a value being typed it sends that value
  // first. ⌘⏎ is first: it's the chip the bar shows.
  { id: 'tags.write', nameKey: 'commands.tagsWrite.label', shortcuts: cmdOrCtrl('⌘Enter', '⌘S'), ...tagsWindowKey },
  // Lists the changes in a dialog (the Write dialog), then writes on confirm.
  { id: 'tags.review', nameKey: 'commands.tagsReview.label', shortcuts: cmdOrCtrl('⌘⇧S'), ...tagsWindowKey },
  // Undoes the last pending edit at once; with none, the last write (asks first). While a value is typed ⌘Z (and
  // ⇧⌘Z) stay the box's own text undo. No key of its own: `edit.undo` (App) holds ⌘Z / Ctrl+Z, and the window runs
  // this command on that key (`TagsWindow.svelte`), so the two never claim one combo in overlapping scopes.
  { id: 'tags.undo', nameKey: 'commands.tagsUndo.label', shortcuts: sameOnAll(), ...tagsWindowKey },
  { id: 'tags.redo', nameKey: 'commands.tagsRedo.label', shortcuts: cmdOrCtrl('⌘⇧Z'), ...tagsWindowKey },
  // Opens the Tracks pane's filter field (`TracksPane`), as ⌘F searches in the main window. Edit > Search files holds
  // ⌘F too, so the press also comes by the native menu (`menu_key_command_of`).
  { id: 'tags.filter', nameKey: 'commands.tagsFilter.label', shortcuts: cmdOrCtrl('⌘F'), ...tagsWindowKey },
  // Back to Multi-Rename over the same files, on the main window's own key for it (`file.multiRename`), which also
  // comes by the native menu (`menu_key_command_of`).
  {
    id: 'tags.toRename',
    nameKey: 'commands.tagsToRename.label',
    shortcuts: { macos: ['⌃M', '⌥M'], windows: ['Ctrl+M', 'Alt+M'], linux: ['Ctrl+M', 'Alt+M'] },
    ...tagsWindowKey,
  },
]
