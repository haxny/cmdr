/** The status line after a write at once: files left unwritten because they changed on disk are named outright. */
import { describe, expect, it, vi } from 'vitest'
import type { TagEditorState, WriteNowResult } from './tag-editor-state.svelte'
import { createWriteNowStatus } from './write-now-status.svelte'

async function summaryAfter(res: WriteNowResult) {
  const tags = { view: null, writing: false, writeNow: vi.fn().mockResolvedValue(res) } as unknown as TagEditorState
  const status = createWriteNowStatus({
    tags,
    stopPlayer: vi.fn(),
    openReview: vi.fn(),
    say: vi.fn(),
    editsSent: () => Promise.resolve(true),
  })
  await status.writeAtOnce()
  const summary = status.shownSummary
  status.destroy()
  return summary
}

describe('write at once, files changed on disk', () => {
  it('names the count and says nothing was written, as an alert', async () => {
    const summary = await summaryAfter({ kind: 'done', written: 0, failed: 0, changedOnDisk: 34, failures: [] })
    expect(summary?.role).toBe('alert')
    expect(summary?.parts.map((part) => part.key)).toContain('multiRename.tags.write.changedOnDiskSummary')
    const part = summary?.parts.find((p) => p.key === 'multiRename.tags.write.changedOnDiskSummary')
    expect(part?.params?.count).toBe(34)
  })

  it('adds no such line when no file changed on disk', async () => {
    const summary = await summaryAfter({ kind: 'done', written: 3, failed: 0, changedOnDisk: 0, failures: [] })
    expect(summary?.role).toBe('status')
    expect(summary?.parts.map((part) => part.key)).not.toContain('multiRename.tags.write.changedOnDiskSummary')
  })
})
