/**
 * File association bridge.
 *
 * The file context menu's "Open with → Always open .{ext} files with" submenu is native, and
 * Rust handles the click end to end (`menu/open_with.rs`): it opens the files in the picked
 * app now and emits `file-association-picked`. Only the frontend can write the settings store,
 * so this stores the rule in `behavior.fileAssociations` (the picked app's `.app` path), or
 * drops it for "Use the macOS default". Mounted from `routes/(main)/window-services.ts` beside
 * the other event bridges.
 */

import { type UnlistenFn } from '@tauri-apps/api/event'
import { setSetting } from '#lib/settings/index.js'
import { getAppLogger } from '#lib/logging/logger.js'
import { onFileAssociationPicked } from '#lib/tauri-commands/index.js'
import type { FileAssociationPicked } from '#lib/ipc/bindings.js'
import { normalizeExtension, withRule } from './pane/open-rules'
import { openRulesNow } from './pane/open-rules-setting'

const log = getAppLogger('fileExplorer')

/** Mounts the listener. Returns its unsubscribe. */
export async function startFileAssociationBridge(): Promise<UnlistenFn> {
  const unlisten = await onFileAssociationPicked(storePick)
  log.debug('File association bridge mounted')
  return unlisten
}

function storePick({ extension, appChoice }: FileAssociationPicked): void {
  const key = normalizeExtension(extension)
  if (key === null) {
    log.warn('Ignoring an open rule for an unusable extension {extension}', { extension })
    return
  }
  const rules = openRulesNow()
  if (appChoice === null && !Object.hasOwn(rules, key)) return
  log.info('Open rule for .{key}: {appChoice}', { key, appChoice: appChoice ?? 'the macOS default' })
  setSetting('behavior.fileAssociations', withRule(rules, key, appChoice))
}
