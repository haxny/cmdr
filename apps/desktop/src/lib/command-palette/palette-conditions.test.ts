/**
 * The shared answer to "does this conditional palette row apply right now?". The palette and the
 * command line both read it, so a row the palette hides can't be run by name from the line.
 */
import { describe, it, expect, vi, beforeEach } from 'vitest'

const state = vi.hoisted(() => ({ shares: false, undo: false, tags: false }))

vi.mock('#lib/file-explorer/pane/focused-pane-reads.js', () => ({
  getFocusedPanePath: () => '/x',
  getFocusedPaneVolumeId: () => 'root',
}))
vi.mock('#lib/file-explorer/pane/volume/volume-capabilities.js', () => ({
  capabilitiesForPane: () => ({ canShareLinks: state.shares }),
}))
vi.mock('#lib/file-operations/delete/trash-undo.js', () => ({
  isTrashUndoAvailable: () => state.undo,
  trashUndoCommandLabel: () => 'Undo move to trash',
}))
vi.mock('#lib/file-explorer/pane/volume/focused-pane-availability.svelte.js', () => ({
  commandAvailableHere: () => true,
}))
vi.mock('#lib/settings/index.js', () => ({ getSetting: () => state.tags }))

import { paletteConditionHolds } from './palette-conditions'

describe('paletteConditionHolds', () => {
  beforeEach(() => {
    state.shares = false
    state.undo = false
    state.tags = false
  })

  it('answers each condition from its live source', () => {
    expect(paletteConditionHolds('focusedPaneSharesLinks')).toBe(false)
    expect(paletteConditionHolds('trashUndoAvailable')).toBe(false)
    expect(paletteConditionHolds('tagEditorOn')).toBe(false)
    state.shares = true
    state.undo = true
    state.tags = true
    expect(paletteConditionHolds('focusedPaneSharesLinks')).toBe(true)
    expect(paletteConditionHolds('trashUndoAvailable')).toBe(true)
    expect(paletteConditionHolds('tagEditorOn')).toBe(true)
  })
})
