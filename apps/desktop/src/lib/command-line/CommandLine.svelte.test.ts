/**
 * The command line bar: Esc closes and gives focus back, ↑/↓ walk history, Tab completes a `cd` path
 * (debounced, one completion at a time) or fills a suggestion, Enter runs only an exact command, and
 * history only ever gets what ran.
 */
import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'
import { mount, unmount, tick, flushSync } from 'svelte'

const mocks = vi.hoisted(() => {
  // The registry reads the platform at import: on macOS `file.openTerminalHere` is F9.
  vi.stubGlobal('navigator', { userAgent: 'Mozilla/5.0 (Macintosh; Intel Mac OS X)' })
  return {
    goToPath: vi.fn(),
    completeGoToPath: vi.fn(),
    push: vi.fn(),
  }
})

vi.mock('#lib/go-to-path/go-to-path.js', () => ({ goToPath: mocks.goToPath }))
vi.mock('#lib/tauri-commands/index.js', () => ({ completeGoToPath: mocks.completeGoToPath }))
vi.mock('#lib/command-palette/palette-conditions.js', () => ({ paletteConditionHolds: () => true }))
vi.mock('#lib/file-explorer/pane/focused-pane-reads.js', () => ({ getFocusedPanePath: () => '/Users/me/Projects' }))
vi.mock('@tauri-apps/api/path', () => ({ homeDir: () => Promise.resolve('/Users/me') }))
vi.mock('./command-line-history-store', async () => {
  const { createCommandLineHistory } = await import('./command-line-history')
  return {
    createPersistedCommandLineHistory: () => {
      const history = createCommandLineHistory(
        () => Promise.resolve(['cd /tmp', 'About Cmdr']),
        () => Promise.resolve(),
      )
      const push = history.push.bind(history)
      return {
        ...history,
        push: (text: string) => {
          mocks.push(text)
          push(text)
        },
      }
    },
  }
})

import CommandLine from './CommandLine.svelte'
import { openCommandLine, isCommandLineOpen, resetCommandLineForTests } from './command-line-state.svelte'

const settle = async (ms = 0) => {
  await new Promise((r) => setTimeout(r, ms))
  await tick()
}

let target: HTMLElement
let component: ReturnType<typeof mount> | undefined
let origin: HTMLButtonElement
const onExecute = vi.fn()

async function setup() {
  origin = document.createElement('button')
  document.body.appendChild(origin)
  origin.focus()
  openCommandLine()
  target = document.createElement('div')
  document.body.appendChild(target)
  component = mount(CommandLine, { target, props: { explorer: undefined, onExecute } })
  await settle()
  return target.querySelector('input') as HTMLInputElement
}

function type(input: HTMLInputElement, text: string) {
  input.value = text
  input.dispatchEvent(new Event('input', { bubbles: true }))
  flushSync()
}

function press(input: HTMLInputElement, key: string) {
  const e = new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true })
  input.dispatchEvent(e)
  flushSync()
  return e
}

const hint = () => target.querySelector('[aria-live="polite"]')?.textContent.trim() ?? ''

