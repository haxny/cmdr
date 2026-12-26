/**
 * The Tracks pane: ☐ ▶ # Title Length File rows drawn like a file pane, selection that works like files (Space,
 * Insert, ⇧↓, ⌘A, through `classifySelectionKey` + `createSelectionState`), F2 / ⇧F2 editing Title / # in place,
 * and ⌥Space playing the cursor row.
 */
import { afterEach, describe, expect, it, vi } from 'vitest'
import { mount, tick, unmount } from 'svelte'

// The registry reads `isMacOS()` at module load, so the UA is stubbed before the imports (⌘A, ⌥Space).
vi.hoisted(() => {
  vi.stubGlobal('navigator', { userAgent: 'Mozilla/5.0 (Macintosh; Intel Mac OS X)' })
})

vi.mock('#lib/settings/reactive-settings.svelte.js', async (importOriginal) => ({
  ...(await importOriginal<Record<string, unknown>>()),
  getRowHeight: () => 23,
  getStripedRows: () => true,
}))

import type { TrackRow, TrackSort } from '#lib/ipc/bindings.js'
import type { TagEdit } from '#lib/tauri-commands/index.js'
import TracksPane from './TracksPane.svelte'
import { createTrackSelection } from './track-selection.svelte'
import { mountInto, press, typeInto } from './tag-cell.test-helper'

let cleanup: (() => void) | undefined
afterEach(() => {
  cleanup?.()
  cleanup = undefined
})

function track(n: string, over: Partial<TrackRow> = {}): TrackRow {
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
    ...over,
  }
}

const TRACKS = [track('01'), track('02'), track('03'), track('04', { readError: 'unreadable' })]

async function mountPane(
  over: { tracks?: TrackRow[]; editable?: boolean; cursor?: number; sort?: TrackSort | null; playing?: string } = {},
) {
  const tracks = over.tracks ?? TRACKS
  const selection = createTrackSelection()
  selection.sync(tracks.map((t) => t.path))
  const onEdit = vi.fn((_edits: TagEdit[]) => Promise.resolve())
  const onCursorChange = vi.fn()
  const onSwitchPane = vi.fn()
  const onPlay = vi.fn()
  const onSort = vi.fn()
  const onClear = vi.fn()
  const mounted = await mountInto(TracksPane, {
    tracks,
    editable: over.editable ?? true,
    focused: true,
    cursor: over.cursor ?? 0,
    onCursorChange,
    selection,
    playing: over.playing ?? null,
    onPlay,
    onEdit,
    onClear,
    onSwitchPane,
    sort: over.sort ?? null,
    onSort,
  })
  cleanup = mounted.cleanup
  const list = mounted.root.querySelector<HTMLElement>('[role="listbox"]')
  if (!list) throw new Error('no listbox')
  return { root: mounted.root, list, selection, onEdit, onClear, onCursorChange, onSwitchPane, onPlay, onSort }
}

const rowsOf = (root: HTMLElement) => [...root.querySelectorAll<HTMLElement>('[role="option"]')]
const editorOf = (root: HTMLElement) => root.querySelector<HTMLInputElement>('.tag-value-editor')

import { beforeEach as beforeEachTest } from 'vitest'
import { withPlatform } from '#lib/platform/test-platform.js'

beforeEachTest(() => withPlatform('macos'))

