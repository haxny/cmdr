/**
 * The Tracks pane's column widths: Title and File each keep a share of the pane, every header has a grab edge (drag,
 * ← / →, double-click to fit) that changes the grid of the header and the rows alike, and the widths are remembered.
 * jsdom has no layout, so `getBoundingClientRect` and `scrollWidth` are stubbed to a known layout.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { tick } from 'svelte'

vi.hoisted(() => {
  vi.stubGlobal('navigator', { userAgent: 'Mozilla/5.0 (Macintosh; Intel Mac OS X)' })
})

vi.mock('#lib/settings/reactive-settings.svelte.js', async (importOriginal) => ({
  ...(await importOriginal<Record<string, unknown>>()),
  getRowHeight: () => 23,
  getStripedRows: () => true,
}))

const saved = vi.hoisted(() => ({ widths: {} as Record<string, number>, saves: [] as Record<string, number>[] }))
vi.mock('#lib/app-status-tag-store.js', async (importOriginal) => ({
  ...(await importOriginal<Record<string, unknown>>()),
  loadTagTrackColumns: () => Promise.resolve(saved.widths),
  saveTagTrackColumns: (widths: Record<string, number>) => {
    saved.saves.push(widths)
    return Promise.resolve()
  },
}))

import type { TrackRow } from '#lib/ipc/bindings.js'
import TracksPane from './TracksPane.svelte'
import { createTrackSelection } from './track-selection.svelte'
import { mountInto, press } from './tag-cell.test-helper'

let cleanup: (() => void) | undefined
let rect: ReturnType<typeof vi.spyOn>
let scrollW: ReturnType<typeof vi.spyOn>

/** The on-screen widths the stubbed layout reports per column. */
const LAYOUT: Record<string, number> = { disc: 36, number: 32, title: 300, length: 52, file: 200 }
let cellScrollWidth = 0

beforeEach(() => {
  saved.widths = {}
  saved.saves = []
  rect = vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
    const col = this.dataset.col
    const width = col !== undefined && this.closest('.tag-pane-header') !== null ? (LAYOUT[col] ?? 0) : 0
    return { width, height: 20, top: 0, left: 0, right: width, bottom: 20, x: 0, y: 0, toJSON: () => ({}) } as DOMRect
  })
  scrollW = vi.spyOn(HTMLElement.prototype, 'scrollWidth', 'get').mockImplementation(() => cellScrollWidth)
})

afterEach(() => {
  cleanup?.()
  cleanup = undefined
  rect.mockRestore()
  scrollW.mockRestore()
})

function track(n: string): TrackRow {
  return {
    path: `/b/${n}.mp3`,
    fileName: `${n}.mp3`,
    track: n,
    disc: null,
    title: `T${n}`,
    durationMs: 61_000,
    quality: null,
    changed: false,
    readError: null,
  }
}

async function mountPane(tracks = [track('01'), track('02')]) {
  const selection = createTrackSelection()
  selection.sync(tracks.map((t) => t.path))
  const mounted = await mountInto(TracksPane, {
    tracks,
    editable: true,
    focused: true,
    cursor: 0,
    onCursorChange: vi.fn(),
    selection,
    playing: null,
    onPlay: vi.fn(),
    onEdit: vi.fn(),
    onClear: vi.fn(),
    onSwitchPane: vi.fn(),
    sort: null,
    onSort: vi.fn(),
  })
  cleanup = mounted.cleanup
  await tick()
  await tick()
  return mounted.root
}

const header = (root: HTMLElement) => root.querySelector<HTMLElement>('.tag-pane-header') as HTMLElement
const row = (root: HTMLElement) => root.querySelector<HTMLElement>('[role="option"]') as HTMLElement
const handle = (root: HTMLElement, col: string) =>
  root.querySelector<HTMLElement>(`.tag-pane-header [data-col="${col}"] [role="separator"]`) as HTMLElement

function pointer(el: HTMLElement, type: string, clientX: number): void {
  const event = new MouseEvent(type, { bubbles: true, cancelable: true, clientX, button: 0 })
  Object.defineProperty(event, 'pointerId', { value: 1 })
  el.dispatchEvent(event)
}

