/**
 * The Tags window's way back to Multi-Rename: a fresh sheet session over its files (so the sheet reads the tags as
 * written), handed to the main window before this one closes. The sheet restores the settings it last closed with.
 */
import { emitTo } from '@tauri-apps/api/event'
import { getAppLogger } from '#lib/logging/logger.js'
import { reopenForRename } from '#lib/tauri-commands/index.js'

const log = getAppLogger('multiRename')

export const OPEN_MULTI_RENAME_EVENT = 'tags-open-multi-rename'

export async function handToRename(sessionId: string): Promise<boolean> {
  try {
    const opened = await reopenForRename(sessionId)
    if (!opened.ok) {
      log.warn("couldn't hand the files to Multi-Rename: {reason}", { reason: opened.error.type })
      return false
    }
    await emitTo('main', OPEN_MULTI_RENAME_EVENT, opened.value)
    return true
  } catch (e) {
    log.warn("couldn't hand the files to Multi-Rename: {error}", { error: e })
    return false
  }
}