describe('TracksPane look', () => {
  it('rows carry the file-list classes, the setting’s row height, and the selection', async () => {
    const { root, list, selection } = await mountPane({ cursor: 2 })
    expect(list.getAttribute('aria-multiselectable')).toBe('true')
    selection.toggleAt(1)
    await tick()
    const rows = rowsOf(root)
    expect(rows).toHaveLength(4)
    for (const row of rows) {
      expect(row.classList.contains('file-entry')).toBe(true)
      expect(row.style.height).toBe('23px')
    }
    expect(rows[1].classList.contains('is-selected')).toBe(true)
    expect(rows[1].getAttribute('aria-selected')).toBe('true')
    expect(rows[1].classList.contains('is-striped')).toBe(true)
    expect(rows[2].classList.contains('is-under-cursor')).toBe(true)
  })

  it('the columns are ☐ ▶ Disc # Title Length File; Title and File flex with a guaranteed share, the file name is cut with …', async () => {
    const { root } = await mountPane()
    const template = rowsOf(root)[0].style.gridTemplateColumns
    expect(template.match(/minmax\(25%, 1fr\)/g)).toHaveLength(2)
    expect(template).not.toMatch(/max-content|auto/)
    const cells = [...rowsOf(root)[0].children].map((cell) => cell.getAttribute('data-col'))
    expect(cells).toEqual(['mark', 'play', 'disc', 'number', 'title', 'length', 'file'])
    const heads = [...root.querySelectorAll('.tag-pane-header > *')].map((cell) => cell.getAttribute('data-col'))
    expect(heads).toEqual(['mark', 'play', 'disc', 'number', 'title', 'length', 'file'])
    expect(rowsOf(root)[0].querySelector('[data-col="file"]')?.classList.contains('cut')).toBe(true)
  })

  it('each header cell sits over its column: one grid cell per column, in the rows’ order, aligned as the cells', async () => {
    for (const tracks of [TRACKS, TRACKS.slice(0, 1)]) {
      const { root } = await mountPane({ tracks })
      const header = root.querySelector<HTMLElement>('.tag-pane-header')
      const row = rowsOf(root)[0]
      if (!header) throw new Error('no header')
      // Only cells in the grid's flow take a column: an `.sr-only` (absolute) child takes none.
      const inFlow = (el: HTMLElement) =>
        [...el.children].filter(
          (child): child is HTMLElement => child instanceof HTMLElement && !child.classList.contains('sr-only'),
        )
      const cols = (el: HTMLElement) => inFlow(el).map((child) => child.dataset.col)
      expect(cols(header)).toEqual(cols(row))
      expect(header.style.gridTemplateColumns).toBe(row.style.gridTemplateColumns)
      // A right-aligned column is right-aligned in both, so the label ends where the numbers end.
      inFlow(header).forEach((cell, index) => {
        const rowCell = inFlow(row)[index]
        expect(cell.classList.contains('align-right'), cell.dataset.col).toBe(rowCell.classList.contains('end'))
      })
      cleanup?.()
      cleanup = undefined
    }
  })

  it('a single-file book has no # column', async () => {
    const { root } = await mountPane({ tracks: [track('01')] })
    expect(rowsOf(root)[0].querySelector('[data-col="number"]')).toBeNull()
  })
})

