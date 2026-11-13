import { describe, it, expect, vi, beforeEach } from 'vitest'

vi.mock('./command-line-history-store', () => ({
  createPersistedCommandLineHistory: () => ({ init: () => Promise.reject(new Error('no backend')) }),
}))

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
