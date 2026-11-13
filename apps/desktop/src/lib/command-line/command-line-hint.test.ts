import { describe, it, expect } from 'vitest'
import { formatOptions, hintFor, MAX_OPTIONS_LENGTH } from './command-line-hint'

const none = { submitted: false, options: [] as string[] }

describe('hintFor', () => {
  it('an exact command says what Enter runs', () => {
    expect(hintFor({ ...none, parsed: { kind: 'command', commandId: 'app.about', label: 'About Cmdr' } })).toEqual({
      kind: 'runs',
      label: 'About Cmdr',
    })
  })

  it('a suggestion shows while typing', () => {
    const parsed = { kind: 'refused', reason: 'unknown', suggestion: { id: 'app.about', label: 'About Cmdr' } } as const
    expect(hintFor({ ...none, parsed })).toEqual({ kind: 'suggest', label: 'About Cmdr' })
  })

  it('a refusal waits for Enter', () => {
    expect(hintFor({ ...none, parsed: { kind: 'refused', reason: 'shell' } })).toEqual({ kind: 'none' })
    expect(hintFor({ ...none, submitted: true, parsed: { kind: 'refused', reason: 'shell' } })).toEqual({
      kind: 'shell',
    })
    expect(hintFor({ ...none, submitted: true, parsed: { kind: 'refused', reason: 'unknown' } })).toEqual({
      kind: 'unknown',
    })
  })

  it('several completion options win, one does not', () => {
    const parsed = { kind: 'cd', path: '/a/al' } as const
    expect(hintFor({ ...none, parsed, options: ['/a/alpha/', '/a/alps/'] })).toEqual({
      kind: 'options',
      text: 'alpha/ alps/',
    })
    expect(hintFor({ ...none, parsed, options: ['/a/alpha/'] })).toEqual({ kind: 'none' })
  })
})

describe('notices', () => {
  it('a notice wins until the text changes', () => {
    const parsed = { kind: 'command', commandId: 'app.about', label: 'About Cmdr' } as const
    expect(hintFor({ ...none, parsed, notice: 'commandRefused' })).toEqual({ kind: 'notice', notice: 'commandRefused' })
  })
})

describe('formatOptions', () => {
  it('cuts a long list to one line', () => {
    const text = formatOptions(Array.from({ length: 50 }, (_, i) => `/x/folder-${String(i)}/`))
    expect(text).toHaveLength(MAX_OPTIONS_LENGTH)
    expect(text.endsWith('…')).toBe(true)
  })

  it('keeps file names without a slash', () => {
    expect(formatOptions(['a/b.txt', 'a/c'])).toBe('b.txt c')
  })
})
