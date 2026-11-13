import { describe, it, expect, vi, beforeEach } from 'vitest'

vi.mock('./command-line-history-store', () => ({
  createPersistedCommandLineHistory: () => ({ init: () => Promise.reject(new Error('no backend')) }),
}))

import { registerFocusHome } from '#lib/ui/focus-restore.js'
import {
  closeCommandLine,
  commandLineHistoryReady,
  getCommandLineFocusRequest,
  isCommandLineOpen,
  openCommandLine,
  promptPath,
  resetCommandLineForTests,
} from './command-line-state.svelte'

describe('command line state', () => {
  beforeEach(() => {
    resetCommandLineForTests()
  })

  it('opens, asks for focus again on a second open, and closes', () => {
    openCommandLine()
    openCommandLine()
    expect(isCommandLineOpen()).toBe(true)
    expect(getCommandLineFocusRequest()).toBe(2)
    closeCommandLine()
    expect(isCommandLineOpen()).toBe(false)
  })

  // Opened from a palette row: focus was in the palette input, which is gone by the time Esc closes the line.
  it('puts focus home when the element it opened from is gone', () => {
    const refocus = vi.fn()
    const unregister = registerFocusHome({ root: () => undefined, refocus })
    const opener = document.createElement('input')
    document.body.appendChild(opener)
    opener.focus()
    openCommandLine()
    opener.remove()
    closeCommandLine()
    expect(refocus).toHaveBeenCalledOnce()
    unregister()
  })

  it('puts focus home when nothing was focused at open', () => {
    const refocus = vi.fn()
    const unregister = registerFocusHome({ root: () => undefined, refocus })
    ;(document.activeElement as HTMLElement | null)?.blur()
    openCommandLine()
    closeCommandLine()
    expect(refocus).toHaveBeenCalledOnce()
    unregister()
  })

  it('a history that cannot load still settles', async () => {
    await expect(commandLineHistoryReady()).resolves.toBeUndefined()
  })
})

describe('promptPath', () => {
  it('shortens home to ~', () => {
    expect(promptPath('/Users/me', '/Users/me')).toBe('~')
    expect(promptPath('/Users/me/x', '/Users/me/')).toBe('~/x')
    expect(promptPath('/Users/meow', '/Users/me')).toBe('/Users/meow')
    expect(promptPath('/tmp', undefined)).toBe('/tmp')
  })
})