describe('TracksPane keys', () => {
  it('arrows move the cursor, Tab asks for the other pane', async () => {
    const { list, onCursorChange, onSwitchPane } = await mountPane()
    await press(list, 'ArrowDown')
    expect(onCursorChange).toHaveBeenLastCalledWith(1)
    await press(list, 'Tab')
    expect(onSwitchPane).toHaveBeenCalledTimes(1)
  })

  it('Space toggles the cursor row, Insert toggles and moves down', async () => {
    const { list, selection, onCursorChange } = await mountPane({ cursor: 1 })
    const space = await press(list, ' ', { code: 'Space' })
    expect(space.defaultPrevented).toBe(true)
    expect(selection.scope()).toEqual({ kind: 'some', paths: ['/b/02.mp3'] })
    await press(list, 'Insert')
    expect(selection.scope()).toEqual({ kind: 'all' })
    expect(onCursorChange).toHaveBeenLastCalledWith(2)
  })

  it('⇧↓ extends the selection as the cursor moves', async () => {
    const { list, selection, onCursorChange } = await mountPane()
    await press(list, 'ArrowDown', { shiftKey: true })
    expect(onCursorChange).toHaveBeenLastCalledWith(1)
    expect(selection.scope()).toEqual({ kind: 'some', paths: ['/b/01.mp3'] })
  })

  it('⌘A selects every track', async () => {
    const { list, selection } = await mountPane()
    await press(list, 'a', { metaKey: true })
    expect(selection.count).toBe(4)
  })

  it('F2 edits the Title of the cursor row, Enter commits through onEdit', async () => {
    const { root, list, onEdit } = await mountPane({ cursor: 1 })
    await press(list, 'F2')
    const editor = editorOf(root)
    if (!editor) throw new Error('no editor')
    expect(editor.value).toBe('T02')
    await typeInto(editor, 'Konec')
    await press(editor, 'Enter')
    expect(onEdit).toHaveBeenCalledWith([{ kind: 'setOne', path: '/b/02.mp3', field: 'title', values: ['Konec'] }])
  })

  it('Tab in the open Title box commits it and opens the next track’s Title box', async () => {
    const { root, list, onEdit } = await mountPane({ cursor: 0 })
    await press(list, 'F2')
    const editor = editorOf(root)
    if (!editor) throw new Error('no editor')
    await typeInto(editor, 'Prvni')

    const tab = await press(editor, 'Tab')

    expect(tab.defaultPrevented).toBe(true)
    expect(onEdit).toHaveBeenCalledWith([{ kind: 'setOne', path: '/b/01.mp3', field: 'title', values: ['Prvni'] }])
    expect(editorOf(root)?.value).toBe('T02')
  })

  it('⇧F2 edits #, and Esc cancels', async () => {
    const { root, list, onEdit } = await mountPane()
    await press(list, 'F2', { shiftKey: true })
    const editor = editorOf(root)
    if (!editor) throw new Error('no editor')
    expect(editor.value).toBe('01')
    await typeInto(editor, '7')
    await press(editor, 'Escape')
    await tick()
    expect(onEdit).not.toHaveBeenCalled()
    expect(editorOf(root)).toBeNull()
  })

  it('an unreadable track opens no editor', async () => {
    const { root, list } = await mountPane({ cursor: 3 })
    await press(list, 'F2')
    expect(editorOf(root)).toBeNull()
  })

  it('⌥Space plays the cursor row and claims the key', async () => {
    const { list, onPlay } = await mountPane({ cursor: 2 })
    const event = await press(list, ' ', { code: 'Space', altKey: true })
    expect(onPlay).toHaveBeenCalledWith('/b/03.mp3')
    expect(event.defaultPrevented).toBe(true)
  })

  it('⌥Space on an unreadable track plays nothing', async () => {
    const { list, onPlay } = await mountPane({ cursor: 3 })
    await press(list, ' ', { code: 'Space', altKey: true })
    expect(onPlay).not.toHaveBeenCalled()
  })
})

describe('TracksPane mouse', () => {
  it('a click on ☐ toggles that track, a click on ▶ plays it', async () => {
    const { root, selection, onPlay } = await mountPane()
    rowsOf(root)[2]
      .querySelector<HTMLElement>('[data-col="mark"]')
      ?.dispatchEvent(new MouseEvent('click', { bubbles: true }))
    expect(selection.scope()).toEqual({ kind: 'some', paths: ['/b/03.mp3'] })
    rowsOf(root)[1]
      .querySelector<HTMLElement>('[data-col="play"]')
      ?.dispatchEvent(new MouseEvent('click', { bubbles: true }))
    expect(onPlay).toHaveBeenCalledWith('/b/02.mp3')
  })

  it('the header box selects every track, then none', async () => {
    const { root, selection } = await mountPane()
    const all = root.querySelector<HTMLInputElement>('input[aria-label="Select all tracks"]')
    all?.click()
    await tick()
    expect(selection.count).toBe(4)
    all?.click()
    await tick()
    expect(selection.count).toBe(0)
  })
})

describe('TracksPane order and edits', () => {
  it('after a reorder, F2 on the first row edits the new first file (edits are keyed by path)', async () => {
    const onEdit = vi.fn()
    const first = track('01')
    const second = track('02')
    const selection = createTrackSelection()
    const props = $state({
      tracks: [first, second],
      editable: true,
      focused: true,
      cursor: 0,
      onCursorChange: () => {},
      selection,
      playing: null,
      onPlay: () => {},
      onEdit,
      onClear: () => {},
      onSwitchPane: () => {},
      sort: null,
      onSort: () => {},
    })
    const root = document.createElement('div')
    document.body.appendChild(root)
    const pane = mount(TracksPane, { target: root, props })
    cleanup = () => {
      void unmount(pane)
      root.remove()
    }
    await tick()
    props.tracks = [second, first]
    await tick()
    const list = root.querySelector<HTMLElement>('[role="listbox"]')
    if (!list) throw new Error('no listbox')
    await press(list, 'F2')
    const editor = editorOf(root)
    if (!editor) throw new Error('no editor')
    expect(editor.value).toBe('T02')
    await typeInto(editor, 'Beta')
    await press(editor, 'Enter')
    expect(onEdit).toHaveBeenCalledWith([{ kind: 'setOne', path: '/b/02.mp3', field: 'title', values: ['Beta'] }])
  })

  it('an emptied title removes it from that file', async () => {
    const { root, list, onEdit } = await mountPane()
    await press(list, 'F2')
    const editor = editorOf(root)
    if (!editor) throw new Error('no editor')
    await typeInto(editor, '')
    await press(editor, 'Enter')
    expect(onEdit).toHaveBeenCalledWith([{ kind: 'setOne', path: '/b/01.mp3', field: 'title', values: [] }])
  })
})

