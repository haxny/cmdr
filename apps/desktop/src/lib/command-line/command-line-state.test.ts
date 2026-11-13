import { describe, it, expect, vi, beforeEach } from 'vitest'

vi.mock('./command-line-history-store', () => ({
  createPersistedCommandLineHistory: () => ({ init: () => Promise.reject(new Error('no backend')) }),
}))

import { registerFocusHome } from '#lib/ui/focus-restore.js'
import {
  closeCommandLine,
  commandLineHistoryReady,
  getCommandLineFocusRequest,
  getCommandLineGeneration,
  isCommandLineOpen,
  leaveCommandLineFor,
  setCommandLineFocused,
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

  it('a close for an earlier opening leaves a reopened line alone', () => {
    openCommandLine()
    const first = getCommandLineGeneration()
    closeCommandLine()
    openCommandLine()
    closeCommandLine(first)
    expect(isCommandLineOpen()).toBe(true)
    closeCommandLine(getCommandLineGeneration())
    expect(isCommandLineOpen()).toBe(false)
  })

  // An F-key bar click keeps DOM focus in the line (the bar's mousedown prevents it), so the click's
  // command would meet the focused bar in the dialog gate. A pointer road means the user left the line.
  it('a click on the F-key bar (explorer road) or a mouse button closes a focused line first', () => {
    openCommandLine()
    setCommandLineFocused(true)
    leaveCommandLineFor('explorer')
    expect(isCommandLineOpen()).toBe(false)

    openCommandLine()
    setCommandLineFocused(true)
    leaveCommandLineFor('mouse')
    expect(isCommandLineOpen()).toBe(false)
  })

  it('a keystroke or menu accelerator leaves the focused line open (the gate still holds it)', () => {
    openCommandLine()
    setCommandLineFocused(true)
    leaveCommandLineFor('keyboard')
    leaveCommandLineFor('menu')
    expect(isCommandLineOpen()).toBe(true)
  })

  it('a click while the line is open but unfocused leaves it be', () => {
    openCommandLine()
    leaveCommandLineFor('explorer')
    expect(isCommandLineOpen()).toBe(true)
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
