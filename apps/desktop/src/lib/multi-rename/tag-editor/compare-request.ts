/**
 * The two halves of "compare with the other pane". A Tags window asks the main window for a second session
 * (`askForCompareSide`); the main window opens one over the other pane's selection, or all its files when nothing is
 * selected, holds it for the asker, and answers (`answerCompareRequest`). The asker then owns it and gives it back.
 */
import { emitTo, listen } from '@tauri-apps/api/event'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { getShowHiddenFiles } from '#lib/settings/reactive-settings.svelte.js'
import { getAppLogger } from '#lib/logging/logger.js'
import { closeMultiRename, holdTagsSession, openTagsSession, releaseTagsSession } from '#lib/tauri-commands/index.js'
import type { TagsSelection } from './open-tags'

const log = getAppLogger('tagEditor')

export const COMPARE_REQUEST_EVENT = 'tags-compare-request'
const COMPARE_REPLY_EVENT = 'tags-compare-reply'

/** How long the Tags window waits: opening a folder on a share is slow. */
const REPLY_TIMEOUT_MS = 60_000

export interface CompareRequest {
  from: string
}

export type CompareReply =
  | { ok: true; sessionId: string; pane?: 'left' | 'right' }
  | { ok: false; reason: 'noFiles' | 'failed' }

export async function askForCompareSide(): Promise<CompareReply> {
  const from = getCurrentWindow().label
  let settle: (reply: CompareReply) => void = () => {}
  const reply = new Promise<CompareReply>((resolve) => {
    settle = resolve
  })
  const unlisten = await listen<CompareReply>(COMPARE_REPLY_EVENT, (event) => {
    settle(event.payload)
  })
  const timer = setTimeout(() => {
    settle({ ok: false, reason: 'failed' })
  }, REPLY_TIMEOUT_MS)
  try {
    await emitTo('main', COMPARE_REQUEST_EVENT, { from } satisfies CompareRequest)
    return await reply
  } finally {
    clearTimeout(timer)
    unlisten()
  }
}

export async function giveBackCompareSide(sessionId: string): Promise<void> {
  await releaseTagsSession(sessionId)
  await closeMultiRename(sessionId)
}

/** Opens and holds a session over one pane, or `null` when it has no track of its own to offer. */
async function openSide(target: TagsSelection): Promise<CompareReply | null> {
  const opened = await openTagsSession(
    target.listingId,
    getShowHiddenFiles(),
    target.selectedIndices,
    target.expectedSequence,
  )
  if (!opened.ok) {
    log.warn("couldn't open the other side to compare: {reason}", { reason: opened.error.type })
    return { ok: false, reason: 'failed' }
  }
  const { sessionId } = opened.value
  const held = await holdTagsSession(sessionId)
  // `alreadyOpen`: those files are a Tags window's already, the asker's own more often than not.
  if (!held.ok || held.value.alreadyOpen !== null || held.value.tracks === 0) {
    await giveBackCompareSide(sessionId)
    return null
  }
  return target.pane === undefined ? { ok: true, sessionId } : { ok: true, sessionId, pane: target.pane }
}

/** The main window's half. `targets` in order of preference: the other pane, then the focused one. */
export async function answerCompareRequest(request: CompareRequest, targets: readonly TagsSelection[]): Promise<void> {
  let reply: CompareReply = { ok: false, reason: 'noFiles' }
  try {
    for (const target of targets) {
      const answer = await openSide(target)
      if (answer !== null) {
        reply = answer
        break
      }
    }
  } catch (e) {
    log.warn("couldn't answer a compare request: {reason}", { reason: e })
    reply = { ok: false, reason: 'failed' }
  }
  await emitTo(request.from, COMPARE_REPLY_EVENT, reply)
}