describe('TracksPane after a click', () => {
  function mouseDown(el: Element, init: MouseEventInit = {}): MouseEvent {
    const event = new MouseEvent('mousedown', { bubbles: true, cancelable: true, ...init })
    el.dispatchEvent(event)
    return event
  }

  it('a click on a row keeps focus on the list, so ↓, Space, and F2 act', async () => {
    const { root, list, selection, onCursorChange } = await mountPane()
    const row = rowsOf(root)[1]
    expect(row.hasAttribute('tabindex')).toBe(false)
    expect(mouseDown(row).defaultPrevented).toBe(true)
    expect(document.activeElement).toBe(list)
    expect(onCursorChange).toHaveBeenLastCalledWith(1)
    const target = document.activeElement as HTMLElement
    await press(target, 'ArrowDown')
    expect(onCursorChange).toHaveBeenCalledTimes(2)
    await press(target, ' ', { code: 'Space' })
    expect(selection.count).toBe(1)
    await press(target, 'F2')
    expect(editorOf(root)).not.toBeNull()
  })

  it('⌘-click on ☐ toggles the track once, not twice', async () => {
    const { root, selection } = await mountPane()
    const mark = rowsOf(root)[2].querySelector<HTMLElement>('[data-col="mark"]')
    if (!mark) throw new Error('no mark')
    mouseDown(mark, { metaKey: true })
    mark.dispatchEvent(new MouseEvent('click', { bubbles: true, metaKey: true }))
    expect(selection.scope()).toEqual({ kind: 'some', paths: ['/b/03.mp3'] })
  })

  it('⌘-click on the row elsewhere toggles it, as on files', async () => {
    const { root, selection } = await mountPane()
    mouseDown(rowsOf(root)[0], { metaKey: true })
    expect(selection.scope()).toEqual({ kind: 'some', paths: ['/b/01.mp3'] })
  })
})

const headerButton = (root: HTMLElement, label: string) => {
  const button = [...root.querySelectorAll<HTMLButtonElement>('.tag-pane-header button')].find(
    (b) => b.querySelector('.label')?.textContent === label,
  )
  if (!button) throw new Error(`no ${label} header`)
  return button
}

