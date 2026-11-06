/**
 * Tier 3 a11y tests for `OpenRulesCard.svelte`: with rules listed, empty, and with
 * the Add row's hint showing.
 */

import { describe, it, vi, afterEach } from 'vitest'
import { mount, tick } from 'svelte'
import { expectNoA11yViolations } from '#lib/test-a11y.js'
import OpenRulesCard from './OpenRulesCard.svelte'

const rules = vi.hoisted((): { current: Record<string, string> } => ({ current: {} }))

vi.mock('#lib/settings/index.js', async (importOriginal) => ({
  ...(await importOriginal<Record<string, unknown>>()),
  getSetting: () => rules.current,
  setSetting: vi.fn(),
  onSpecificSettingChange: () => () => {},
}))

vi.mock('#lib/shortcuts/key-capture.js', async (importOriginal) => ({
  ...(await importOriginal<Record<string, unknown>>()),
  isMacOS: () => true,
}))

async function mountCard(initial: Record<string, string>): Promise<HTMLDivElement> {
  rules.current = initial
  const target = document.createElement('div')
  document.body.appendChild(target)
  mount(OpenRulesCard, { target, props: { searchQuery: '' } })
  await tick()
  await tick()
  return target
}

// Axe resolves ARIA id references document-wide, so each audit starts from an empty body.
afterEach(() => {
  document.body.innerHTML = ''
})

describe('OpenRulesCard a11y', () => {
  it('with rules has no a11y violations', async () => {
    const target = await mountCard({ pdf: 'com.apple.Preview', epub: '/Applications/PDFCraft.app' })
    await expectNoA11yViolations(target)
  })

  it('empty has no a11y violations', async () => {
    const target = await mountCard({})
    await expectNoA11yViolations(target)
  })

  it('with the Add hint showing has no a11y violations', async () => {
    const target = await mountCard({})
    target.querySelector<HTMLButtonElement>('.add-rule button:last-of-type')?.click()
    await tick()
    await expectNoA11yViolations(target)
  })
})
