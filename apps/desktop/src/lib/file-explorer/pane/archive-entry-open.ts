/**
 * Enter, double-click, and the context menu's Open on a file INSIDE an archive.
 *
 * The inner path doesn't exist on disk, so the backend pulls a read-only copy with the
 * "Open with" machinery and launches that, in the app an open rule pins or else the
 * system default (`src-tauri/src/commands/file_actions/platform/macos.rs`). Pulling can take seconds
 * for a big file, so the "Opening…" toast shows meanwhile. A pull that can't finish
 * (too big, encrypted, damaged) gets the same toast as "Open with" on such a file.
 *
 * Never throws: the callers are fire-and-forget key and menu handlers.
 */

import { OpenCopyRefusedFailure, openRoutedFile } from '#lib/tauri-commands/file-actions.js'
import type { OpenWithAppOutcome } from '#lib/ipc/bindings.js'
import { addToast } from '#lib/ui/toast/index.js'
import { tString } from '#lib/intl/messages.svelte.js'
import { getAppLogger } from '#lib/logging/logger.js'
import type { FileEntry } from '../types'
import { announceOpening, OPENING_TOAST_ID } from './opening/opening-toast'
import { raiseNotice } from '../open-with-copy-bridge'

const log = getAppLogger('fileExplorer')

const NOTICE_TIMEOUT_MS = 8000

/**
 * Opens an archive entry in `appChoice`'s app (an open rule) or its default app (`null`).
 * Answers the launch outcome so the caller can say a pinned app is gone, or `null` when
 * nothing launched and the toast has said why.
 */
export async function openArchiveEntryOrExplain(
  entry: FileEntry,
  appChoice: string | null,
): Promise<OpenWithAppOutcome | null> {
  const announcing = announceOpening(entry, appChoice === null)
  try {
    const outcome = await openRoutedFile(entry.path, appChoice)
    if (outcome === 'notOpened') {
      await announcing
      explainDidNotOpen(entry)
      return null
    }
    return outcome
  } catch (error) {
    await announcing
    if (error instanceof OpenCopyRefusedFailure) {
      raiseNotice(error.failure)
    } else {
      log.warn('Opening {fileName} from its archive failed: {reason}', {
        fileName: entry.name,
        reason: error,
      })
      explainDidNotOpen(entry)
    }
    return null
  }
}

function explainDidNotOpen(entry: FileEntry): void {
  addToast(tString('fileExplorer.open.didNotOpen', { fileName: entry.name }), {
    id: OPENING_TOAST_ID,
    level: 'warn',
    timeoutMs: NOTICE_TIMEOUT_MS,
  })
}
