/** The value picker of a «multiple values» row: lists each distinct value with its file count, and a pick sends it. */
import { afterEach, describe, expect, it, vi } from 'vitest'
import { tick } from 'svelte'
import type { ValueCount } from '#lib/ipc/bindings.js'
import ValueChoices from './ValueChoices.svelte'
import { mountInto, press } from './tag-cell.test-helper'

let cleanup: (() => void) | undefined
afterEach(() => {
  cleanup?.()
  cleanup = undefined
})

const CHOICES: ValueCount[] = [
  { values: ['Kniha 1'], files: 12 },
  { values: ['Kniha 1 CD2'], files: 8 },
]

async function mountChoices(
  over: { choices?: ValueCount[]; disabled?: boolean; multi?: boolean; change?: boolean } = {},
) {
  const onPick = vi.fn((_values: string[]) => {})
  const onChange = vi.fn((_change: { from: string; to: string }) => {})
  const onClosed = vi.fn()
  const mounted = await mountInto(ValueChoices, {
    field: 'Album',
    choices: over.choices ?? CHOICES,
    disabled: over.disabled ?? false,
    multi: over.multi ?? false,
    onPick,
    onChange: over.change === true ? onChange : undefined,
    onClosed,
  })
  cleanup = mounted.cleanup
  const button = mounted.root.querySelector<HTMLButtonElement>('button')
  if (!button) throw new Error('no button')
  return { root: mounted.root, button, onPick, onChange, onClosed }
}

const options = () => [...document.querySelectorAll<HTMLElement>('[role="option"]')]

