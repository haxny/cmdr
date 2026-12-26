import { describe, expect, it } from 'vitest'
import { durationsDiffer, pairTracks, planCopy, directionOf, fieldStanding, nextChoice, rowStanding } from './compare'
import type { TrackRow } from '#lib/ipc/bindings.js'

const row = (path: string, durationMs: number | null = null): TrackRow => ({
  path,
  fileName: path,
  track: null,
  disc: null,
  title: null,
  durationMs,
  quality: null,
  changed: false,
  readError: null,
})

describe('pairTracks', () => {
  it('pairs by order and keeps the leftovers of the longer side', () => {
    const pairs = pairTracks([row('a1'), row('a2')], [row('b1')])
    expect(pairs.map((p) => [p.a?.path ?? null, p.b?.path ?? null])).toEqual([
      ['a1', 'b1'],
      ['a2', null],
    ])
  })
})

describe('durationsDiffer', () => {
  it('flags more than two seconds, and nothing when a length is unknown', () => {
    expect(durationsDiffer(row('a', 60_000), row('b', 62_000))).toBe(false)
    expect(durationsDiffer(row('a', 60_000), row('b', 62_001))).toBe(true)
    expect(durationsDiffer(row('a', null), row('b', 62_001))).toBe(false)
  })
})

describe('planCopy', () => {
  const pairs = pairTracks([row('a1'), row('a2'), row('a3')], [row('b1'), row('b2')])
  const source = [
    {
      field: 'title' as const,
      values: [
        { path: 'a1', values: ['One'] },
        { path: 'a2', values: [] },
      ],
    },
  ]

  it('writes each source value to its partner, never removing with an empty one', () => {
    expect(planCopy({ pairs, rows: [0, 1, 2], from: 'a', source })).toEqual([
      { kind: 'setOne', path: 'b1', field: 'title', values: ['One'] },
    ])
  })

  it('copies only the chosen rows, in the chosen direction', () => {
    const back = [{ field: 'title' as const, values: [{ path: 'b2', values: ['Two'] }] }]
    expect(planCopy({ pairs, rows: [1], from: 'b', source: back })).toEqual([
      { kind: 'setOne', path: 'a2', field: 'title', values: ['Two'] },
    ])
    expect(planCopy({ pairs, rows: [0], from: 'b', source: back })).toEqual([])
  })
})

describe('copy arrows', () => {
  it('points where only one side has a value, and nowhere when both differ', () => {
    expect(fieldStanding('x', 'x')).toBe('equal')
    expect(fieldStanding('x', '')).toBe('toB')
    expect(fieldStanding('', 'x')).toBe('toA')
    expect(fieldStanding('x', 'y')).toBe('differ')
    expect(rowStanding(['equal', 'toB', 'toB'])).toBe('toB')
    expect(rowStanding(['toB', 'toA'])).toBe('differ')
    expect(rowStanding(['equal'])).toBe('equal')
  })

  it('takes the choice over the arrow, and cycles on click', () => {
    expect(directionOf('differ', undefined)).toBeNull()
    expect(directionOf('differ', 'toA')).toBe('toA')
    expect(directionOf('toB', 'skip')).toBeNull()
    expect(directionOf('equal', 'toB')).toBeNull()
    expect(nextChoice(null)).toBe('toB')
    expect(nextChoice('toB')).toBe('toA')
    expect(nextChoice('toA')).toBe('skip')
  })
})
