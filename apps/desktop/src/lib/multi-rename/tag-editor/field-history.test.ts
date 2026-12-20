/**
 * The value editor's memory of earlier values: newest first, once each, capped per field, prose fields never kept,
 * and the suggestions for the segment being typed.
 */
import { describe, expect, it } from 'vitest'
import { parseTagFieldHistory, TAG_FIELD_HISTORY_MAX } from '#lib/app-status-tag-store.js'
import { fold, suggestionsFor, takeSuggestion, withValues } from './field-history'

describe('withValues', () => {
  it('keeps values newest first, once, at most 50 per field', () => {
    let history = {}
    for (let n = 0; n < 52; n += 1) history = withValues(history, 'performer', [`P${String(n)}`])
    const kept = (history as { performer: string[] }).performer
    expect(kept).toHaveLength(TAG_FIELD_HISTORY_MAX)
    expect(kept[0]).toBe('P51')
    expect(withValues(history, 'performer', ['P10']).performer?.[0]).toBe('P10')
    expect(new Set(withValues(history, 'performer', ['P10']).performer).size).toBe(TAG_FIELD_HISTORY_MAX)
  })

  it('ignores Comment and Description', () => {
    expect(withValues({}, 'comment', ['x'])).toEqual({})
    expect(withValues({}, 'description', ['x'])).toEqual({})
  })

  it('leaves the history it was given untouched', () => {
    const before = { performer: ['A'] }
    withValues(before, 'performer', ['B'])
    expect(before).toEqual({ performer: ['A'] })
  })
})

describe('suggestionsFor', () => {
  it('suggests for the value being typed after the last ;', () => {
    expect(
      suggestionsFor('performer', 'Bernard Giraudeau; dom', [], { performer: ['Dominique Collignon-Maurin'] }),
    ).toEqual(['Dominique Collignon-Maurin'])
  })

  it('matches without case or diacritics', () => {
    expect(suggestionsFor('performer', 'vera', [], { performer: ['Věra Slunéčková'] })).toEqual(['Věra Slunéčková'])
    expect(fold('Věra')).toBe('vera')
  })

  it('lists prefix matches before substring matches, and the files’ values before the history', () => {
    expect(suggestionsFor('album', 'har', ['Harry A'], { album: ['Charles', 'Harry B'] })).toEqual([
      'Harry A',
      'Harry B',
      'Charles',
    ])
  })

  it('leaves out the typed text itself, values typed earlier, and nothing typed', () => {
    expect(suggestionsFor('performer', 'A; B', [], { performer: ['B', 'Bob'] })).toEqual(['Bob'])
    expect(suggestionsFor('performer', 'A; A', [], { performer: ['A', 'Ab'] })).toEqual(['Ab'])
    expect(suggestionsFor('performer', '', ['X'], { performer: ['Y'] })).toEqual([])
    expect(suggestionsFor('performer', 'A; ', ['X'], {})).toEqual([])
  })

  it('shows at most eight', () => {
    const many = Array.from({ length: 20 }, (_, n) => `Name ${String(n)}`)
    expect(suggestionsFor('album', 'name', [], { album: many })).toHaveLength(8)
  })
})

describe('takeSuggestion', () => {
  it('replaces the last segment of a multi-value field, the whole text otherwise', () => {
    expect(takeSuggestion('performer', 'Bernard Giraudeau; dom', 'Dominique Collignon-Maurin')).toBe(
      'Bernard Giraudeau; Dominique Collignon-Maurin',
    )
    expect(takeSuggestion('album', 'har', 'Harry Potter')).toBe('Harry Potter')
  })
})

describe('parseTagFieldHistory', () => {
  it('drops malformed history on load', () => {
    expect(parseTagFieldHistory({ performer: [1, 'A', 'A', ''], bogus: ['x'], album: 'no' })).toEqual({
      performer: ['A'],
    })
    expect(parseTagFieldHistory(null)).toEqual({})
    expect(parseTagFieldHistory([])).toEqual({})
  })
})
