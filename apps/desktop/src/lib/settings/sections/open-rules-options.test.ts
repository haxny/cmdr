import { describe, it, expect } from 'vitest'
import { appChoiceLabel, ruleAppItems, sortedRules } from './open-rules-options'
import { CHOOSE_APP_VALUE } from './app-choice-options'

describe('appChoiceLabel', () => {
  it('names a picked app by its folder name without .app', () => {
    expect(appChoiceLabel('/Applications/PDFCraft.app')).toBe('PDFCraft')
    expect(appChoiceLabel('/Users/me/Apps/Sublime Text.app/')).toBe('Sublime Text')
  })

  it('shows a bundle id as it is', () => {
    expect(appChoiceLabel('com.apple.Preview')).toBe('com.apple.Preview')
  })
})

describe('ruleAppItems', () => {
  it('lists the stored app, then the picker row', () => {
    expect(ruleAppItems('/Applications/PDFCraft.app', 'Choose an app…')).toEqual([
      { value: '/Applications/PDFCraft.app', label: 'PDFCraft' },
      { value: CHOOSE_APP_VALUE, label: 'Choose an app…' },
    ])
  })

  it('lists only the picker row when nothing is chosen', () => {
    expect(ruleAppItems('', 'Choose an app…')).toEqual([{ value: CHOOSE_APP_VALUE, label: 'Choose an app…' }])
  })
})

describe('sortedRules', () => {
  it('orders by extension without touching the input', () => {
    const rules = { pdf: 'a', epub: 'b' }
    expect(sortedRules(rules).map((r) => r.extension)).toEqual(['epub', 'pdf'])
    expect(Object.keys(rules)).toEqual(['pdf', 'epub'])
  })
})