describe('the track columns', () => {
  it('give Title and File the same guaranteed share, so both are in the grid however narrow the window', async () => {
    const root = await mountPane()
    const template = header(root).style.gridTemplateColumns
    expect(template.match(/minmax\(25%, 1fr\)/g)).toHaveLength(2)
    expect(row(root).style.gridTemplateColumns).toBe(template)
  })

  it('draw a grab edge on Disc, #, Title, Length and File (not ☐ or ▶), none on # in a one-file book', async () => {
    const root = await mountPane()
    expect([...root.querySelectorAll('.tag-pane-header [role="separator"]')]).toHaveLength(5)
    cleanup?.()
    const single = await mountPane([track('01')])
    expect([...single.querySelectorAll('.tag-pane-header [role="separator"]')]).toHaveLength(4)
  })

  it('give each grab edge a spoken name and the column’s width as its value', async () => {
    const root = await mountPane()
    const title = handle(root, 'title')
    expect(title.getAttribute('aria-label')).toContain('Title')
    expect(title.getAttribute('aria-valuenow')).toBe('300')
    expect(title.getAttribute('aria-orientation')).toBe('vertical')
    expect(title.tabIndex).toBe(0)
  })

  it('widen a fixed column by dragging its edge, in the header and the rows together, and remember it on release', async () => {
    const root = await mountPane()
    const edge = handle(root, 'disc')
    pointer(edge, 'pointerdown', 100)
    pointer(edge, 'pointermove', 124)
    await tick()
    expect(header(root).style.gridTemplateColumns).toContain(' 60px ')
    expect(row(root).style.gridTemplateColumns).toBe(header(root).style.gridTemplateColumns)
    expect(saved.saves).toHaveLength(0)
    pointer(edge, 'pointerup', 124)
    await tick()
    expect(saved.saves).toEqual([{ disc: 60 }])
  })

  it('trade width between Title and File when their boundary is dragged', async () => {
    const root = await mountPane()
    const edge = handle(root, 'title')
    pointer(edge, 'pointerdown', 500)
    pointer(edge, 'pointermove', 540)
    pointer(edge, 'pointerup', 540)
    await tick()
    expect(header(root).style.gridTemplateColumns).toContain('minmax(25%, 340fr)')
    expect(header(root).style.gridTemplateColumns).toContain('minmax(25%, 160fr)')
    expect(saved.saves.at(-1)).toEqual({ title: 340, file: 160 })
  })

  it('step a column with ← and → from its grab edge, and ⇧ takes a big step', async () => {
    const root = await mountPane()
    const edge = handle(root, 'length')
    await press(edge, 'ArrowRight')
    expect(header(root).style.gridTemplateColumns).toContain(' 60px ')
    await press(edge, 'ArrowLeft', { shiftKey: true })
    // The stubbed layout stays at 52 px, so a 32 px step left lands under the 40 px floor.
    expect(saved.saves.at(-1)).toEqual({ length: 40 })
  })

  it('leave the list’s own ← / → alone: a key on the grab edge moves no cell', async () => {
    const root = await mountPane()
    const list = root.querySelector<HTMLElement>('[role="listbox"]') as HTMLElement
    const before = root.querySelector('[role="status"]')?.textContent
    await press(handle(root, 'length'), 'ArrowLeft')
    expect(root.querySelector('[role="status"]')?.textContent).toBe(before)
    expect(list.getAttribute('aria-activedescendant')).toBe('tag-track-row-0')
  })

  it('fit a column to its widest cell on a double-click', async () => {
    const root = await mountPane()
    cellScrollWidth = 150
    handle(root, 'length').dispatchEvent(new MouseEvent('dblclick', { bubbles: true }))
    await tick()
    expect(header(root).style.gridTemplateColumns).toContain(' 154px ')
    expect(saved.saves.at(-1)).toEqual({ length: 154 })
  })

  it('start from the widths the user saved before', async () => {
    saved.widths = { disc: 50, title: 420, file: 180 }
    const root = await mountPane()
    const template = header(root).style.gridTemplateColumns
    expect(template).toContain(' 50px ')
    expect(template).toContain('minmax(25%, 420fr)')
  })

  it('keep the grab edge outside the sort button', async () => {
    const root = await mountPane()
    // The edge is a sibling of the sort button, not inside it, so a click on it can never reach the button.
    expect(root.querySelector('.tag-pane-header [data-col="title"] button')?.contains(handle(root, 'title'))).toBe(
      false,
    )
  })
})
