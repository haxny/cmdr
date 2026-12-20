/**
 * What the user typed into a tag field before, for the value editor's suggestions. Newest first, once each, at most
 * `TAG_FIELD_HISTORY_MAX` per field, kept in `app-status.json`; Comment and Description are prose and never kept.
 * The functions are pure (`withValues`, `suggestionsFor`); `rememberValues` is the one with a side effect and never
 * throws: a history that can't be saved only means fewer suggestions.
 */
import {
  TAG_FIELD_HISTORY_MAX,
  loadTagFieldHistory,
  saveTagFieldHistory,
  type TagFieldHistory,
} from '#lib/app-status-tag-store.js'
import type { TagField } from '#lib/ipc/bindings.js'
import { MULTI_SEPARATOR, isMultiValueField } from './shared-field-input'

/** The most suggestions the list shows. */
export const SUGGESTIONS_MAX = 8

/** Fields whose values are prose, not worth suggesting. */
const NOT_REMEMBERED: ReadonlySet<TagField> = new Set<TagField>(['comment', 'description'])

/** A new history with `values` in front of `field`'s (repeats move up), capped; a new object, `history` is untouched. */
export function withValues(history: TagFieldHistory, field: TagField, values: readonly string[]): TagFieldHistory {
  if (NOT_REMEMBERED.has(field)) return history
  const fresh = values.map((value) => value.trim()).filter((value) => value !== '')
  if (fresh.length === 0) return history
  const merged = [...new Set([...fresh, ...(history[field] ?? [])])].slice(0, TAG_FIELD_HISTORY_MAX)
  return { ...history, [field]: merged }
}

/** Lower case without diacritics, so "vera" finds "Věra". */
export function fold(text: string): string {
  return text
    .normalize('NFD')
    .replace(/\p{M}+/gu, '')
    .toLowerCase()
}

/**
 * Up to `SUGGESTIONS_MAX` earlier values for what is being typed: the segment after the last ";" in a multi-value
 * field, the whole text otherwise. Prefix matches come before substring matches, the values the files hold now
 * (`current`) before the history; the typed segment itself and values already typed earlier in the text are left out.
 */
export function suggestionsFor(
  field: TagField,
  typed: string,
  current: readonly string[],
  history: TagFieldHistory,
): string[] {
  const multi = isMultiValueField(field)
  const parts = multi ? typed.split(/\s*;\s*/) : [typed]
  const segment = (parts.at(-1) ?? '').trim()
  if (segment === '') return []
  const needle = fold(segment)
  const already = new Set(parts.slice(0, -1).map((part) => fold(part.trim())))
  const prefix: string[] = []
  const inside: string[] = []
  for (const candidate of new Set([...current, ...(history[field] ?? [])])) {
    const folded = fold(candidate)
    if (folded === needle || already.has(folded) || (multi && candidate.includes(';'))) continue
    if (folded.startsWith(needle)) prefix.push(candidate)
    else if (folded.includes(needle)) inside.push(candidate)
  }
  return [...prefix, ...inside].slice(0, SUGGESTIONS_MAX)
}

/** `typed` with its last ";" segment replaced by `value` ("Bernard; dom" + "Dominique" → "Bernard; Dominique"). */
export function takeSuggestion(field: TagField, typed: string, value: string): string {
  if (!isMultiValueField(field)) return value
  const parts = typed.split(/\s*;\s*/).slice(0, -1)
  return [...parts, value].join(MULTI_SEPARATOR)
}

let known: TagFieldHistory = {}
let loading: Promise<void> | null = null

/** Loads the stored history once per window (never rejects); `peekHistory` has it afterwards. */
export function loadHistory(): Promise<void> {
  loading ??= (async () => {
    try {
      known = { ...(await loadTagFieldHistory()), ...known }
    } catch {
      // No stored history: the suggestions come from the files alone.
    }
  })()
  return loading
}

/** The history as loaded and added to so far (empty before `loadHistory` answers). */
export function peekHistory(): TagFieldHistory {
  return known
}

/** Remembers `values` of `field` after an edit that went through. Fire and forget; never throws. */
export function rememberValues(field: TagField, values: readonly string[]): void {
  if (NOT_REMEMBERED.has(field)) return
  void loadHistory()
    .then(() => {
      known = withValues(known, field, values)
      return saveTagFieldHistory(known)
    })
    .catch(() => {
      // A history that can't be saved only means fewer suggestions.
    })
}
