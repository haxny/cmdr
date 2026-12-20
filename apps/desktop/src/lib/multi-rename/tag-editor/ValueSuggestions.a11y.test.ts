/** Tier 3 a11y test for `ValueSuggestions.svelte`: the list of earlier values, with and without a highlighted entry. */
import { afterEach, describe, it } from 'vitest'
import { expectNoA11yViolations } from '#lib/test-a11y.js'
import ValueSuggestions from './ValueSuggestions.svelte'
import { mountInto } from './tag-cell.test-helper'

let cleanup: (() => void) | undefined
afterEach(() => {
  cleanup?.()
  cleanup = undefined
})

describe('ValueSuggestions a11y', () => {
  it('a list with a highlighted entry has no violations', async () => {
    const mounted = await mountInto(ValueSuggestions, {
      items: ['Anna', 'Bob'],
      active: 0,
      listId: 'suggestions',
      onPick: () => {},
    })
    cleanup = mounted.cleanup
    await expectNoA11yViolations(mounted.root)
  })
})
