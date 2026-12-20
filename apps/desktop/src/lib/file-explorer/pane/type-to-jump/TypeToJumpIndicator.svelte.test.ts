/**
 * The kept (committed) filter's "Esc clears" hint comes from the house tooltip, never a native `title`
 * (`cmdr/no-title-attribute`): a native title never shows on keyboard focus and ignores the theme.
 */
import { describe, it, expect, afterEach } from 'vitest'
import { mount, unmount, flushSync } from 'svelte'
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
