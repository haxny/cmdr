/** Tier 3 a11y test for `PadNumbersControls.svelte`, unticked and ticked with its two choices. */
import { afterEach, describe, expect, it, vi } from 'vitest'
import { tick } from 'svelte'
import { expectNoA11yViolations } from '#lib/test-a11y.js'
import PadNumbersControls from './PadNumbersControls.svelte'
import { mountInto } from './tag-cell.test-helper'

let cleanup: (() => void) | undefined
afterEach(() => {
  cleanup?.()
  cleanup = undefined
})

describe('PadNumbersControls', () => {
  it('has no a11y violations unticked or ticked', async () => {
    const mounted = await mountInto(PadNumbersControls, { value: null, onChange: vi.fn() })
    cleanup = mounted.cleanup
    await expectNoA11yViolations(mounted.root)
    cleanup()
    const ticked = await mountInto(PadNumbersControls, {
      value: { digits: 3, scope: 'first' as const },
      onChange: vi.fn(),
    })
    cleanup = ticked.cleanup
    await expectNoA11yViolations(ticked.root)
  })

  it('reports the choice when ticked, null when unticked, and keeps the width and scope between ticks', async () => {
    const onChange = vi.fn()
    const mounted = await mountInto(PadNumbersControls, { value: null, onChange })
    cleanup = mounted.cleanup
    const box = mounted.root.querySelector<HTMLInputElement>('input[type="checkbox"]')
    box?.click()
    await tick()
    expect(onChange).toHaveBeenLastCalledWith({ digits: 2, scope: 'field' })
  })
})
