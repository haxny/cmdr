// The Tags editor's remembered choices (fork), kept in the same `app-status.json` as the rest of the app status.

import type { NamePattern, TagField } from './ipc/bindings'
import { getStore } from './app-status-store'
import { TAG_FIELDS } from './multi-rename/tag-editor/field-labels'
import { parseColumnWidths, type ColumnWidths } from './multi-rename/tag-editor/track-columns'

// ============================================================================
// Tag editor write kind (fork: the opt-in Tags tab of Multi-Rename)
// ============================================================================

const TAG_WRITE_KIND_KEY = 'tagWriteKind'

/** The content kind the user last wrote tags as, unchecked (the Tags tab validates it), or `null` before any. */
export async function loadTagWriteKind(): Promise<string | null> {
  try {
    const store = await getStore()
    const kind = await store.get(TAG_WRITE_KIND_KEY)
    return typeof kind === 'string' ? kind : null
  } catch {
    return null
  }
}

/** Remembers the content kind the user picked in the Tags tab. */
export async function saveTagWriteKind(kind: string): Promise<void> {
  try {
    const store = await getStore()
    await store.set(TAG_WRITE_KIND_KEY, kind)
    await store.save()
  } catch {
    // Silently fail - persistence is nice-to-have
  }
}

// ============================================================================
// Tag editor file-name patterns (fork: "From file name" in the Tags tab)
// ============================================================================

const TAG_NAME_PATTERNS_KEY = 'tagNamePatterns'

/** How many patterns the Tags tab remembers. */
export const TAG_NAME_PATTERNS_MAX = 10

/** The patterns in `raw` that are well formed, newest first, at most `TAG_NAME_PATTERNS_MAX`; anything else is dropped. */
export function parseTagNamePatterns(raw: unknown): NamePattern[] {
  if (!Array.isArray(raw)) return []
  const valid: NamePattern[] = []
  for (const entry of raw as unknown[]) {
    if (typeof entry !== 'object' || entry === null) continue
    const { kind, pattern } = entry as { kind?: unknown; pattern?: unknown }
    if ((kind !== 'format' && kind !== 'regex') || typeof pattern !== 'string' || pattern === '') continue
    valid.push({ kind, pattern })
  }
  return valid.slice(0, TAG_NAME_PATTERNS_MAX)
}

/** The file-name patterns the user last took, newest first; empty before any or when the stored value is unusable. */
export async function loadTagNamePatterns(): Promise<NamePattern[]> {
  try {
    const store = await getStore()
    return parseTagNamePatterns(await store.get(TAG_NAME_PATTERNS_KEY))
  } catch {
    return []
  }
}

/** Remembers the file-name patterns (the caller keeps them newest first and capped). */
export async function saveTagNamePatterns(patterns: readonly NamePattern[]): Promise<void> {
  try {
    const store = await getStore()
    await store.set(TAG_NAME_PATTERNS_KEY, patterns.slice(0, TAG_NAME_PATTERNS_MAX))
    await store.save()
  } catch {
    // Silently fail - persistence is nice-to-have
  }
}

// ============================================================================
// Tag editor field history (fork: values suggested in the value editor)
// ============================================================================

const TAG_FIELD_HISTORY_KEY = 'tagFieldHistory'

/** How many earlier values the Tags tab remembers per field. */
export const TAG_FIELD_HISTORY_MAX = 50

/** Earlier values per tag field, newest first. */
export type TagFieldHistory = Partial<Record<TagField, string[]>>

/** The history in `raw` that is well formed: known fields, non-empty text, no repeats, at most `TAG_FIELD_HISTORY_MAX`. */
export function parseTagFieldHistory(raw: unknown): TagFieldHistory {
  if (typeof raw !== 'object' || raw === null || Array.isArray(raw)) return {}
  const known = new Set<string>(TAG_FIELDS)
  const out: TagFieldHistory = {}
  for (const [field, entries] of Object.entries(raw as Record<string, unknown>)) {
    if (!known.has(field) || !Array.isArray(entries)) continue
    const values = [...new Set((entries as unknown[]).filter((v): v is string => typeof v === 'string' && v !== ''))]
    if (values.length > 0) out[field as TagField] = values.slice(0, TAG_FIELD_HISTORY_MAX)
  }
  return out
}

/** The remembered values per field; empty before any or when the stored value is unusable. */
export async function loadTagFieldHistory(): Promise<TagFieldHistory> {
  try {
    const store = await getStore()
    return parseTagFieldHistory(await store.get(TAG_FIELD_HISTORY_KEY))
  } catch {
    return {}
  }
}

/** Remembers the history (the caller keeps it newest first and capped). */
export async function saveTagFieldHistory(history: TagFieldHistory): Promise<void> {
  try {
    const store = await getStore()
    await store.set(TAG_FIELD_HISTORY_KEY, history)
    await store.save()
  } catch {
    // Silently fail - persistence is nice-to-have
  }
}

// ============================================================================
// Tag editor tracks-pane column widths (fork)
// ============================================================================

const TAG_TRACK_COLUMNS_KEY = 'tagTrackColumns'

/** The widths the user dragged the Tags window's track columns to; empty before any or when the stored value is unusable. */
export async function loadTagTrackColumns(): Promise<ColumnWidths> {
  try {
    const store = await getStore()
    return parseColumnWidths(await store.get(TAG_TRACK_COLUMNS_KEY))
  } catch {
    return {}
  }
}

/** Remembers the dragged widths of the Tags window's track columns. */
export async function saveTagTrackColumns(widths: ColumnWidths): Promise<void> {
  try {
    const store = await getStore()
    await store.set(TAG_TRACK_COLUMNS_KEY, parseColumnWidths(widths))
    await store.save()
  } catch {
    // Silently fail - persistence is nice-to-have
  }
}

// ============================================================================
// Tag editor auto-numbering choices (fork: the Tags tab's numbering wizard)
// ============================================================================

const TAG_NUMBERING_KEY = 'tagNumbering'

/** The numbering wizard's last choices as stored, unchecked (the wizard validates them field by field), or `null`. */
export async function loadTagNumbering(): Promise<unknown> {
  try {
    const store = await getStore()
    return (await store.get(TAG_NUMBERING_KEY)) ?? null
  } catch {
    return null
  }
}

/** Remembers the numbering wizard's choices. */
export async function saveTagNumbering(options: unknown): Promise<void> {
  try {
    const store = await getStore()
    await store.set(TAG_NUMBERING_KEY, options)
    await store.save()
  } catch {
    // Silently fail - persistence is nice-to-have
  }
}
