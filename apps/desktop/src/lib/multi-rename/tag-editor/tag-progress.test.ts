import { describe, expect, it } from 'vitest'
import { progressShare, progressText, secondsLeft } from './tag-progress'
import type { TagProgress } from '#lib/tauri-commands/index.js'

const report = (over: Partial<TagProgress> = {}): TagProgress => ({
  sessionId: 's',
  phase: 'writing',
  done: 2,
  total: 8,
  fileName: '03.mp3',
  bytesDone: 50,
  bytesTotal: 200,
  failed: 0,
  finished: false,
  ...over,
})

describe('tag progress', () => {
  it('measures by bytes where they are counted, else by files', () => {
    expect(progressShare(report())).toBe(0.25)
    expect(progressShare(report({ bytesTotal: 0 }))).toBe(0.25)
    expect(progressShare(report({ bytesTotal: 0, total: 0 }))).toBe(0)
  })

  it('says how long is left only once there is a pace to go by', () => {
    expect(secondsLeft(report(), 1000)).toBeNull()
    expect(secondsLeft(report({ bytesDone: 1 }), 10_000)).toBeNull()
    expect(secondsLeft(report(), 10_000)).toBe(30)
  })

  it('names the file, the count, the share, and what did not work out', () => {
    const text = progressText(report({ failed: 1 }), 10_000)
    expect(text).toContain('3')
    expect(text).toContain('25')
    expect(text).toContain('30')
    expect(text).toContain('1')
    expect(text).toContain('03.mp3')
  })
})
