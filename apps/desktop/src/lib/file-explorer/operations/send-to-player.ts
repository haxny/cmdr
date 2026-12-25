/**
 * `file.sendToPlayer`: the focused pane's selection (files and folders, else the cursor row) goes to the player
 * the Tags window uses. With none picked yet, the first press asks for one, so a folder never opens in Finder.
 */

import { tString } from '#lib/intl/messages.svelte.js'
import { formatInteger } from '#lib/intl/number-format.js'
import { getSetting, setSetting } from '#lib/settings/index.js'
import { getShowHiddenFiles } from '#lib/settings/reactive-settings.svelte.js'
import type { TagsSelectionSource } from '#lib/multi-rename/tag-editor/open-tags.js'
import { chooseTagPlayer, sendSelectionToPlayer as send } from '#lib/tauri-commands/index.js'
import { addToast } from '#lib/ui/toast/index.js'

export async function sendSelectionToPlayer(explorer: TagsSelectionSource | undefined): Promise<void> {
  const selection = explorer?.getFocusedPaneTagsTarget()
  if (!selection || selection.nothingSelected) return

  let player = getSetting('multiRename.tagEditor.player')
  if (player === 'default') {
    const picked = await chooseTagPlayer()
    if (!picked.ok || picked.value === null) return
    player = picked.value.bundleId
    setSetting('multiRename.tagEditor.player', player)
  }

  const outcome = await send(
    selection.listingId,
    getShowHiddenFiles(),
    selection.selectedIndices,
    selection.expectedSequence,
    player,
  )
  if (outcome.type !== 'sent') {
    addToast(tString(`commands.fileSendToPlayer.${outcome.type}`), { level: 'warn' })
    return
  }
  const text = outcome.fellBack
    ? tString('commands.fileSendToPlayer.fellBack')
    : tString('commands.fileSendToPlayer.sent', { countText: formatInteger(outcome.count) })
  addToast(text, { level: 'info' })
}