describe('CommandLine', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    resetCommandLineForTests()
  })

  afterEach(() => {
    if (component) void unmount(component)
    component = undefined
    document.body.innerHTML = ''
  })

  it('shows the focused pane path with ~ as the prompt and focuses the input', async () => {
    const input = await setup()
    expect(target.textContent).toContain('~/Projects>')
    expect(document.activeElement).toBe(input)
  })

  it('Esc closes and returns focus', async () => {
    const input = await setup()
    const e = press(input, 'Escape')
    expect(e.defaultPrevented).toBe(true)
    expect(isCommandLineOpen()).toBe(false)
    expect(document.activeElement).toBe(origin)
  })

  it('Up recalls last history entry, Down past the newest restores the draft', async () => {
    const input = await setup()
    type(input, 'draft')
    press(input, 'ArrowUp')
    expect(input.value).toBe('cd /tmp')
    press(input, 'ArrowUp')
    expect(input.value).toBe('About Cmdr')
    press(input, 'ArrowDown')
    expect(input.value).toBe('cd /tmp')
    press(input, 'ArrowDown')
    expect(input.value).toBe('draft')
  })

  it('Tab completes cd path', async () => {
    mocks.completeGoToPath.mockResolvedValue({ status: 'ok', data: ['~/Documents/'] })
    const input = await setup()
    type(input, 'cd ~/Doc')
    const e = press(input, 'Tab')
    expect(e.defaultPrevented).toBe(true)
    await settle(200)
    expect(mocks.completeGoToPath).toHaveBeenCalledWith('~/Doc', '/Users/me/Projects')
    expect(input.value).toBe('cd ~/Documents/')
  })

  it('lists several completion options in the hint', async () => {
    mocks.completeGoToPath.mockResolvedValue({ status: 'ok', data: ['/a/alpha/', '/a/alps/'] })
    const input = await setup()
    type(input, 'cd /a/a')
    press(input, 'Tab')
    await settle(200)
    expect(input.value).toBe('cd /a/alp')
    expect(hint()).toBe('alpha/ alps/')
  })

  it('a second Tab while a completion is in flight starts no other one', async () => {
    mocks.completeGoToPath.mockReturnValue(new Promise(() => {}))
    const input = await setup()
    type(input, 'cd /a')
    press(input, 'Tab')
    await settle(200)
    press(input, 'Tab')
    press(input, 'Tab')
    await settle(200)
    expect(mocks.completeGoToPath).toHaveBeenCalledOnce()
  })

  it('refused input shows the F9 hint and stays open', async () => {
    const input = await setup()
    type(input, 'sudo rm -rf /')
    press(input, 'Enter')
    await settle()
    expect(hint()).toBe('Cmdr doesn’t run shell commands. Open a terminal here with F9.')
    expect(isCommandLineOpen()).toBe(true)
    expect(mocks.push).not.toHaveBeenCalled()
  })

  it('unknown input says no command matches and is never pushed', async () => {
    const input = await setup()
    type(input, '/Users')
    press(input, 'Enter')
    await settle()
    expect(hint()).toBe('No Cmdr command matches')
    expect(mocks.goToPath).not.toHaveBeenCalled()
    expect(mocks.push).not.toHaveBeenCalled()
  })

  it('a fuzzy hit is only a suggestion: Enter does nothing, Tab fills it, then Enter runs it', async () => {
    const input = await setup()
    type(input, 'abou')
    expect(hint()).toBe('Did you mean About Cmdr? Press Tab.')
    press(input, 'Enter')
    await settle()
    expect(onExecute).not.toHaveBeenCalled()
    expect(mocks.push).not.toHaveBeenCalled()
    expect(hint()).toBe('Did you mean About Cmdr? Press Tab.')

    press(input, 'Tab')
    expect(input.value).toBe('About Cmdr')
    expect(hint()).toBe('Enter runs: About Cmdr')
    press(input, 'Enter')
    await settle()
    expect(onExecute).toHaveBeenCalledWith('app.about')
    expect(mocks.push).toHaveBeenCalledWith('About Cmdr')
    expect(isCommandLineOpen()).toBe(false)
  })

  it('cd runs through go to path, remembers the canonical line, and closes', async () => {
    mocks.goToPath.mockResolvedValue({ kind: 'directory', path: '/tmp' })
    const input = await setup()
    type(input, '  cd   /tmp ')
    press(input, 'Enter')
    await settle()
    expect(mocks.goToPath).toHaveBeenCalledWith(undefined, '/tmp')
    expect(mocks.push).toHaveBeenCalledWith('cd /tmp')
    expect(isCommandLineOpen()).toBe(false)
  })

  it('a cd that goes nowhere stays open and is not remembered', async () => {
    mocks.goToPath.mockResolvedValue({ kind: 'invalid', reason: 'x' })
    const input = await setup()
    type(input, 'cd /nope')
    press(input, 'Enter')
    await settle()
    expect(isCommandLineOpen()).toBe(true)
    expect(mocks.push).not.toHaveBeenCalled()
  })
})
