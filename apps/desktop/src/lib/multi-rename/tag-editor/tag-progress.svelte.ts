// The running read or write of one Tags session, as a status-line text.

import { onTagProgress, type TagProgress } from '#lib/tauri-commands/index.js'
import { progressText } from './tag-progress'

export function createTagProgress(sessionId: string): { readonly text: string | null; listen(): () => void } {
  let text = $state<string | null>(null)
  let startedAt = 0
  let phase: TagProgress['phase'] | null = null

  function take(progress: TagProgress): void {
    if (progress.sessionId !== sessionId) return
    if (progress.finished) {
      text = null
      phase = null
      return
    }
    if (phase !== progress.phase) {
      phase = progress.phase
      startedAt = Date.now()
    }
    text = progressText(progress, Date.now() - startedAt)
  }

  return {
    get text() {
      return text
    },
    /** Starts listening; call the answer to stop. Without a backend there's no progress to show. */
    listen() {
      let stopped = false
      let unlisten: (() => void) | null = null
      void (async () => {
        try {
          const stop = await onTagProgress(take)
          if (stopped) stop()
          else unlisten = stop
        } catch {
          // No event bridge (a test, a preview): the line stays empty.
        }
      })()
      return () => {
        stopped = true
        unlisten?.()
      }
    },
  }
}
