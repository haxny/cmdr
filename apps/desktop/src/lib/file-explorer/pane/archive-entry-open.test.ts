/**
 * Tests for `archive-entry-open.ts`: Enter on a file inside an archive hands it to the backend's
 * copy-out open, shows "Opening…" meanwhile, and words a refused copy with the shared notice.
 */
import { describe, it, expect, vi, beforeEach, type Mock } from 'vitest'
import type { FileEntry } from '../types'

const { ipc, toast, announce, notice } = vi.hoisted<{
  ipc: { openRoutedFile: Mock }
  toast: { addToast: Mock }
  announce: { announceOpening: Mock }
  notice: { raiseNotice: Mock }
}>(() => ({
  ipc: { openRoutedFile: vi.fn() },
  toast: { addToast: vi.fn() },
  announce: { announceOpening: vi.fn() },
  notice: { raiseNotice: vi.fn() },
}))

vi.mock('#lib/tauri-commands/file-actions.js', () => {
  class OpenCopyRefusedFailure extends Error {
    readonly failure: unknown
    constructor(failure: unknown) {
      super('refused')
      this.failure = failure
    }
  }
  return { openRoutedFile: ipc.openRoutedFile, OpenCopyRefusedFailure }
})
vi.mock('#lib/ui/toast/index.js', () => ({ addToast: toast.addToast }))
vi.mock('#lib/intl/messages.svelte.js', () => ({ tString: (key: string) => key }))
vi.mock('./opening/opening-toast', () => ({ announceOpening: announce.announceOpening, OPENING_TOAST_ID: 'opening-file' }))
vi.mock('../open-with-copy-bridge', () => ({ raiseNotice: notice.raiseNotice }))

import { OpenCopyRefusedFailure } from '#lib/tauri-commands/file-actions.js'
import { openArchiveEntryOrExplain } from './archive-entry-open'

const entry = {
  name: '1. Track.mp3',
  path: '/Downloads/foo.rar/Folder/1. Track.mp3',
  isDirectory: false,
} as FileEntry

describe('openArchiveEntryOrExplain', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    announce.announceOpening.mockResolvedValue(undefined)
  })

  it('asks the backend to open the entry in the default app and shows the Opening toast', async () => {
    ipc.openRoutedFile.mockResolvedValue('opened')
    expect(await openArchiveEntryOrExplain(entry, null)).toBe('opened')
    expect(ipc.openRoutedFile).toHaveBeenCalledWith(entry.path, null)
    expect(announce.announceOpening).toHaveBeenCalledWith(entry, true)
    expect(toast.addToast).not.toHaveBeenCalled()
  })

  it('passes the rule app through and does not name the default app in the toast', async () => {
    ipc.openRoutedFile.mockResolvedValue('opened')
    await openArchiveEntryOrExplain(entry, 'com.player')
    expect(ipc.openRoutedFile).toHaveBeenCalledWith(entry.path, 'com.player')
    expect(announce.announceOpening).toHaveBeenCalledWith(entry, false)
  })

  it('shows the copy-refused notice, not a silent no-op, when the copy could not be made', async () => {
    const failure = { fileName: 'x', appName: 'y', reason: { kind: 'needsPassword' }, source: 'archive' }
    ipc.openRoutedFile.mockRejectedValue(new OpenCopyRefusedFailure(failure as never))
    expect(await openArchiveEntryOrExplain(entry, null)).toBeNull()
    expect(notice.raiseNotice).toHaveBeenCalledWith(failure)
  })

  it('warns when the launch was refused', async () => {
    ipc.openRoutedFile.mockResolvedValue('notOpened')
    expect(await openArchiveEntryOrExplain(entry, null)).toBeNull()
    expect(toast.addToast).toHaveBeenCalledWith(
      'fileExplorer.open.didNotOpen',
      expect.objectContaining({ level: 'warn' }),
    )
  })

  it('hands back a missing pinned app so the caller can say so', async () => {
    const outcome = { appMissingOpenedDefault: { appLabel: 'Gone' } }
    ipc.openRoutedFile.mockResolvedValue(outcome)
    expect(await openArchiveEntryOrExplain(entry, 'com.gone')).toBe(outcome)
  })
})
