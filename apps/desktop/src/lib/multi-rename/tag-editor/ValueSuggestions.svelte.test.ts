/**
 * The suggestion list under the value editor: its options, the highlighted one, and a click that picks.
 */
import { describe, expect, it, vi } from 'vitest'
import { mount, unmount } from 'svelte'
import ValueSuggestions from './ValueSuggestions.svelte'

function render(active: number | null, onPick = vi.fn()): { root: HTMLElement; stop: () => void } {
  const root = document.createElement('div')
  document.body.appendChild(root)
  const component = mount(ValueSuggestions, {
    target: root,
    props: { items: ['Anna', 'Bob'], active, listId: 'L', onPick },
  })
  return { root, stop: () => void unmount(component) }
}

describe('ValueSuggestions', () => {
  it('lists each value as an option with an id the box can point at', () => {
    const { root, stop } = render(null)
    const options = [...root.querySelectorAll('[role="option"]')]
    expect(options.map((o) => o.textContent.trim())).toEqual(['Anna', 'Bob'])
    expect(options.map((o) => o.id)).toEqual(['L-0', 'L-1'])
    expect(options.every((o) => o.getAttribute('aria-selected') === 'false')).toBe(true)
    stop()
  })

  it('marks the highlighted entry', () => {
    const { root, stop } = render(1)
    expect(root.querySelector('#L-1')?.getAttribute('aria-selected')).toBe('true')
    expect(root.querySelector('#L-0')?.getAttribute('aria-selected')).toBe('false')
    stop()
  })

  it('a click picks the value, and the mouse press never takes focus off the box', () => {
    const onPick = vi.fn()
    const { root, stop } = render(null, onPick)
    const press = new MouseEvent('mousedown', { bubbles: true, cancelable: true })
    root.querySelector('#L-0')?.dispatchEvent(press)
    expect(press.defaultPrevented).toBe(true)
    root.querySelector<HTMLElement>('#L-1')?.click()
    expect(onPick).toHaveBeenCalledWith('Bob')
    stop()
  })
})
