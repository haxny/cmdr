/**
 * The kept (committed) filter's "Esc clears" hint comes from the house tooltip, never a native `title`
 * (`cmdr/no-title-attribute`): a native title never shows on keyboard focus and ignores the theme.
 */
import { describe, it, expect, afterEach, vi } from 'vitest'
import { mount, unmount, flushSync, tick } from 'svelte'
import TypeToJumpIndicator from './TypeToJumpIndicator.svelte'

let component: ReturnType<typeof mount> | undefined

afterEach(() => {
  if (component) void unmount(component)
  component = undefined
  document.body.innerHTML = ''
})

function render(committed: boolean): HTMLElement {
  const target = document.createElement('div')
  document.body.appendChild(target)
  component = mount(TypeToJumpIndicator, {
    target,
    props: { buffer: 'ab', visible: true, stale: false, kind: 'filter', committed },
  })
  flushSync()
  return target.querySelector('.type-to-jump-indicator') as HTMLElement
}

describe('TypeToJumpIndicator', () => {
  it('a committed filter carries no native title', () => {
    expect(render(true).hasAttribute('title')).toBe(false)
  })

  it('an editing filter carries no native title either', () => {
    expect(render(false).hasAttribute('title')).toBe(false)
  })
})

describe('the editable filter field', () => {
  async function mountField(buffer: string) {
    const onEdit = vi.fn()
    const onDone = vi.fn()
    const target = document.createElement('div')
    document.body.appendChild(target)
    mount(TypeToJumpIndicator, {
      target,
      props: { buffer, visible: true, stale: false, kind: 'filter', onEdit, onDone },
    })
    await tick()
    const input = target.querySelector('input')
    if (!input) throw new Error('no field')
    return { input, onEdit, onDone, target }
  }

  function key(input: HTMLInputElement, init: KeyboardEventInit): { reachedOutside: boolean; prevented: boolean } {
    let reachedOutside = false
    const listen = (): void => {
      reachedOutside = true
    }
    document.body.addEventListener('keydown', listen)
    const event = new KeyboardEvent('keydown', { bubbles: true, cancelable: true, ...init })
    input.dispatchEvent(event)
    document.body.removeEventListener('keydown', listen)
    return { reachedOutside, prevented: event.defaultPrevented }
  }

  it('holds focus with the caret at the end, and reports what is typed, * and a leading dash included', async () => {
    const { input, onEdit } = await mountField('ab')
    expect(document.activeElement).toBe(input)
    expect(input.selectionStart).toBe(2)
    input.value = '-*ab?'
    input.dispatchEvent(new Event('input', { bubbles: true }))
    expect(onEdit).toHaveBeenCalledWith('-*ab?')
  })

  it('keeps its editing keys from the pane, and lets ⌃S and F-keys through', async () => {
    const { input, onDone } = await mountField('ab')
    for (const init of [
      { key: 'ArrowLeft' },
      { key: '-' },
      { key: ' ' },
      { key: 'Backspace' },
      { key: 'a', metaKey: true },
    ]) {
      expect(key(input, init)).toEqual({ reachedOutside: false, prevented: false })
    }
    expect(key(input, { key: 's', code: 'KeyS', ctrlKey: true }).reachedOutside).toBe(true)
    expect(key(input, { key: 'F5' }).reachedOutside).toBe(true)
    expect(onDone).not.toHaveBeenCalled()
  })

  it('is left with Enter, Escape, Tab or an up or down arrow', async () => {
    const { input, onDone } = await mountField('ab')
    for (const name of ['Enter', 'Escape', 'Tab', 'ArrowUp', 'ArrowDown']) {
      expect(key(input, { key: name })).toEqual({ reachedOutside: false, prevented: true })
    }
    expect(onDone).toHaveBeenCalledTimes(5)
  })
})
