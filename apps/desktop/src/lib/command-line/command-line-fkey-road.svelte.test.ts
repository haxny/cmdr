/**
 * The F-key bar click road while the command line has focus. The bar's mousedown keeps DOM focus in the
 * line's input, so the click's command would meet the focused line in the dialog gate and do nothing.
 * The page's gesture dispatchers call `leaveCommandLineFor(source)` first; this wires the same call to
 * the real F-key bar and checks the line is closed and unfocused by the time the command runs.
 */
import { describe, it, expect, vi, beforeEach } from 'vitest'
import { mount, flushSync } from 'svelte'

vi.mock('./command-line-history-store', () => ({
  createPersistedCommandLineHistory: () => ({ init: () => Promise.resolve() }),
}))
vi.mock('@tauri-apps/plugin-store', () => ({
  load: vi.fn(() =>
    Promise.resolve({
      get: vi.fn(() => Promise.resolve(undefined)),
      set: vi.fn(() => Promise.resolve()),
      save: vi.fn(() => Promise.resolve()),
      keys: vi.fn(() => Promise.resolve([])),
      delete: vi.fn(() => Promise.resolve()),
    }),
  ),
}))

import FunctionKeyBar from '#lib/file-explorer/pane/chrome/FunctionKeyBar.svelte'
import type { CommandId } from '#lib/commands/index.js'
import {
  isCommandLineFocused,
  isCommandLineOpen,
  leaveCommandLineFor,
  openCommandLine,
  resetCommandLineForTests,
  setCommandLineFocused,
} from './command-line-state.svelte'

describe('F-key bar click with the command line focused', () => {
  beforeEach(() => {
    resetCommandLineForTests()
    document.body.innerHTML = ''
  })

  it('closes the line before the command runs, so the gate lets the click through', () => {
    const lineInput = document.createElement('input')
    document.body.appendChild(lineInput)
    lineInput.focus()
    openCommandLine()
    setCommandLineFocused(true)

    const seen: { id: CommandId; open: boolean; focused: boolean }[] = []
    const target = document.createElement('div')
    document.body.appendChild(target)
    mount(FunctionKeyBar, {
      target,
      props: {
        visible: true,
        // What `+page.svelte`'s explorer-road dispatcher does before it dispatches.
        onCommand: (id: CommandId) => {
          leaveCommandLineFor('explorer')
          seen.push({ id, open: isCommandLineOpen(), focused: isCommandLineFocused() })
        },
      },
    })
    flushSync()

    const button = target.querySelectorAll('button')[2]
    const down = new MouseEvent('mousedown', { bubbles: true, cancelable: true })
    button.dispatchEvent(down)
    // The bar keeps focus where it was: that's why the road has to leave the line.
    expect(down.defaultPrevented).toBe(true)
    button.click()

    expect(seen).toHaveLength(1)
    expect(seen[0].open).toBe(false)
    expect(seen[0].focused).toBe(false)
  })
})