describe('TracksPane sorting', () => {
  it.each([
    ['#', 'discTrack'],
    ['Title', 'title'],
    ['Length', 'length'],
    ['Filename', 'fileName'],
  ])('clicking %s sorts ascending, and a second click on the active header descending', async (label, key) => {
    const { root, onSort } = await mountPane()
    headerButton(root, label).click()
    expect(onSort).toHaveBeenLastCalledWith({ key, descending: false })
    cleanup?.()

    const active = await mountPane({ sort: { key: key as TrackSort['key'], descending: false } })
    headerButton(active.root, label).click()
    expect(active.onSort).toHaveBeenLastCalledWith({ key, descending: true })
  })

  it('a click on the active descending header sorts ascending again', async () => {
    const { root, onSort } = await mountPane({ sort: { key: 'title', descending: true } })
    headerButton(root, 'Title').click()
    expect(onSort).toHaveBeenLastCalledWith({ key: 'title', descending: false })
  })

  it('a click on another header starts ascending', async () => {
    const { root, onSort } = await mountPane({ sort: { key: 'title', descending: true } })
    headerButton(root, 'Length').click()
    expect(onSort).toHaveBeenLastCalledWith({ key: 'length', descending: false })
  })

  it('the active header shows its direction', async () => {
    const { root } = await mountPane({ sort: { key: 'length', descending: true } })
    expect(headerButton(root, 'Length').getAttribute('aria-label')).toBe('Length, sorted descending')
    expect(headerButton(root, 'Title').getAttribute('aria-label')).toBe('Title, not sorted')
  })

  it('☐ and ▶ are not sortable, and a single-file book has no # header', async () => {
    const { root } = await mountPane()
    expect(root.querySelectorAll('.tag-pane-header button.sortable-header')).toHaveLength(5)
    cleanup?.()
    const single = await mountPane({ tracks: [track('01')] })
    expect(single.root.querySelectorAll('.tag-pane-header button.sortable-header')).toHaveLength(4)
  })

  it('the Disc header sorts like #: disc, then track', async () => {
    const { root, onSort } = await mountPane({ sort: { key: 'title', descending: false } })
    headerButton(root, 'Disc').click()
    expect(onSort).toHaveBeenCalledWith({ key: 'discTrack', descending: false })
  })

  it('sorted by disc and track, only # says so; Disc stays clickable and toggles that order', async () => {
    const { root, onSort } = await mountPane({ sort: { key: 'discTrack', descending: false } })
    expect(headerButton(root, '#').getAttribute('aria-label')).toBe('#, sorted ascending')
    expect(headerButton(root, 'Disc').getAttribute('aria-label')).toBe('Disc, not sorted')
    headerButton(root, 'Disc').click()
    expect(onSort).toHaveBeenCalledWith({ key: 'discTrack', descending: true })
  })

  it('a header click does not move the cursor or the selection', async () => {
    const { root, onCursorChange, selection } = await mountPane()
    headerButton(root, 'Title').click()
    expect(onCursorChange).not.toHaveBeenCalled()
    expect(selection.count).toBe(0)
  })
})

describe('TracksPane double-click', () => {
  const dblclick = async (el: Element | null) => {
    el?.dispatchEvent(new MouseEvent('dblclick', { bubbles: true }))
    await tick()
  }

  it('double-click on the # cell edits the number', async () => {
    const { root } = await mountPane()
    await dblclick(rowsOf(root)[1].querySelector('[data-col="number"]'))
    expect(editorOf(root)?.value).toBe('02')
  })

  it('double-click on Title edits the title', async () => {
    const { root } = await mountPane()
    await dblclick(rowsOf(root)[1].querySelector('[data-col="title"]'))
    expect(editorOf(root)?.value).toBe('T02')
  })

  it('double-click on ▶ or ☐ opens nothing', async () => {
    const { root } = await mountPane()
    await dblclick(rowsOf(root)[1].querySelector('[data-col="play"]'))
    await dblclick(rowsOf(root)[1].querySelector('[data-col="mark"]'))
    expect(editorOf(root)).toBeNull()
  })
})

describe('TracksPane header alignment', () => {
  it('the header’s scroll bar width is the scroller’s offsetWidth minus clientWidth', async () => {
    const offset = vi.spyOn(HTMLElement.prototype, 'offsetWidth', 'get').mockImplementation(function (
      this: HTMLElement,
    ) {
      return this.classList.contains('full-list') ? 316 : 0
    })
    const client = vi.spyOn(HTMLElement.prototype, 'clientWidth', 'get').mockImplementation(function (
      this: HTMLElement,
    ) {
      return this.classList.contains('full-list') ? 306 : 0
    })
    try {
      const { root } = await mountPane()
      const header = root.querySelector<HTMLElement>('.tag-pane-header')
      expect(header?.style.getPropertyValue('--spacing-scrollbar-width')).toBe('10px')
    } finally {
      offset.mockRestore()
      client.mockRestore()
    }
  })

  it('the select-all column is as wide as its 16px Checkbox, whatever the font scale', async () => {
    const { root } = await mountPane()
    expect(root.querySelector<HTMLElement>('.tag-pane-header')?.style.gridTemplateColumns.startsWith('16px ')).toBe(
      true,
    )
  })
})

