/**
 * Tier 3 a11y tests for `CommandLine.svelte`: the input has a name, and the hint is a polite live region.
 */
import { describe, it, expect, vi } from 'vitest'
import { mount, tick } from 'svelte'
import { expectNoA11yViolations } from '#lib/test-a11y.js'

vi.mock('#lib/go-to-path/go-to-path.js', () => ({ goToPath: vi.fn() }))
vi.mock('#lib/tauri-commands/index.js', () => ({ completeGoToPath: vi.fn() }))
vi.mock('#lib/command-palette/palette-conditions.js', () => ({ paletteConditionHolds: () => true }))
vi.mock('#lib/file-explorer/pane/focused-pane-reads.js', () => ({ getFocusedPanePath: () => '/tmp' }))
vi.mock('@tauri-apps/api/path', () => ({ homeDir: () => Promise.resolve('/Users/me') }))
vi.mock('./command-line-history-store', async () => {
  const { createCommandLineHistory } = await import('./command-line-history')
  return {
    createPersistedCommandLineHistory: () =>
      createCommandLineHistory(
        () => Promise.resolve([]),
        () => Promise.resolve(),
      ),
  }
})

import CommandLine from './CommandLine.svelte'
import { openCommandLine } from './command-line-state.svelte'

describe('CommandLine a11y', () => {
  it('labels the input, announces the hint politely, and has no violations', async () => {
    const target = document.createElement('div')
    document.body.appendChild(target)
    openCommandLine()
    mount(CommandLine, { target, props: { explorer: undefined, onExecute: () => {} } })
    await tick()
    await new Promise((r) => setTimeout(r, 0))
    await tick()
    const input = target.querySelector('input')
    expect(input?.getAttribute('aria-label')).toBe('Command line')
    expect(target.querySelector('[aria-live="polite"]')).not.toBeNull()
    await expectNoA11yViolations(target)
  })
})
