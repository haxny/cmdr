/**
 * A list or a write the backend refuses is worded once, by the Apply panel next to its buttons, never a second time
 * at the top of the window ("Couldn't apply that change." was wrong for a write and stayed until a later success).
 * The real state over mocked IPC, so the shared `error` is the one the window reads.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { TagEditorView } from '#lib/tauri-commands/index.js'

const ipc = vi.hoisted(() => ({
  openTagEditor: vi.fn(),
  getTagChanges: vi.fn(),
  applyTags: vi.fn(),
  lastTagApply: vi.fn(),
  getCoverImage: vi.fn(),
  listTagCovers: vi.fn(() => Promise.resolve({ ok: true, value: [] })),
  closeTagEditor: vi.fn(),
}))
vi.mock('#lib/tauri-commands/index.js', async (original) => ({ ...(await original<object>()), ...ipc }))
vi.mock('#lib/settings/reactive-settings.svelte.js', () => ({
  getFileSizeFormat: () => 'binary',
  getRowHeight: () => 20,
  getStripedRows: () => true,
}))

import TagsContent from './TagsContent.svelte'
import { createTagEditorState } from './tag-editor-state.svelte'
import { mountInto } from './tag-cell.test-helper'
import { press, settle } from './apply-panel.test-helper'

const VIEW: TagEditorView = {
  editable: true,
  readOnlyReason: null,
  shared: [],
  tracks: [
    {
      path: '/b/01.mp3',
      fileName: '01.mp3',
      track: '1',
      disc: null,
      title: 'Prvni',
      durationMs: 1000,
      changed: true,
      readError: null,
    },
  ],
  cover: { kind: 'empty' },
  extras: [],
  dirty: true,
  diacritics: [],
  badDates: 0,
  damagedCovers: 0,
  mojibake: { fields: [], count: 0, byField: [], strong: false, samples: [] },
  emptyReason: null,
  canUndoEdit: false,
  canRedoEdit: false,
  scopeCount: null,
  viewSeq: 0,
  drafts: 0,
  sort: null,
}

const EDIT_FAILED = 'Couldn’t apply that change.'

let cleanup: (() => void) | undefined
beforeEach(() => {
  vi.resetAllMocks()
  ipc.openTagEditor.mockResolvedValue({ ok: true, value: VIEW })
  ipc.getCoverImage.mockResolvedValue({ ok: true, value: null })
  ipc.listTagCovers.mockResolvedValue({ ok: true, value: [] })
  ipc.closeTagEditor.mockResolvedValue(undefined)
  ipc.lastTagApply.mockResolvedValue({ ok: true, value: null })
  ipc.getTagChanges.mockResolvedValue({
    ok: true,
    value: [
      {
        path: '/b/01.mp3',
        fileName: '01.mp3',
        fields: ['album'],
        cover: false,
        extras: false,
        removes: [],
        removesUnknown: false,
      },
    ],
  })
})
afterEach(() => {
  cleanup?.()
  cleanup = undefined
})

async function mountTab(): Promise<HTMLElement> {
  const mounted = await mountInto(TagsContent, { state: createTagEditorState('S') })
  cleanup = mounted.cleanup
  await settle()
  return mounted.root
}

/** The bar's key labelled `label`, Shift held for the Shift row. */
async function barKey(label: string, shifted = false): Promise<void> {
  if (shifted) document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Shift' }))
  await settle()
  const button = [...document.querySelectorAll<HTMLButtonElement>('[role="toolbar"] button')].find(
    (b) => b.querySelector('span')?.textContent === label,
  )
  if (shifted) document.dispatchEvent(new KeyboardEvent('keyup', { key: 'Shift' }))
  if (!button) throw new Error(`no ${label} key`)
  button.click()
  await settle()
}

/** The bar's Review (⇧⌘S): opens the Write dialog, which lists the changes at once. */
async function writeKey(_root: HTMLElement): Promise<void> {
  await barKey('Review', true)
}

const timesShown = (_root: HTMLElement, text: string): number => document.body.textContent.split(text).length - 1

describe('TagsContent words a refused list or write once', () => {
  it.each([
    [{ kind: 'notOpen' }, 'The tags aren’t open any more. Close Multi-Rename and open it again.'],
    [{ kind: 'noSession' }, 'The tags aren’t open any more. Close Multi-Rename and open it again.'],
    [{ kind: 'readOnly' }, 'Tags can’t be written for these files here.'],
    [{ kind: 'noAppDataDir' }, 'Couldn’t use the store that keeps the old tags for Undo.'],
    [{ kind: 'taskFailed' }, 'The write stopped before it finished, so some files may not have their new tags.'],
  ] as const)('a write refused with %j shows its reason once', async (error, reason) => {
    ipc.applyTags.mockResolvedValue({ ok: false, error })
    const root = await mountTab()

    await writeKey(root)
    await press(document.body, 'Write tags')

    expect(timesShown(root, reason)).toBe(1)
    expect(root.textContent).not.toContain(EDIT_FAILED)
  })

  it('a change list that could not be made shows its reason once', async () => {
    ipc.getTagChanges.mockResolvedValue({ ok: false, error: { kind: 'taskFailed' } })
    const root = await mountTab()

    await writeKey(root)

    expect(timesShown(root, 'Cmdr couldn’t check what will change. Try again in a moment.')).toBe(1)
    expect(root.textContent).not.toContain(EDIT_FAILED)
  })
})

describe('TagsContent words a refused write at once (⌘⏎) once, in the status line', () => {
  it.each([
    [{ kind: 'readOnly' }, 'Tags can’t be written for these files here.'],
    [{ kind: 'taskFailed' }, 'The write stopped before it finished, so some files may not have their new tags.'],
  ] as const)('a write refused with %j says why once', async (error, reason) => {
    ipc.applyTags.mockResolvedValue({ ok: false, error })
    const root = await mountTab()

    await barKey('Write')

    expect(document.querySelector('[role="dialog"]')).toBeNull()
    expect(timesShown(root, reason)).toBe(1)
    expect(root.querySelector('.status')?.textContent).toContain(reason)
    expect(root.textContent).not.toContain(EDIT_FAILED)
  })

  it('a change list that could not be made says nothing was written', async () => {
    ipc.getTagChanges.mockResolvedValue({ ok: false, error: { kind: 'taskFailed' } })
    const root = await mountTab()

    await barKey('Write')

    expect(ipc.applyTags).not.toHaveBeenCalled()
    expect(root.querySelector('.status')?.textContent).toContain('Cmdr couldn’t check what will change.')
  })
})
