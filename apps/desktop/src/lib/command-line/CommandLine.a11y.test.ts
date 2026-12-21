/**
 * Tier 3 a11y tests for `CommandLine.svelte`: the input has a name, and the hint is a polite live region.
 */
import { describe, it, expect, vi } from 'vitest'
import { mount, tick } from 'svelte'
import { expectNoA11yViolations } from '#lib/test-a11y.js'

vi.mock('#lib/go-to-path/go-to-path.js', () => ({ goToPathReporting: vi.fn() }))
vi.mock('#lib/tauri-commands/index.js', () => ({ completeGoToPath: vi.fn() }))
vi.mock('#lib/command-palette/palette-conditions.js', () => ({ paletteConditionHolds: () => true }))
vi.mock('#lib/file-explorer/pane/focused-pane-reads.js', () => ({
  getFocusedPanePath: () => '/tmp',
  getFocusedPaneVolumeId: () => 'root',
}))
vi.mock('#lib/file-explorer/pane/volume/volume-capabilities.js', () => ({
  capabilitiesForPane: () => ({ kind: 'local' }),
}))
vi.mock('@tauri-apps/api/path', () => ({ homeDir: () => Promise.resolve('/Users/me') }))
vi.mock('./command-line-history-store', async () => {
  const { createCommandLineHistory } = await import('./command-line-history')
  return {
    createPersistedCommandLineHistory: () =>
      createCommandLineHistory(
        () => Promise.resolve([]),
        () => Promise.resolve(),
        () => {},
      ),
  }
})

import CommandLine from './CommandLine.svelte'
import { openCommandLine } from './command-line-state.svelte'

describe('CommandLine a11y', () => {
  it('labels the input, describes it with the hint, has a polite announcer, and has no violations', async () => {
    const target = document.createElement('div')
    document.body.appendChild(target)
    openCommandLine()
    mount(CommandLine, { target, props: { explorer: undefined, onExecute: () => Promise.resolve(true) } })
    await tick()
    await new Promise((r) => setTimeout(r, 0))
    await tick()
    const input = target.querySelector('input')
    expect(input?.getAttribute('aria-label')).toBe('Command line')
    const hint = target.querySelector(`[id="${String(input?.getAttribute('aria-describedby'))}"]`)
    expect(hint?.classList.contains('hint')).toBe(true)
    expect(target.querySelector('[data-live-announcer][aria-live="polite"]')).not.toBeNull()
    await expectNoA11yViolations(target)
  })
})