describe('TracksPane type-to-edit and Delete', () => {
  it('typing a letter or a digit on a row opens its Title holding exactly that character', async () => {
    const { root, list } = await mountPane({ cursor: 1 })
    await press(list, 'H')
    const editor = editorOf(root)
    if (!editor) throw new Error('no editor')
    expect(editor.value).toBe('H')
    expect(editor.selectionStart).toBe(1)
    expect(editor.selectionEnd).toBe(1)
    await press(editor, 'Escape')
    await press(list, '7')
    expect(editorOf(root)?.value).toBe('7')
  })

  it('Space and * stay selection keys', async () => {
    const { root, list, selection } = await mountPane()
    await press(list, ' ')
    expect(selection.has(0)).toBe(true)
    const star = await press(list, '*')
    expect(star.defaultPrevented).toBe(true)
    expect(editorOf(root)).toBeNull()
  })

  it('⌘-letter, ⌥-letter, composition, a dialog and an unreadable row open nothing', async () => {
    const { root, list } = await mountPane()
    await press(list, 'a', { metaKey: true })
    await press(list, 'a', { altKey: true })
    await press(list, 'a', { isComposing: true })
    expect(editorOf(root)).toBeNull()
    const dialog = document.createElement('div')
    dialog.setAttribute('role', 'alertdialog')
    document.body.appendChild(dialog)
    try {
      await press(list, 'x')
    } finally {
      dialog.remove()
    }
    expect(editorOf(root)).toBeNull()
    const unreadable = await mountPane({ cursor: 3 })
    await press(unreadable.list, 'x')
    expect(editorOf(unreadable.root)).toBeNull()
  })

  it('read-only: typing and Delete do nothing', async () => {
    const { root, list, onClear } = await mountPane({ editable: false })
    await press(list, 'H')
    await press(list, 'Delete')
    expect(editorOf(root)).toBeNull()
    expect(onClear).not.toHaveBeenCalled()
  })

  it('Delete and Backspace ask to empty the cursor row’s Title; a row with none asks nothing', async () => {
    const { list, onClear } = await mountPane({ cursor: 1 })
    await press(list, 'Delete')
    expect(onClear).toHaveBeenLastCalledWith({ field: 'title', path: '/b/02.mp3' })
    await press(list, 'Backspace')
    expect(onClear).toHaveBeenCalledTimes(2)
    const bare = await mountPane({ tracks: [track('01', { title: null })] })
    await press(bare.list, 'Delete')
    expect(bare.onClear).not.toHaveBeenCalled()
  })
})

