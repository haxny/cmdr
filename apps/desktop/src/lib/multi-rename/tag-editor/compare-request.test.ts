import { beforeEach, describe, expect, it, vi } from 'vitest'
import { answerCompareRequest } from './compare-request'
import type { TagsSelection } from './open-tags'

const ipc = vi.hoisted(() => ({
  emitTo: vi.fn(),
  openTagsSession: vi.fn(),
  holdTagsSession: vi.fn(),
  releaseTagsSession: vi.fn(),
  closeMultiRename: vi.fn(),
}))

vi.mock('@tauri-apps/api/event', () => ({ emitTo: ipc.emitTo, listen: vi.fn() }))
vi.mock('#lib/settings/reactive-settings.svelte.js', () => ({ getShowHiddenFiles: () => false }))
vi.mock('#lib/tauri-commands/index.js', () => ipc)

const target = (listingId: string): TagsSelection => ({
  listingId,
  selectedIndices: null,
  expectedSequence: 1,
  nothingSelected: false,
})

describe('answerCompareRequest', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    ipc.openTagsSession.mockImplementation((listingId: string) =>
      Promise.resolve({ ok: true, value: { sessionId: `s-${listingId}` } }),
    )
  })

  it('passes over a pane whose files a window already shows, and gives that session back', async () => {
    ipc.holdTagsSession.mockImplementation((id: string) =>
      Promise.resolve({ ok: true, value: { tracks: 2, alreadyOpen: id === 's-mine' ? 'w' : null } }),
    )
    await answerCompareRequest({ from: 'tags-1' }, [target('mine'), target('theirs')])
    expect(ipc.releaseTagsSession).toHaveBeenCalledWith('s-mine')
    expect(ipc.emitTo).toHaveBeenCalledWith('tags-1', 'tags-compare-reply', { ok: true, sessionId: 's-theirs' })
  })

  it('says there is nothing to compare with when no pane has tracks', async () => {
    ipc.holdTagsSession.mockResolvedValue({ ok: true, value: { tracks: 0, alreadyOpen: null } })
    await answerCompareRequest({ from: 'tags-1' }, [target('empty')])
    expect(ipc.emitTo).toHaveBeenCalledWith('tags-1', 'tags-compare-reply', { ok: false, reason: 'noFiles' })
  })
})
