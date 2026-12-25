/**
 * Whether each conditional palette row applies right now. Shared by the palette and the command line, so a
 * row the palette hides can't be run by name from the line either.
 */
import type { PaletteCondition } from '#lib/commands/index.js'
import { getFocusedPanePath, getFocusedPaneVolumeId } from '#lib/file-explorer/pane/focused-pane-reads.js'
import { capabilitiesForPane } from '#lib/file-explorer/pane/volume/volume-capabilities.js'
import { commandAvailableHere } from '#lib/file-explorer/pane/volume/focused-pane-availability.svelte.js'
import { isTrashUndoAvailable } from '#lib/file-operations/delete/trash-undo.js'
import { isSmbShareVolume } from '#lib/file-explorer/network/share-parent-row.svelte.js'
import { getSetting } from '#lib/settings/index.js'
import { getVolumes } from '#lib/stores/volume-store.svelte.js'

/**
 * A record, so a new `PaletteCondition` doesn't compile until it's answered here. Read through the focused
 * pane's routed kind, so an archive's insides on a bucket don't count.
 */
const PALETTE_CONDITIONS: Record<PaletteCondition, () => boolean> = {
  focusedPaneSharesLinks: () => capabilitiesForPane(getFocusedPaneVolumeId(), getFocusedPanePath()).canShareLinks,
  // "Show or hide “..”" acts on the focused pane's SMB share, so it's offered only on one.
  focusedPaneOnSmbShare: () => {
    const volumeId = getFocusedPaneVolumeId()
    return isSmbShareVolume(getVolumes().find((volume) => volume.id === volumeId))
  },
  // Like the greyed-out File menu item, by the same rule.
  focusedPaneChangesAttributes: () => commandAvailableHere('file.changeAttributes'),
  focusedPaneHoldsTags: () => commandAvailableHere('pane.filterByTag'),
  // Like the greyed-out Edit menu item: a row that could only do nothing isn't offered.
  trashUndoAvailable: isTrashUndoAvailable,
  // Fork: Edit tags is offered only while the opt-in tag editor setting is on.
  tagEditorOn: () => getSetting('multiRename.tagEditor'),
}

export function paletteConditionHolds(condition: PaletteCondition): boolean {
  return PALETTE_CONDITIONS[condition]()
}
