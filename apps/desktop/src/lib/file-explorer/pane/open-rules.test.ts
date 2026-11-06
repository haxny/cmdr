import { describe, it, expect } from 'vitest'
import { lastExtensionRuleApp, normalizeExtension, ruleFor, withRule } from './open-rules'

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

describe('lastExtensionRuleApp', () => {
  it('reads the rule for the last extension only, as the context menu names the type', () => {
    expect(lastExtensionRuleApp('Report.PDF', { pdf: 'com.x' })).toBe('com.x')
    expect(lastExtensionRuleApp('a.tar.gz', { 'tar.gz': 'B' })).toBeNull()
    expect(lastExtensionRuleApp('a.tar.gz', { gz: 'A', 'tar.gz': 'B' })).toBe('A')
  })

  it('has nothing for a name without an extension', () => {
    expect(lastExtensionRuleApp('Makefile', { makefile: 'A' })).toBeNull()
    expect(lastExtensionRuleApp('.zshrc', { zshrc: 'A' })).toBeNull()
    expect(lastExtensionRuleApp('trailing.', { '': 'A' })).toBeNull()
  })
})

describe('withRule', () => {
  it('adds or replaces a rule in a new object', () => {
    const rules = { pdf: 'old' }
    const next = withRule(rules, 'pdf', '/Applications/Skim.app')
    expect(next).toEqual({ pdf: '/Applications/Skim.app' })
    expect(rules).toEqual({ pdf: 'old' })
    expect(withRule(rules, 'epub', 'B')).toEqual({ pdf: 'old', epub: 'B' })
  })

  it('drops the rule for a null choice, in a new object', () => {
    const rules = { pdf: 'A', epub: 'B' }
    expect(withRule(rules, 'pdf', null)).toEqual({ epub: 'B' })
    expect(rules).toEqual({ pdf: 'A', epub: 'B' })
    expect(withRule(rules, 'txt', null)).toEqual(rules)
  })
})
