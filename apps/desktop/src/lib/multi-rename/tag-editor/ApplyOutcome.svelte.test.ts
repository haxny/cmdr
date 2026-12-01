/** A write's outcome: the no-undo note says whether Undo still reaches the other files. */
import { afterEach, describe, expect, it, vi } from 'vitest'
import ApplyOutcome from './ApplyOutcome.svelte'
import type { FailedRow } from '#lib/ipc/bindings.js'
import type { ApplyOutcome as Outcome } from './apply-outcome'
import { mountInto } from './tag-cell.test-helper'

let cleanup: (() => void) | undefined
afterEach(() => {
  cleanup?.()
  cleanup = undefined
})

const NO_UNDO: Outcome = {
  written: 2,
  repairedCovers: 0,
  failed: [],
  changedOnDisk: [],
  skipped: [],
  undoUnavailable: true,
  sideFilesWritten: [],
  sideFilesNotWritten: [],
}

async function textOf(someUndoable: boolean): Promise<string> {
  const mounted = await mountInto(ApplyOutcome, { outcome: NO_UNDO, someUndoable, onReload: vi.fn() })
  cleanup = mounted.cleanup
  return mounted.root.textContent
}

describe('ApplyOutcome', () => {
  it('a write that kept no old tags at all says it can’t be undone', async () => {
    expect(await textOf(false)).toContain('This write can’t be undone')
  })

  it('a write whose "Write anyway" part kept its old tags says Undo restores the others', async () => {
    const text = await textOf(true)
    expect(text).toContain('Some of these files can’t be undone')
    expect(text).not.toContain('This write can’t be undone')
  })

  it('says how many written files had a damaged cover marker the write repaired', async () => {
    const mounted = await mountInto(ApplyOutcome, {
      outcome: { ...NO_UNDO, undoUnavailable: false, written: 26, repairedCovers: 26 },
      someUndoable: true,
      onReload: vi.fn(),
    })
    cleanup = mounted.cleanup
    expect(mounted.root.textContent).toContain('26 of the written files had a damaged cover marker, repaired.')
  })

  it('says nothing about covers when none was repaired', async () => {
    expect(await textOf(true)).not.toContain('cover marker')
  })

  const DAMAGED: FailedRow['error'] = { type: 'damagedCoverMarker', data: { pictures: 1, repairable: true } }
  const failedOutcome = (failed: FailedRow[]): Outcome => ({ ...NO_UNDO, written: 0, undoUnavailable: false, failed })

  it('files not written for one reason are one line with a count and the plain reason', async () => {
    const failed = Array.from({ length: 12 }, (_, i) => ({ path: `/b/${String(i)}.m4a`, error: DAMAGED }))
    const mounted = await mountInto(ApplyOutcome, {
      outcome: failedOutcome(failed),
      someUndoable: false,
      onReload: vi.fn(),
    })
    cleanup = mounted.cleanup
    const rows = [...mounted.root.querySelectorAll('li')].map((li) => li.textContent)
    expect(rows).toEqual(['12 files: the cover picture in the file has a damaged type marker'])
  })

  it('a lone failure names its file, and an unknown one shows the raw message', async () => {
    const failed: FailedRow[] = [{ path: '/b/x.mp3', error: { type: 'parse', data: 'bad frame header' } }]
    const mounted = await mountInto(ApplyOutcome, {
      outcome: failedOutcome(failed),
      someUndoable: false,
      onReload: vi.fn(),
    })
    cleanup = mounted.cleanup
    expect(mounted.root.querySelector('li')?.textContent).toContain('x.mp3')
    expect(mounted.root.querySelector('li')?.textContent).toContain('bad frame header')
  })

  it('offers "Repair cover marker" for repairable files and hands over exactly those paths', async () => {
    const onRepair = vi.fn()
    const failed: FailedRow[] = [
      { path: '/b/1.m4a', error: DAMAGED },
      { path: '/b/2.mp3', error: { type: 'parse', data: 'x' } },
    ]
    const mounted = await mountInto(ApplyOutcome, {
      outcome: failedOutcome(failed),
      someUndoable: false,
      onReload: vi.fn(),
      onRepair,
    })
    cleanup = mounted.cleanup
    const button = [...mounted.root.querySelectorAll('button')].find((b) =>
      b.textContent.includes('Repair cover marker'),
    )
    button?.click()
    expect(onRepair).toHaveBeenCalledWith(['/b/1.m4a'])
  })

  it('has no repair button when no failure can be repaired', async () => {
    const failed: FailedRow[] = [{ path: '/b/2.mp3', error: { type: 'parse', data: 'x' } }]
    const mounted = await mountInto(ApplyOutcome, {
      outcome: failedOutcome(failed),
      someUndoable: false,
      onReload: vi.fn(),
      onRepair: vi.fn(),
    })
    cleanup = mounted.cleanup
    expect(mounted.root.textContent).not.toContain('Repair cover marker')
  })

  it('when every file changed on disk it says nothing was written, lists them and offers to read them again', async () => {
    const changedOnDisk = ['/b/1.mp3', '/b/2.mp3']
    const onReload = vi.fn()
    const mounted = await mountInto(ApplyOutcome, {
      outcome: { ...NO_UNDO, written: 0, undoUnavailable: false, changedOnDisk },
      someUndoable: false,
      onReload,
    })
    cleanup = mounted.cleanup
    expect(mounted.root.querySelector('[role="alert"]')?.textContent).toContain('No file was written')
    expect([...mounted.root.querySelectorAll('li')].map((li) => li.textContent)).toEqual(['1.mp3', '2.mp3'])
    mounted.root.querySelector('button')?.click()
    expect(onReload).toHaveBeenCalledOnce()
  })
})