describe('TracksPane active cell and composition', () => {
  it('←/→ move the active cell between Disc, # and Title; typing, F2 and Delete act on it, ⇧F2 still edits #', async () => {
    const { root, list, onClear, onEdit } = await mountPane({ cursor: 1 })
    expect(root.querySelector('[role="status"]')?.textContent).toBe('Title column')
    const number = await press(list, 'ArrowLeft')
    expect(number.defaultPrevented).toBe(true)
    expect(root.querySelector('[role="status"]')?.textContent).toBe('Track number column')
    expect(rowsOf(root)[1].querySelector('[data-col="number"]')?.classList.contains('is-active-cell')).toBe(true)
    await press(list, '9')
    const box = editorOf(root)
    expect(box?.value).toBe('9')
    if (box) await press(box, 'Enter')
    expect(onEdit).toHaveBeenLastCalledWith([{ kind: 'setOne', path: '/b/02.mp3', field: 'track', values: ['9'] }])
    await press(list, 'Delete')
    expect(onClear).toHaveBeenLastCalledWith({ field: 'track', path: '/b/02.mp3' })
    await press(list, 'F2')
    expect(editorOf(root)?.value).toBe('02')
    await press(editorOf(root) as HTMLElement, 'Escape')
    await press(list, 'ArrowRight')
    await press(list, 'F2', { shiftKey: true })
    expect(editorOf(root)?.value).toBe('02')
    await press(editorOf(root) as HTMLElement, 'Escape')
    await press(list, 'ArrowRight')
    await press(list, 'F2')
    expect(editorOf(root)?.value).toBe('T02')
  })

  it('a single-file book has no # to go to: ← stops at Disc', async () => {
    const { root, list } = await mountPane({ tracks: [track('01')] })
    await press(list, 'ArrowLeft')
    await press(list, 'ArrowLeft')
    expect(root.querySelector('[role="status"]')?.textContent).toBe('Disc column')
    expect(root.querySelector('[data-col="number"]')).toBeNull()
    await press(list, 'x')
    expect(editorOf(root)?.value).toBe('x')
  })

  it('the Disc cell shows the tag; typing, Delete and a double-click act on it, and → comes back to Title', async () => {
    const { root, list, onClear, onEdit } = await mountPane({
      tracks: [track('01', { disc: 'CD1' }), track('02', { disc: 'CD2' })],
      cursor: 1,
    })
    expect(rowsOf(root).map((row) => row.querySelector('[data-col="disc"]')?.textContent)).toEqual(['CD1', 'CD2'])
    await press(list, 'ArrowLeft')
    await press(list, 'ArrowLeft')
    expect(rowsOf(root)[1].querySelector('[data-col="disc"]')?.classList.contains('is-active-cell')).toBe(true)
    await press(list, 'F2')
    expect(editorOf(root)?.value).toBe('CD2')
    await press(editorOf(root) as HTMLElement, 'Escape')
    await press(list, '2')
    const box = editorOf(root)
    expect(box?.value).toBe('2')
    if (box) await press(box, 'Enter')
    expect(onEdit).toHaveBeenLastCalledWith([{ kind: 'setOne', path: '/b/02.mp3', field: 'disc', values: ['2'] }])
    await press(list, 'Delete')
    expect(onClear).toHaveBeenLastCalledWith({ field: 'disc', path: '/b/02.mp3' })
    await press(list, 'ArrowRight')
    await press(list, 'ArrowRight')
    expect(root.querySelector('[role="status"]')?.textContent).toBe('Title column')
    rowsOf(root)[0]
      .querySelector('[data-col="disc"]')
      ?.dispatchEvent(new MouseEvent('dblclick', { bubbles: true }))
    await tick()
    expect(editorOf(root)?.value).toBe('CD1')
  })

  it('a dead key opens an empty editor and is not claimed, so the OS composes into it; closing it untouched sends nothing', async () => {
    const { root, list, onEdit } = await mountPane()
    const dead = await press(list, 'Dead')
    expect(dead.defaultPrevented).toBe(false)
    const box = editorOf(root)
    expect(box?.value).toBe('')
    expect(document.activeElement).toBe(box)
    if (box) await press(box, 'Enter')
    expect(onEdit).not.toHaveBeenCalled()
    expect(editorOf(root)).toBeNull()
  })

  it('Shift characters seed the editor, and Delete / Backspace inside an open editor stay text editing', async () => {
    const { root, list, onClear } = await mountPane()
    await press(list, 'H', { shiftKey: true })
    const box = editorOf(root)
    expect(box?.value).toBe('H')
    if (box) {
      await press(box, 'Backspace')
      await press(box, 'Delete')
      expect(editorOf(root)).toBe(box)
      await press(box, 'Escape')
    }
    expect(onClear).not.toHaveBeenCalled()
    await press(list, '?', { shiftKey: true })
    expect(editorOf(root)?.value).toBe('?')
  })
})

describe('TracksPane status line: how long', () => {
  const timed = [
    track('01', { durationMs: 61_000 }),
    track('02', { durationMs: 3_600_000 }),
    track('03', { durationMs: null }),
  ]
  const foot = (root: HTMLElement) => root.querySelector('.foot')?.textContent ?? ''

  it('totals every track, marked as a floor when a length is unknown', async () => {
    const { root } = await mountPane({ tracks: timed })
    expect(foot(root)).toContain('≥ 1:01:01 total')
    expect(foot(root)).not.toContain('selected')
  })

  it('totals the selected tracks', async () => {
    const { root, selection } = await mountPane({ tracks: timed })
    selection.toggleAt(0)
    selection.toggleAt(1)
    await tick()
    expect(foot(root)).toContain('2 selected, 1:01:01')
  })

  it('shows the playing track’s length', async () => {
    const { root } = await mountPane({ tracks: timed, playing: '/b/01.mp3' })
    expect(foot(root)).toContain('Playing track: 1:01')
  })
})