describe('ValueChoices', () => {
  it('has an accessible name that names the field, and the list is closed at first', async () => {
    const { button } = await mountChoices()
    expect(button.getAttribute('aria-label')).toBe('Album values')
    expect(options()).toHaveLength(0)
  })

  it('lists each distinct value with how many files carry it', async () => {
    const { button } = await mountChoices()
    button.click()
    await tick()
    expect(options().map((o) => o.textContent.trim())).toEqual(['Kniha 1 (12)', 'Kniha 1 CD2 (8)'])
    expect(document.querySelector('[role="listbox"]')).not.toBeNull()
  })

  it('shows a multi-value set joined with "; "', async () => {
    const { button } = await mountChoices({ choices: [{ values: ['audiokniha', 'detektivka'], files: 3 }] })
    button.click()
    await tick()
    expect(options().map((o) => o.textContent.trim())).toEqual(['audiokniha; detektivka (3)'])
  })

  it('picking one sends its value list and closes the list', async () => {
    const { button, onPick } = await mountChoices()
    button.click()
    await tick()
    options()[1]?.click()
    await tick()
    expect(onPick).toHaveBeenCalledTimes(1)
    expect(onPick).toHaveBeenCalledWith(['Kniha 1 CD2'])
    expect(options()).toHaveLength(0)
  })

  it('Enter on an option picks it too', async () => {
    const { button, onPick } = await mountChoices()
    button.click()
    await tick()
    const first = options().at(0)
    if (!first) throw new Error('no option')
    await press(first, 'Enter')
    expect(onPick).toHaveBeenCalledWith(['Kniha 1'])
  })

  it('a disabled picker does not open', async () => {
    const { button } = await mountChoices({ disabled: true })
    expect(button.disabled).toBe(true)
  })

  it('a single-value field has no checkboxes, and Space picks like Enter', async () => {
    const { button, onPick } = await mountChoices()
    button.click()
    await tick()
    expect(document.querySelector('[role="listbox"]')?.getAttribute('aria-multiselectable')).toBeNull()
    const first = options().at(0)
    if (!first) throw new Error('no option')
    await press(first, ' ')
    expect(onPick).toHaveBeenCalledWith(['Kniha 1'])
  })

  describe('a field that holds several values', () => {
    const AUTHORS: ValueCount[] = [
      { values: ['Capek'], files: 5 },
      { values: ['Hasek'], files: 3 },
      { values: ['Capek', 'Hasek'], files: 2 },
    ]

    it('Space ticks, and Enter hands over every ticked value once, as one list', async () => {
      const { button, onPick } = await mountChoices({ choices: AUTHORS, multi: true })
      button.click()
      await tick()
      expect(document.querySelector('[role="listbox"]')?.getAttribute('aria-multiselectable')).toBe('true')
      const [capek, hasek] = options()
      if (!capek || !hasek) throw new Error('no options')
      await press(capek, ' ')
      await press(hasek, ' ')
      expect(options().map((o) => o.getAttribute('aria-selected'))).toEqual(['true', 'true', 'false'])
      expect(onPick).not.toHaveBeenCalled()
      await press(hasek, 'Enter')
      expect(onPick).toHaveBeenCalledWith(['Capek', 'Hasek'])
      expect(options()).toHaveLength(0)
    })

    it('Enter with nothing ticked uses the focused item', async () => {
      const { button, onPick } = await mountChoices({ choices: AUTHORS, multi: true })
      button.click()
      await tick()
      const second = options().at(1)
      if (!second) throw new Error('no option')
      second.focus()
      await press(second, 'Enter')
      expect(onPick).toHaveBeenCalledWith(['Hasek'])
    })

    it('a click ticks instead of picking', async () => {
      const { button, onPick } = await mountChoices({ choices: AUTHORS, multi: true })
      button.click()
      await tick()
      options()[0]?.click()
      await tick()
      expect(onPick).not.toHaveBeenCalled()
      expect(options()[0]?.getAttribute('aria-selected')).toBe('true')
    })
  })

  it('arrows move between items and wrap', async () => {
    const { button } = await mountChoices()
    button.click()
    await tick()
    const [first, second] = options()
    if (!first || !second) throw new Error('no options')
    await press(first, 'ArrowDown')
    expect(document.activeElement).toBe(second)
    await press(second, 'ArrowDown')
    expect(document.activeElement).toBe(first)
  })

  it('Escape closes the list and the focus goes back to the box', async () => {
    const { button, onClosed } = await mountChoices()
    button.click()
    await tick()
    const first = options().at(0)
    if (!first) throw new Error('no option')
    const esc = await press(first, 'Escape')
    await tick()
    expect(esc.defaultPrevented || options().length === 0).toBe(true)
    expect(options()).toHaveLength(0)
    expect(onClosed).toHaveBeenCalled()
  })

  describe('Change…', () => {
    const ONE = [
      { values: ['Kniha 1'], files: 12 },
      { values: ['A', 'B'], files: 2 },
    ]

    it('F2 on an item opens a box with the count of files, and Enter renames that value', async () => {
      const { button, onChange, onPick } = await mountChoices({ choices: ONE, change: true })
      button.click()
      await tick()
      const first = options().at(0)
      if (!first) throw new Error('no option')
      await press(first, 'F2')
      await tick()
      expect(document.body.textContent).toContain('Changes 12 files')
      const input = document.querySelector<HTMLInputElement>('#tag-choices-change')
      if (!input) throw new Error('no change box')
      input.value = 'Kniha jedna'
      input.dispatchEvent(new Event('input', { bubbles: true }))
      await press(input, 'Enter')
      expect(onChange).toHaveBeenCalledWith({ from: 'Kniha 1', to: 'Kniha jedna' })
      expect(onPick).not.toHaveBeenCalled()
    })

    it('Escape in the change box cancels it only, the list stays', async () => {
      const { button, onChange } = await mountChoices({ choices: ONE, change: true })
      button.click()
      await tick()
      await press(options()[0] as HTMLElement, 'F2')
      await tick()
      const input = document.querySelector<HTMLElement>('#tag-choices-change')
      if (!input) throw new Error('no change box')
      await press(input, 'Escape')
      await tick()
      expect(document.querySelector('#tag-choices-change')).toBeNull()
      expect(options()).toHaveLength(2)
      expect(onChange).not.toHaveBeenCalled()
    })

    it('an unchanged or empty text changes nothing, and a combination of values can’t be renamed', async () => {
      const { button, onChange } = await mountChoices({ choices: ONE, change: true })
      button.click()
      await tick()
      await press(options()[1] as HTMLElement, 'F2')
      await tick()
      expect(document.querySelector('#tag-choices-change')).toBeNull()
      await press(options()[0] as HTMLElement, 'F2')
      await tick()
      const input = document.querySelector<HTMLInputElement>('#tag-choices-change')
      if (!input) throw new Error('no change box')
      await press(input, 'Enter')
      expect(onChange).not.toHaveBeenCalled()
    })

    it('the Change… button works for the focused item, and is off for a combination', async () => {
      const { button } = await mountChoices({ choices: ONE, change: true })
      button.click()
      await tick()
      const change = () =>
        [...document.querySelectorAll<HTMLButtonElement>('button')].find((b) => b.textContent.trim() === 'Change…')
      expect(change()?.disabled).toBe(false)
      options()[1]?.focus()
      await tick()
      expect(change()?.disabled).toBe(true)
    })
  })
})
