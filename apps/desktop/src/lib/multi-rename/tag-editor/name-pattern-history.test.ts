import { describe, expect, it } from 'vitest'
import { DEFAULT_NAME_PATTERN, firstPattern, patternForMode, withPattern } from './name-pattern-history'

describe('withPattern', () => {
  it('puts the newest first', () => {
    expect(withPattern([{ kind: 'format', pattern: 'a' }], { kind: 'format', pattern: 'b' })).toEqual([
      { kind: 'format', pattern: 'b' },
      { kind: 'format', pattern: 'a' },
    ])
  })

  it('moves a repeated pattern up instead of listing it twice, but keeps the same text in the other mode', () => {
    const history = withPattern(
      [
        { kind: 'format', pattern: 'a' },
        { kind: 'regex', pattern: 'a' },
        { kind: 'format', pattern: 'b' },
      ],
      { kind: 'format', pattern: 'b' },
    )
    expect(history).toEqual([
      { kind: 'format', pattern: 'b' },
      { kind: 'format', pattern: 'a' },
      { kind: 'regex', pattern: 'a' },
    ])
  })

  it('keeps the last ten', () => {
    let history: ReturnType<typeof withPattern> = []
    for (let i = 0; i < 12; i++) history = withPattern(history, { kind: 'format', pattern: `p${String(i)}` })
    expect(history).toHaveLength(10)
    expect(history[0]).toEqual({ kind: 'format', pattern: 'p11' })
    expect(history[9]).toEqual({ kind: 'format', pattern: 'p2' })
  })
})

describe('firstPattern', () => {
  it('is the newest taken pattern, else %track% %title%', () => {
    expect(firstPattern([])).toEqual(DEFAULT_NAME_PATTERN)
    expect(DEFAULT_NAME_PATTERN).toEqual({ kind: 'format', pattern: '%track% %title%' })
    expect(
      firstPattern([
        { kind: 'regex', pattern: 'x' },
        { kind: 'format', pattern: 'y' },
      ]),
    ).toEqual({
      kind: 'regex',
      pattern: 'x',
    })
  })
})

describe('patternForMode', () => {
  it('is the last taken pattern of that mode, else the mode’s sample', () => {
    const history = [{ kind: 'format' as const, pattern: 'y' }]
    expect(patternForMode(history, 'format')).toEqual({ kind: 'format', pattern: 'y' })
    expect(patternForMode(history, 'regex').pattern).toBe('(?<track>\\d+) (?<title>.+)')
  })
})
