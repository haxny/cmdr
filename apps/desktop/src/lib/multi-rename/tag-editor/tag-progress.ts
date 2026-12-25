// What the Tags window's status line says while files are read from, or written to, wherever they are.

import { formatInteger } from '#lib/intl/number-format.js'
import { tString } from '#lib/intl/messages.svelte.js'
import type { TagProgress } from '#lib/tauri-commands/index.js'

/** Below this much done, or this soon, a remaining time would be a guess. */
const SHARE_BEFORE_ETA = 0.05
const MS_BEFORE_ETA = 2000

/** The share of the run that's through, 0–1: by bytes where they're counted, else by files. */
export function progressShare(progress: TagProgress): number {
  if (progress.bytesTotal > 0) return Math.min(1, progress.bytesDone / progress.bytesTotal)
  return progress.total > 0 ? Math.min(1, progress.done / progress.total) : 0
}

/** Seconds left at the pace so far, or `null` while it's too early to say. */
export function secondsLeft(progress: TagProgress, elapsedMs: number): number | null {
  const share = progressShare(progress)
  if (share < SHARE_BEFORE_ETA || share >= 1 || elapsedMs < MS_BEFORE_ETA) return null
  return Math.ceil((elapsedMs * (1 - share)) / share / 1000)
}

export function progressText(progress: TagProgress, elapsedMs: number): string {
  const current = Math.min(progress.done + 1, progress.total)
  const parts = [
    tString(progress.phase === 'reading' ? 'multiRename.tags.progress.reading' : 'multiRename.tags.progress.writing', {
      current: formatInteger(current),
      total: formatInteger(progress.total),
    }),
    tString('multiRename.tags.progress.percent', { percent: String(Math.floor(progressShare(progress) * 100)) }),
  ]
  const left = secondsLeft(progress, elapsedMs)
  if (left !== null) {
    parts.push(
      left < 90
        ? tString('multiRename.tags.progress.secondsLeft', { seconds: formatInteger(left) })
        : tString('multiRename.tags.progress.minutesLeft', { minutes: formatInteger(Math.round(left / 60)) }),
    )
  }
  if (progress.failed > 0) {
    parts.push(tString('multiRename.tags.progress.failed', { failed: formatInteger(progress.failed) }))
  }
  if (progress.fileName !== '') parts.push(progress.fileName)
  return parts.join(' · ')
}
