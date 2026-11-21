/** What a write did, merged across "Write anyway", and the request that re-sends only the would-drop files. */
import { describe, expect, it } from 'vitest'
import type { FailedRow, TagError } from '#lib/ipc/bindings.js'
import type { TagApplyReport } from '#lib/tauri-commands/index.js'
import {
  countsOf,
  failureKey,
  failureParams,
  fileNameOf,
  groupFailures,
  outcomeOf,
  repairablePaths,
  reviewFirstPart,
  writeAnywayRequest,
} from './apply-outcome'

function report(over: Partial<TagApplyReport> = {}): TagApplyReport {
  return {
    applyId: 'A1',
    written: [],
    wouldDrop: [],
    wouldRemove: [],
    failed: [],
    changedOnDisk: [],
    undoUnavailable: false,
    sideFilesWritten: [],
    sideFilesHeld: [],
    sideFilesFailed: [],
    repairedCovers: [],
    ...over,
  }
}

describe('apply-outcome', () => {
  it('counts the written files whose cover marker the write repaired, each once across the presses', () => {
    const outcome = outcomeOf([
      report({ written: ['/a', '/b'], repairedCovers: ['/a'] }),
      report({ written: ['/b', '/c'], repairedCovers: ['/b', '/c'] }),
    ])
    expect(outcome.written).toBe(3)
    expect(outcome.repairedCovers).toBe(3)
  })

  it('a repaired file that a later press left unwritten is no longer counted', () => {
    const outcome = outcomeOf([
      report({ written: ['/a'], repairedCovers: ['/a'] }),
      report({ failed: [{ path: '/a', error: { type: 'notSupported' } }] }),
    ])
    expect(outcome.repairedCovers).toBe(0)
  })

  it('Write anyway allows frame loss for the would-drop paths only and skips every other path', () => {
    const request = writeAnywayRequest(
      'music',
      [{ path: '/b/2.mp3', items: ['TSOP'] }],
      ['/b/1.mp3', '/b/2.mp3', '/b/3.mp3', '/b/1.mp3'],
    )
    expect(request).toEqual({ kind: 'music', allowFrameLoss: true, skip: ['/b/1.mp3', '/b/3.mp3'], allowRemovals: [] })
  })

  it('one report is its own outcome', () => {
    const outcome = outcomeOf([
      report({
        written: ['/a', '/b'],
        failed: [{ path: '/c', error: { type: 'notSupported' } }],
        changedOnDisk: ['/d'],
        undoUnavailable: true,
      }),
    ])
    expect(outcome).toEqual({
      written: 2,
      repairedCovers: 0,
      failed: [{ path: '/c', error: { type: 'notSupported' } }],
      changedOnDisk: ['/d'],
      skipped: [],
      undoUnavailable: true,
      sideFilesWritten: [],
      sideFilesNotWritten: [],
    })
  })

  it('Write anyway adds its own report; skipped would-drop files are listed as skipped', () => {
    const first = report({ written: ['/a'], wouldDrop: [{ path: '/b', items: ['TSOP'] }], changedOnDisk: ['/d'] })
    const second = report({ written: ['/b'], undoUnavailable: true })
    expect(outcomeOf([first, second])).toEqual({
      written: 2,
      repairedCovers: 0,
      failed: [],
      changedOnDisk: ['/d'],
      skipped: [],
      undoUnavailable: true,
      sideFilesWritten: [],
      sideFilesNotWritten: [],
    })
    expect(outcomeOf([first]).skipped).toEqual([{ path: '/b', items: ['TSOP'] }])
  })

  it('a file listed again after an edit counts once, by its latest status', () => {
    const first = report({ written: ['/a'], wouldDrop: [{ path: '/b', items: ['TSOP'] }], changedOnDisk: ['/c'] })
    const relisted = report({ written: ['/c'], failed: [{ path: '/b', error: { type: 'notSupported' } }] })
    expect(outcomeOf([first, relisted])).toEqual({
      written: 2,
      repairedCovers: 0,
      failed: [{ path: '/b', error: { type: 'notSupported' } }],
      changedOnDisk: [],
      skipped: [],
      undoUnavailable: false,
      sideFilesWritten: [],
      sideFilesNotWritten: [],
    })
  })

  it('side files written count with the tracks, and one held back or not written is listed by its latest status', () => {
    const first = report({
      written: ['/b/01.mp3'],
      sideFilesWritten: ['/b/desc.txt'],
      sideFilesHeld: ['/b/reader.txt'],
    })
    const relisted = report({ written: [], sideFilesWritten: ['/b/reader.txt'] })
    expect(outcomeOf([first]).sideFilesNotWritten).toEqual(['/b/reader.txt'])
    const outcome = outcomeOf([first, relisted])
    expect(outcome.sideFilesWritten).toEqual(['/b/desc.txt', '/b/reader.txt'])
    expect(outcome.sideFilesNotWritten).toEqual([])
    expect(countsOf(outcome)).toEqual({ written: 3, notWritten: 0 })
    expect(countsOf(outcomeOf([report({ sideFilesFailed: ['/b/desc.txt'] })]))).toEqual({ written: 0, notWritten: 1 })
  })

  it('⌘⏎’s list-first words name a removal first, else the side files', () => {
    expect(reviewFirstPart({ removing: 2, replacing: 1 }, 'Audiobook')).toEqual({
      key: 'multiRename.tags.write.reviewRemovals',
      params: { count: 2, countText: '2', kind: 'Audiobook' },
    })
    expect(reviewFirstPart({ removing: 0, replacing: 1 }, 'Audiobook')).toEqual({
      key: 'multiRename.tags.write.reviewSideFiles',
      params: { count: 1, countText: '1' },
    })
  })

  it.each<[TagError, string]>([
    [{ type: 'notSupported' }, 'multiRename.tags.write.error.notSupported'],
    [{ type: 'io', data: ['PermissionDenied', 'denied'] }, 'multiRename.tags.write.error.ioDetail'],
    [{ type: 'io', data: ['PermissionDenied', ''] }, 'multiRename.tags.write.error.io'],
    [{ type: 'parse', data: 'x' }, 'multiRename.tags.write.error.parseDetail'],
    [{ type: 'parse', data: '' }, 'multiRename.tags.write.error.parse'],
    [{ type: 'write', data: 'x' }, 'multiRename.tags.write.error.writeDetail'],
    [{ type: 'unsupportedCoverType', data: { mime: 'image/webp' } }, 'multiRename.tags.write.error.coverFormat'],
    [{ type: 'badDate', data: '2010-20-09' }, 'multiRename.tags.write.error.badDate'],
    [{ type: 'wouldDrop', data: ['TSOP'] }, 'multiRename.tags.write.error.wouldDrop'],
    [{ type: 'unwritableExtra', data: 'K' }, 'multiRename.tags.write.error.unwritableExtra'],
    [
      { type: 'damagedCoverMarker', data: { pictures: 1, repairable: true } },
      'multiRename.tags.write.error.damagedCover',
    ],
    [
      { type: 'damagedCoverMarker', data: { pictures: 1, repairable: false } },
      'multiRename.tags.write.error.damagedCoverUnclear',
    ],
  ])('a failed file (%j) is worded by its kind', (error, key) => {
    expect(failureKey(error)).toBe(key)
  })

  it('an unknown failure shows the library message as it is', () => {
    expect(failureParams({ type: 'parse', data: 'unknown type set in data atom' })).toEqual({
      detail: 'unknown type set in data atom',
    })
    expect(failureParams({ type: 'io', data: ['NotFound', 'No such file'] })).toEqual({ detail: 'No such file' })
    expect(failureParams({ type: 'wouldDrop', data: ['TSOP'] })).toEqual({})
  })

  it('files failing for the same reason are grouped, in the order the reasons first appeared', () => {
    const damaged: TagError = { type: 'damagedCoverMarker', data: { pictures: 1, repairable: true } }
    const rows: FailedRow[] = [
      { path: '/b/1.m4a', error: damaged },
      { path: '/b/2.mp3', error: { type: 'parse', data: 'bad frame' } },
      { path: '/b/3.m4a', error: damaged },
    ]

    const groups = groupFailures(rows)

    expect(groups.map((group) => [group.key, group.rows.map((row) => row.path)])).toEqual([
      ['multiRename.tags.write.error.damagedCover', ['/b/1.m4a', '/b/3.m4a']],
      ['multiRename.tags.write.error.parseDetail', ['/b/2.mp3']],
    ])
  })

  it('only a repairable damaged marker is offered the repair', () => {
    const rows: FailedRow[] = [
      { path: '/a', error: { type: 'damagedCoverMarker', data: { pictures: 1, repairable: true } } },
      { path: '/b', error: { type: 'damagedCoverMarker', data: { pictures: 1, repairable: false } } },
      { path: '/c', error: { type: 'parse', data: 'x' } },
    ]
    expect(repairablePaths(rows)).toEqual(['/a'])
  })

  it('a path shows as its file name', () => {
    expect(fileNameOf('/Books/Kniha/01 Prvni.mp3')).toBe('01 Prvni.mp3')
    expect(fileNameOf('plain.mp3')).toBe('plain.mp3')
  })
})
