/**
 * The compare view over two real tag states (only the IPC is faked): the field table loads once per view change and
 * settles (the state counts its calls in reactive fields, which must not re-run the load), and copying sends edits to
 * the other side's session.
 */
import { afterEach, describe, expect, it, vi } from 'vitest'
import { mount, tick, unmount } from 'svelte'
import CompareView from './CompareView.svelte'
import { createTagEditorState } from './tag-editor-state.svelte'
import { TAG_FIELDS } from './field-labels'

const ipc = vi.hoisted(() => ({
  view: (side: string) => ({
    editable: true,
    readOnlyReason: null,
    emptyReason: null,
    shared: [],
    tracks: [
      {
        path: `/${side}/01.mp3`,
        fileName: '01.mp3',
        track: '1',
        disc: null,
        title: side === 'a' ? 'First' : null,
        durationMs: side === 'a' ? 1000 : 9000,
        quality: { bitrateKbps: side === 'a' ? 320 : 96, sampleRateHz: 44100, channels: 2, sizeBytes: 1000 },
        changed: false,
        readError: null,
      },
    ],
    cover: { kind: 'empty' },
    extras: [],
    dirty: false,
    diacritics: [],
    badDates: 0,
    damagedCovers: 0,
    mojibake: { fields: [], count: 0, byField: [], strong: false, samples: [] },
    canUndoEdit: false,
    canRedoEdit: false,
  }),
  openTagEditor: vi.fn(),
  getTagFieldValues: vi.fn(),
  editAudioTags: vi.fn(),
}))

vi.mock('#lib/tauri-commands/index.js', async (importOriginal) => ({
  ...(await importOriginal<object>()),
  openTagEditor: ipc.openTagEditor,
  getTagFieldValues: ipc.getTagFieldValues,
  editAudioTags: ipc.editAudioTags,
  lastTagApply: vi.fn(() => Promise.resolve(null)),
}))

const rest = () => new Promise((resolve) => setTimeout(resolve, 20))
let component: ReturnType<typeof mount> | null = null

afterEach(async () => {
  if (component) await unmount(component)
  component = null
  document.body.innerHTML = ''
})

async function mountCompare() {
  ipc.openTagEditor.mockImplementation((id: string) => Promise.resolve({ ok: true, value: ipc.view(id) }))
  ipc.getTagFieldValues.mockImplementation((id: string, field: string) =>
    Promise.resolve({
      ok: true,
      value: [{ path: `/${id}/01.mp3`, values: id === 'a' && field === 'title' ? ['First'] : [] }],
    }),
  )
  ipc.editAudioTags.mockImplementation((id: string) => Promise.resolve({ ok: true, value: ipc.view(id) }))
  const a = createTagEditorState('a')
  const b = createTagEditorState('b')
  await a.open()
  await b.open()
  const onBack = vi.fn()
  component = mount(CompareView, { target: document.body, props: { a, b, onBack } })
  await rest()
  await tick()
  return { onBack }
}

const press = (init: KeyboardEventInit) =>
  window.dispatchEvent(new KeyboardEvent('keydown', { ...init, cancelable: true }))

describe('CompareView', () => {
  it('pairs the tracks, loads each field once per side, and flags the length that differs', async () => {
    ipc.getTagFieldValues.mockClear()
    await mountCompare()
    expect(ipc.getTagFieldValues).toHaveBeenCalledTimes(TAG_FIELDS.length * 2)
    expect(document.querySelector('[data-compare-row="0"]')?.classList.contains('differs')).toBe(true)
    expect(document.body.textContent).toContain('First')
  })

  it('arrows where only A has a value, copies on ⌘⏎ without removing, and Escape goes back', async () => {
    const { onBack } = await mountCompare()
    ipc.editAudioTags.mockClear()
    expect(document.querySelector('[aria-label="Copy A to B"]')).not.toBeNull()
    press({ metaKey: true, code: 'Enter', key: 'Enter' })
    await rest()
    expect(ipc.editAudioTags).toHaveBeenCalledWith('b', [
      { kind: 'setOne', path: '/b/01.mp3', field: 'title', values: ['First'] },
    ])
    press({ code: 'Escape', key: 'Escape' })
    expect(onBack).toHaveBeenCalledOnce()
  })

  it('says which folder each side is and how good its audio is', async () => {
    await mountCompare()
    const heads = [...document.querySelectorAll('.tracks thead th')].map((th) => th.textContent)
    expect(heads.join('|')).toContain('A · /a')
    expect(heads.join('|')).toContain('B · /b')
    const text = document.body.textContent
    expect(text).toContain('MP3 · 320 kbps · 44.1 kHz · stereo')
    expect(text).toContain('MP3 · 96 kbps · 44.1 kHz · stereo')
  })

  it('edits a field on the side it was typed into, and leaves the keys to the text box', async () => {
    const { onBack } = await mountCompare()
    ipc.editAudioTags.mockClear()
    const box = document.querySelector<HTMLInputElement>('input[data-compare-value="b-title"]')
    if (!box) throw new Error('no box for B’s title')
    box.value = 'Second; Third'
    box.dispatchEvent(new Event('change', { bubbles: true }))
    await rest()
    expect(ipc.editAudioTags).toHaveBeenCalledWith('b', [
      { kind: 'setOne', path: '/b/01.mp3', field: 'title', values: ['Second', 'Third'] },
    ])
    box.dispatchEvent(new KeyboardEvent('keydown', { code: 'Escape', key: 'Escape', bubbles: true, cancelable: true }))
    expect(onBack).not.toHaveBeenCalled()
  })
})
