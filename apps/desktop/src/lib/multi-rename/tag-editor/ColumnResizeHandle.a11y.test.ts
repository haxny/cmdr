/** Tier 3 a11y test for `ColumnResizeHandle.svelte` inside a Tracks-pane header cell. */
import { afterEach, describe, it, vi } from 'vitest'
import { expectNoA11yViolations } from '#lib/test-a11y.js'
import { mount, tick, unmount } from 'svelte'
import TrackSortHeader from './TrackSortHeader.svelte'

let cleanup: (() => void) | undefined
afterEach(() => {
  cleanup?.()
  cleanup = undefined
})

describe('ColumnResizeHandle a11y', () => {
  it('a header cell with its grab edge has no violations', async () => {
    const root = document.createElement('div')
    document.body.appendChild(root)
    const header = mount(TrackSortHeader, {
      target: root,
      props: {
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
      },
    })
    cleanup = () => {
      void unmount(header)
      root.remove()
    }
    await tick()
    await expectNoA11yViolations(root)
  })
})
