import { describe, it, expect } from 'vitest'
import { normalizeExtension, ruleFor } from './open-rules'

describe('ruleFor', () => {
  it('matches the extension case-insensitively', () => {
    expect(ruleFor('Report.PDF', { pdf: 'com.x' })).toEqual({ extension: 'pdf', appChoice: 'com.x' })
  })

  it('prefers the longest matching suffix', () => {
    expect(ruleFor('a.tar.gz', { gz: 'A', 'tar.gz': 'B' })).toEqual({ extension: 'tar.gz', appChoice: 'B' })
  })

  it('falls back to a shorter suffix', () => {
    expect(ruleFor('a.tar.gz', { gz: 'A' })).toEqual({ extension: 'gz', appChoice: 'A' })
  })

  it('treats a dotfile as having no extension', () => {
    expect(ruleFor('.zshrc', { zshrc: 'A' })).toBeNull()
  })

  it('never matches a file without an extension', () => {
    expect(ruleFor('Makefile', { '': 'A' })).toBeNull()
  })

  it('returns null when no rule matches', () => {
    expect(ruleFor('a.txt', { pdf: 'A' })).toBeNull()
  })
})

describe('normalizeExtension', () => {
  it('trims, strips leading dots, and lowercases', () => {
    expect(normalizeExtension(' .PDF ')).toBe('pdf')
  })

  it('rejects whitespace inside, slashes, and empty input', () => {
    expect(normalizeExtension('p df')).toBeNull()
    expect(normalizeExtension('a/b')).toBeNull()
    expect(normalizeExtension('')).toBeNull()
    expect(normalizeExtension(' . ')).toBeNull()
  })
})
