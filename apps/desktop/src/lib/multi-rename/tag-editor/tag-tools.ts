/**
 * Which clean-up tools apply to which selection, and the exact `TagTool` each button sends. Pure; the tools run in
 * the backend over the whole session's files (`cmdr_tags::tools`).
 */

import type { CaseTool, PadNumbers, TagField, TagTextTool, TagTool } from '#lib/ipc/bindings.js'
import { TAG_FIELDS } from './field-labels'

/** What Case changes with no field focused: the names a person reads. */
export const DEFAULT_CASE_FIELDS: readonly TagField[] = ['title', 'album', 'artist', 'albumArtist', 'performer']

/** Diacritics stay allowed in Comment and Description only (the user's tag canon). */
export const DIACRITICS_FIELDS: readonly TagField[] = TAG_FIELDS.filter(
  (field) => field !== 'comment' && field !== 'description',
)

/** Which text options (Multi-Rename's own three) the Clean up dialog's Text group has ticked. */
export interface TextOptions {
  /** Repair Czech text that was read from Windows-1250 bytes as Latin-1 (`èert` for `čert`). Runs first. */
  fixMojibake: boolean
  /** Drop a closing full stop (an ellipsis stays). Runs after the repair, before the padding. */
  stripTrailingDot: boolean
  /** Bring the numbers to N digits (`1` to `01`): a one-shot step when Run is pressed, never saved. `null` for none. */
  padNumbers: PadNumbers | null
  greekToLatin: boolean
  removeDiacritics: boolean
  normalizeUnicode: boolean
}

/**
 * What one Run of the Text group sends; `null` while nothing is ticked, so Run stays disabled. The Czech repair works
 * on `mojibakeFields` (Comment and Description too: a broken comment is broken, unlike a diacritic it is never wanted),
 * the other options on `fields`. The backend runs them in this order: repair, closing dot, padding, Greek to Latin,
 * diacritics, Unicode.
 */
export function textTool(
  options: TextOptions,
  fields: readonly TagField[],
  mojibakeFields: readonly TagField[] = fields,
): TagTextTool | null {
  const { fixMojibake, ...rest } = options
  const idle = !rest.stripTrailingDot && rest.padNumbers === null
  if (!fixMojibake && idle && !rest.greekToLatin && !rest.removeDiacritics && !rest.normalizeUnicode) return null
  return { kind: 'text', fields: [...fields], mojibakeFields: fixMojibake ? [...mojibakeFields] : [], ...rest }
}

/** The fields Case changes: the focused one, or with none the default set. */
export function caseFields(focused: TagField | null): readonly TagField[] {
  return focused === null ? DEFAULT_CASE_FIELDS : [focused]
}

export function caseTool(change: CaseTool, focused: TagField | null): TagTool {
  return { kind: 'case', case: change, fields: [...caseFields(focused)] }
}

/** A single-file book has no track number, so Renumber is only offered for two files or more. */
export function showsRenumber(trackCount: number): boolean {
  return trackCount > 1
}

/** The extras the user checked, or `null` while none is: nothing is removed without an explicit choice. */
export function removeExtrasTool(checked: readonly string[]): TagTool | null {
  if (checked.length === 0) return null
  return { kind: 'removeExtras', keys: [...new Set(checked)].sort() }
}

/** The tools that open a dialog over the Tags window's panes (`TagToolDialogs`). */
export type TagToolId =
  | 'replace'
  | 'format'
  | 'fromName'
  | 'number'
  | 'case'
  | 'cleanUp'
  | 'extras'
  | 'clearField'
  | 'encoding'

/** The text fields the Czech encoding repair looks through: all but the numbers. */
export const ENCODING_FIELDS: readonly TagField[] = TAG_FIELDS.filter(
  (field) => field !== 'track' && field !== 'disc' && field !== 'trackTotal' && field !== 'discTotal',
)

/**
 * Runs a backend call over the tracks the Tags window's tools work on: waits for pending edits, then hands the call the
 * checked tracks' paths (`null` for every track). Resolves `undefined` without calling when the checked tracks are
 * gone (the window says so). The panels under the tools bar call their tools through it.
 */
export type RunScoped = <T>(call: (scope: string[] | null) => Promise<T>) => Promise<T | undefined>
