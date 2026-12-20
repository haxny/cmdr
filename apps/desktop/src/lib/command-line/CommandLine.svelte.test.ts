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
    volumeKind: 'local',
  }
})

vi.mock('#lib/go-to-path/go-to-path.js', () => ({ goToPathReporting: mocks.goToPath }))
vi.mock('#lib/tauri-commands/index.js', () => ({ completeGoToPath: mocks.completeGoToPath }))
vi.mock('#lib/command-palette/palette-conditions.js', () => ({ paletteConditionHolds: () => true }))
vi.mock('#lib/file-explorer/pane/focused-pane-reads.js', () => ({
  getFocusedPanePath: () => '/Users/me/Projects',
  getFocusedPaneVolumeId: () => 'root',
}))
vi.mock('#lib/file-explorer/pane/volume/volume-capabilities.js', () => ({
  capabilitiesForPane: () => ({ kind: mocks.volumeKind }),
}))
vi.mock('@tauri-apps/api/path', () => ({ homeDir: () => Promise.resolve('/Users/me') }))
vi.mock('./command-line-history-store', async () => {
  const { createCommandLineHistory } = await import('./command-line-history')
  return {
    createPersistedCommandLineHistory: () => {
      const history = createCommandLineHistory(
        () => Promise.resolve(['cd /tmp', 'About Cmdr']),
        () => Promise.resolve(),
        () => {},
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

import { initShortcutDispatch, destroyShortcutDispatch } from '#lib/shortcuts/shortcut-dispatch.js'
import CommandLine from './CommandLine.svelte'
import {
  openCommandLine,
  isCommandLineOpen,
  isCommandLineFocused,
  resetCommandLineForTests,
} from './command-line-state.svelte'

const settle = async (ms = 0) => {
  await new Promise((r) => setTimeout(r, ms))
  await tick()
}

let target: HTMLElement
let component: ReturnType<typeof mount> | undefined
let origin: HTMLButtonElement
const onExecute = vi.fn<(commandId: string) => Promise<boolean>>()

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

function press(
  input: HTMLInputElement,
  key: string,
  mods: { metaKey?: boolean; altKey?: boolean; shiftKey?: boolean; isComposing?: boolean } = {},
) {
  const e = new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true, ...mods })
  input.dispatchEvent(e)
  flushSync()
  return e
}

const hint = () => target.querySelector('.hint')?.textContent.trim() ?? ''
const announced = () => target.querySelector('[data-live-announcer]')?.textContent.trim() ?? ''

import { beforeEach as beforeEachTest } from 'vitest'
import { withCapabilities, withPlatform } from '#lib/platform/test-platform.js'

beforeEachTest(() => {
  const restorePlatform = withPlatform('macos')
  const restoreCapabilities = withCapabilities('openTerminalHere')
  return () => {
    restoreCapabilities()
    restorePlatform()
  }
})

describe('CommandLine', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    onExecute.mockResolvedValue(true)
    mocks.goToPath.mockResolvedValue({ outcome: { kind: 'directory', path: '/tmp' }, navigated: true })
    mocks.volumeKind = 'local'
    resetCommandLineForTests()
    initShortcutDispatch()
  })

  afterEach(() => {
    destroyShortcutDispatch()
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
    expect(hint()).toBe('No Cmdr command matches.')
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
    const input = await setup()
    type(input, '  cd   /tmp ')
    press(input, 'Enter')
    await settle()
    expect(mocks.goToPath).toHaveBeenCalledWith(undefined, '/tmp')
    expect(mocks.push).toHaveBeenCalledWith('cd /tmp')
    expect(isCommandLineOpen()).toBe(false)
  })

  it('a cd that goes nowhere stays open with its text, says so, and is not remembered', async () => {
    mocks.goToPath.mockResolvedValue({ outcome: { kind: 'directory', path: '/nope' }, navigated: false })
    const input = await setup()
    type(input, 'cd /nope')
    press(input, 'Enter')
    await settle()
    expect(isCommandLineOpen()).toBe(true)
    expect(input.value).toBe('cd /nope')
    expect(hint()).toBe('Cmdr couldn’t go to that folder.')
    expect(mocks.push).not.toHaveBeenCalled()
  })

  it('a cd whose IPC throws keeps the line open with its text and says so, instead of staying silent', async () => {
    mocks.goToPath.mockRejectedValue(new Error('ipc down'))
    const input = await setup()
    type(input, 'cd /tmp')
    press(input, 'Enter')
    await settle()
    expect(isCommandLineOpen()).toBe(true)
    expect(input.value).toBe('cd /tmp')
    expect(hint()).toBe('Cmdr couldn’t go to that folder.')
    expect(mocks.push).not.toHaveBeenCalled()
  })

  it('a refused command keeps the line open with its text and says so', async () => {
    onExecute.mockResolvedValue(false)
    const input = await setup()
    type(input, 'About Cmdr')
    press(input, 'Enter')
    await settle()
    expect(isCommandLineOpen()).toBe(true)
    expect(input.value).toBe('About Cmdr')
    expect(hint()).toBe('That command isn’t available right now.')
    expect(mocks.push).not.toHaveBeenCalled()
  })

  it('running "Command line" from the line keeps it open and does nothing', async () => {
    const input = await setup()
    type(input, 'Command line')
    press(input, 'Enter')
    await settle()
    expect(onExecute).not.toHaveBeenCalled()
    expect(isCommandLineOpen()).toBe(true)
  })

  it('a slow cd that lands after the line was closed and reopened leaves the new line alone', async () => {
    let land: (report: unknown) => void = () => {}
    mocks.goToPath.mockReturnValue(
      new Promise((resolve) => {
        land = resolve
      }),
    )
    const input = await setup()
    type(input, 'cd /slow')
    press(input, 'Enter')
    press(input, 'Escape')
    openCommandLine()
    expect(isCommandLineOpen()).toBe(true)
    land({ outcome: { kind: 'directory', path: '/slow' }, navigated: true })
    await settle()
    expect(isCommandLineOpen()).toBe(true)
  })

  // An input method composes a candidate with these keys: they belong to it, not to the line.
  it.each(['Enter', 'Escape', 'Tab', 'ArrowUp', 'ArrowDown'])(
    '%s while composing is left to the input method',
    async (key) => {
      const input = await setup()
      type(input, 'cd wendang')
      const e = press(input, key, { isComposing: true })
      await settle()
      expect(e.defaultPrevented).toBe(false)
      expect(isCommandLineOpen()).toBe(true)
      expect(input.value).toBe('cd wendang')
      expect(mocks.goToPath).not.toHaveBeenCalled()
    },
  )

  it('the key that starts a composition (keyCode 229, isComposing not yet set) is left alone too', async () => {
    const input = await setup()
    type(input, 'cd wendang')
    const e = new KeyboardEvent('keydown', { key: 'Enter', keyCode: 229, bubbles: true, cancelable: true })
    input.dispatchEvent(e)
    await settle()
    expect(e.defaultPrevented).toBe(false)
    expect(mocks.goToPath).not.toHaveBeenCalled()
  })

  it('Tab on a pane that is not a local folder completes nothing and says so', async () => {
    mocks.volumeKind = 'sftp'
    const input = await setup()
    type(input, 'cd /srv/da')
    press(input, 'Tab')
    await settle(200)
    expect(mocks.completeGoToPath).not.toHaveBeenCalled()
    expect(hint()).toBe('Tab completion works on local folders.')
  })

  it('Tab on a mounted SMB share completes, since its folders are on the Mac', async () => {
    mocks.volumeKind = 'smb'
    mocks.completeGoToPath.mockResolvedValue({ status: 'ok', data: ['/Volumes/share/docs/'] })
    const input = await setup()
    type(input, 'cd /Volumes/share/d')
    press(input, 'Tab')
    await settle(200)
    expect(input.value).toBe('cd /Volumes/share/docs/')
  })

  // Defence in depth beside the focus flag: a bare F-key or Delete whose command is blocked over dialogs
  // never leaves the bar.
  it.each(['F5', 'F8', 'Delete'])('bare %s stays in the bar', async (key) => {
    const input = await setup()
    const reached = vi.fn()
    document.addEventListener('keydown', reached)
    press(input, key)
    document.removeEventListener('keydown', reached)
    expect(reached).not.toHaveBeenCalled()
  })

  // ⌘⌫ is "delete to line start" in a text field and Move to Trash in the file list: inside the bar it must
  // only edit text. The bar keeps every combo whose command a dialog would refuse; the page's dialog gate
  // counts the focused bar as in the way (`+page.svelte` § `dialogsOnScreen`), which covers the menu road.
  it.each([
    ['⌘⌫', { metaKey: true }],
    ['⌥⌘⌫', { metaKey: true, altKey: true }],
    ['⌥⌫', { altKey: true }],
  ])('%s edits the text and never reaches the file list', async (_name, mods) => {
    const input = await setup()
    const reached = vi.fn()
    document.addEventListener('keydown', reached)
    const e = press(input, 'Backspace', mods)
    document.removeEventListener('keydown', reached)
    expect(reached).not.toHaveBeenCalled()
    expect(e.defaultPrevented).toBe(false)
    expect(isCommandLineFocused()).toBe(true)
  })

  it.each([
    ['⌘↑', 'ArrowUp', { metaKey: true }],
    ['⌥↓', 'ArrowDown', { altKey: true }],
    ['⌘←', 'ArrowLeft', { metaKey: true }],
    ['⌥→', 'ArrowRight', { altKey: true }],
  ])('%s stays in the input', async (_name, key, mods) => {
    const input = await setup()
    const reached = vi.fn()
    document.addEventListener('keydown', reached)
    press(input, key, mods)
    document.removeEventListener('keydown', reached)
    expect(reached).not.toHaveBeenCalled()
  })

  // Settings runs over dialogs; ⌘A / ⌘C / ⌘V are the text-editing family, whose handlers edit the text.
  it.each([
    ['⌘,', ','],
    ['⌘A', 'a'],
    ['⌘C', 'c'],
    ['⌘V', 'v'],
  ])('%s goes on to the app', async (_name, key) => {
    const input = await setup()
    const reached = vi.fn()
    document.addEventListener('keydown', reached)
    press(input, key, { metaKey: true })
    document.removeEventListener('keydown', reached)
    expect(reached).toHaveBeenCalledOnce()
  })

  it('⌘L in the bar closes it', async () => {
    const input = await setup()
    press(input, 'l', { metaKey: true })
    expect(isCommandLineOpen()).toBe(false)
  })

  it('a Tab followed by typing within the debounce completes nothing', async () => {
    mocks.completeGoToPath.mockResolvedValue({ status: 'ok', data: ['/a/alpha/'] })
    const input = await setup()
    type(input, 'cd /a')
    press(input, 'Tab')
    type(input, 'cd /ab')
    await settle(200)
    expect(mocks.completeGoToPath).not.toHaveBeenCalled()
    expect(input.value).toBe('cd /ab')
  })

  it('a completion made while browsing history becomes the new draft', async () => {
    mocks.completeGoToPath.mockResolvedValue({ status: 'ok', data: ['/tmp/x/'] })
    const input = await setup()
    press(input, 'ArrowUp')
    expect(input.value).toBe('cd /tmp')
    press(input, 'Tab')
    await settle(200)
    expect(input.value).toBe('cd /tmp/x/')
    press(input, 'ArrowDown')
    expect(input.value).toBe('cd /tmp/x/')
    press(input, 'ArrowUp')
    expect(input.value).toBe('cd /tmp')
    press(input, 'ArrowDown')
    expect(input.value).toBe('cd /tmp/x/')
  })

  it('a command the dispatch refused is not remembered', async () => {
    onExecute.mockResolvedValue(false)
    const input = await setup()
    type(input, 'About Cmdr')
    press(input, 'Enter')
    await settle()
    expect(onExecute).toHaveBeenCalledWith('app.about')
    expect(mocks.push).not.toHaveBeenCalled()
  })

  it('the input is described by the hint, and a suggestion is said once typing pauses', async () => {
    const input = await setup()
    const hintId = input.getAttribute('aria-describedby')
    expect(hintId).toBeTruthy()
    expect(target.querySelector(`[id="${String(hintId)}"]`)?.classList.contains('hint')).toBe(true)
    type(input, 'abou')
    type(input, 'about')
    await settle(50)
    expect(announced()).toBe('')
    await settle(600)
    expect(announced()).toBe('Did you mean About Cmdr? Press Tab.')
  })
})
