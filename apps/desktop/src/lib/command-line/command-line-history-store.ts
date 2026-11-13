/** Wires the command line's history to the backend store (`COMMAND_LINE_HISTORY`). */

import { addCommandLineHistory, getCommandLineHistory } from '#lib/tauri-commands/index.js'
import { getAppLogger } from '#lib/logging/logger.js'
import { createCommandLineHistory, type CommandLineHistory } from './command-line-history'

const log = getAppLogger('command-line')

export function createPersistedCommandLineHistory(): CommandLineHistory {
  return createCommandLineHistory(
    async () => (await getCommandLineHistory()).map((entry) => entry.text),
    async (text) => {
      const result = await addCommandLineHistory({ id: crypto.randomUUID(), timestamp: Date.now(), text })
      if (result.status === 'error')
        log.warn("Couldn't save the command line history: {error}", { error: result.error })
    },
    (error) => {
      log.warn("Couldn't save the command line history: {error}", { error })
    },
  )
}
