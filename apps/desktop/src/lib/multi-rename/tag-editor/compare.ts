/**
 * The compare view's pure part: two track lists (the same audio from two sources) paired by order, and the edits that
 * copy tags from one side of the pairs to the other.
 */
import type { PathValues, TagEdit, TagField, TrackRow } from '#lib/ipc/bindings.js'

export type CompareSide = 'a' | 'b'

export interface TrackPair {
  a: TrackRow | null
  b: TrackRow | null
}

/** Past this much difference two paired tracks are probably not the same audio. */
const DURATION_SLACK_MS = 2_000

export function pairTracks(a: readonly TrackRow[], b: readonly TrackRow[]): TrackPair[] {
  return Array.from({ length: Math.max(a.length, b.length) }, (_, i) => ({ a: a[i] ?? null, b: b[i] ?? null }))
}

export function durationsDiffer(a: TrackRow | null, b: TrackRow | null): boolean {
  if (a?.durationMs == null || b?.durationMs == null) return false
  return Math.abs(a.durationMs - b.durationMs) > DURATION_SLACK_MS
}

export function otherSide(side: CompareSide): CompareSide {
  return side === 'a' ? 'b' : 'a'
}

export interface CopyPlan {
  pairs: readonly TrackPair[]
  /** Indices into `pairs`. */
  rows: readonly number[]
  from: CompareSide
  /** Each field's values on the source side, per path. */
  source: readonly { field: TagField; values: readonly PathValues[] }[]
}

/** One `setOne` per field and pair. A source without a value changes nothing: copying never removes. */
export function planCopy({ pairs, rows, from, source }: CopyPlan): TagEdit[] {
  const to = otherSide(from)
  const byField = source.map(({ field, values }) => ({
    field,
    values: new Map(values.map((v) => [v.path, v.values])),
  }))
  return rows.flatMap((index) => {
    const pair = pairs[index]
    const src = pair?.[from]
    const dst = pair?.[to]
    if (!src || !dst || src.readError !== null || dst.readError !== null) return []
    return byField.flatMap(({ field, values }) => {
      const value = values.get(src.path)
      if (!value?.some((v) => v !== '')) return []
      return [{ kind: 'setOne' as const, path: dst.path, field, values: [...value] }]
    })
  })
}

/** Which way a row or a field would copy. */
export type Direction = 'toB' | 'toA'
/** What the person chose for a row instead of the arrow it came with. */
export type Choice = Direction | 'skip'
/** How two values, or two tracks, stand: the same, one side has all the news, or both differ. */
export type Standing = 'equal' | Direction | 'differ'

export function fieldStanding(a: string, b: string): Standing {
  if (a === b) return 'equal'
  if (b === '') return 'toB'
  if (a === '') return 'toA'
  return 'differ'
}

/** A row gets an arrow of its own only when every difference points the same way. */
export function rowStanding(fields: readonly Standing[]): Standing {
  const differing = fields.filter((standing) => standing !== 'equal')
  const first = differing[0]
  if (first === undefined) return 'equal'
  return differing.every((standing) => standing === first) ? first : 'differ'
}

/** The way a row copies: the person's choice, else the arrow it came with; `null` for no copy. */
export function directionOf(standing: Standing, choice: Choice | undefined): Direction | null {
  if (standing === 'equal' || choice === 'skip') return null
  if (choice !== undefined) return choice
  return standing === 'differ' ? null : standing
}

/** A click on a row's arrow: → then ← then no copy. */
export function nextChoice(current: Direction | null): Choice {
  if (current === null) return 'toB'
  return current === 'toB' ? 'toA' : 'skip'
}

/** The folder a side's files are in, read off its first track. */
export function folderOf(tracks: readonly { path: string }[]): string {
  const path = tracks[0]?.path ?? ''
  return path.slice(0, Math.max(0, path.lastIndexOf('/'))) || '/'
}

/** A box's text as tag values: split where the view joins them, so a value holding a bare `;` stays one. */
export function valuesFromText(text: string): string[] {
  return text
    .split('; ')
    .map((value) => value.trim())
    .filter((value) => value !== '')
}
