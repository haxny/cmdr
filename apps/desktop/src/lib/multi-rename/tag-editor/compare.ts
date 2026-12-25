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
