/** Tier 3 a11y test for `ColumnResizeHandle.svelte` inside a Tracks-pane header cell. */
import { afterEach, describe, it, vi } from 'vitest'
import { expectNoA11yViolations } from '#lib/test-a11y.js'
import TrackSortHeader from './TrackSortHeader.svelte'
import { mountInto } from './tag-cell.test-helper'

let cleanup: (() => void) | undefined
afterEach(() => {
  cleanup?.()
  cleanup = undefined
})

describe('ColumnResizeHandle a11y', () => {
  it('a header cell with its grab edge has no violations', async () => {
    const mounted = await mountInto(TrackSortHeader, {
      sortKey: 'title',
      label: 'Title',
      current: null,
      onClick: vi.fn(),
      col: 'title',
      resize: {
        width: 300,
        min: 60,
        max: 4000,
        onBegin: vi.fn(),
        onDragBy: vi.fn(),
        onEnd: vi.fn(),
        onNudge: vi.fn(),
        onFit: vi.fn(),
      },
    })
    cleanup = mounted.cleanup
    await expectNoA11yViolations(mounted.root)
  })
})
