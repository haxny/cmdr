/**
 * Tests for `routeTypingKey`, the ONE typing intercept both key paths share.
 * They pin which keys each mode consumes and which fall through.
 */
import { describe, it, expect, vi } from 'vitest'
import { routeTypingKey, typingFilters, type TypingKeyTarget } from './type-to-jump-keys'

/** The target with its spies as plain `vi.fn()` properties (not `TypingKeyTarget` methods), so asserting on one isn't an unbound method. */
function pane(mode: 'jump' | 'filter', active = false, renaming = false, committed = false) {
  const target = {
    isRenaming: () => renaming,
    isJumpActive: () => active,
    handleJumpKeystroke: vi.fn(),
    clearJumpState: vi.fn(),
    isQuickFilterMode: () => mode === 'filter',
    isQuickFilterActive: () => active,
    appendQuickFilter: vi.fn(),
    backspaceQuickFilter: vi.fn(),
    clearQuickFilter: vi.fn(),
    isQuickFilterCommitted: () => committed,
    commitQuickFilter: vi.fn(),
    uncommitQuickFilter: vi.fn(),
  } satisfies TypingKeyTarget
  return target
}

const key = (k: string, mods: KeyboardEventInit = {}) => new KeyboardEvent('keydown', { key: k, ...mods })

describe('typingFilters', () => {
  it('follows the setting in a folder', () => {
    expect(typingFilters('filter', false)).toBe(true)
    expect(typingFilters('jump', false)).toBe(false)
  })

  it('falls back to jump in the network views, which have nothing to filter', () => {
    expect(typingFilters('filter', true)).toBe(false)
    expect(typingFilters('jump', true)).toBe(false)
  })
})

describe('routeTypingKey in filter mode', () => {
  it('starts the filter on a letter or digit', () => {
    const p = pane('filter')
    expect(routeTypingKey(p, key('a'))).toBe(true)
    expect(p.appendQuickFilter).toHaveBeenCalledWith('a')
  })

  // Regression anchor: cmdr-reports#56, a Russian layout couldn't start the filter at all.
  it('starts the filter on a letter or digit from any script', () => {
    for (const k of ['ф', 'Ж', 'й', 'ё', 'é', 'ß', 'α', 'あ', '中', '٣']) {
      const p = pane('filter')
      expect(routeTypingKey(p, key(k))).toBe(true)
      expect(p.appendQuickFilter).toHaveBeenCalledWith(k)
    }
  })

  it('leaves punctuation, Backspace, and Esc alone while no filter is on', () => {
    const p = pane('filter')
    expect(routeTypingKey(p, key('-'))).toBe(false)
    expect(routeTypingKey(p, key('Backspace'))).toBe(false)
    expect(routeTypingKey(p, key('Escape'))).toBe(false)
  })

  it('extends an active filter with any printable and edits with Backspace', () => {
    const p = pane('filter', true)
    expect(routeTypingKey(p, key('.'))).toBe(true)
    expect(p.appendQuickFilter).toHaveBeenCalledWith('.')
    expect(routeTypingKey(p, key('Backspace'))).toBe(true)
    expect(p.backspaceQuickFilter).toHaveBeenCalled()
  })

  it('Esc on an active uncommitted filter commits and consumes', () => {
    const p = pane('filter', true)
    expect(routeTypingKey(p, key('Escape'))).toBe(true)
    expect(p.commitQuickFilter).toHaveBeenCalledTimes(1)
    expect(p.clearQuickFilter).not.toHaveBeenCalled()
  })

  it('Space on an active uncommitted filter still appends', () => {
    const p = pane('filter', true)
    expect(routeTypingKey(p, key(' '))).toBe(true)
    expect(p.appendQuickFilter).toHaveBeenCalledWith(' ')
  })

  describe('committed', () => {
    it('Esc clears', () => {
      const p = pane('filter', true, false, true)
      expect(routeTypingKey(p, key('Escape'))).toBe(true)
      expect(p.clearQuickFilter).toHaveBeenCalled()
      expect(p.commitQuickFilter).not.toHaveBeenCalled()
    })

    it('Space falls through so it selects', () => {
      const p = pane('filter', true, false, true)
      expect(routeTypingKey(p, key(' '))).toBe(false)
      expect(p.appendQuickFilter).not.toHaveBeenCalled()
    })

    it('a letter uncommits, then appends', () => {
      const p = pane('filter', true, false, true)
      expect(routeTypingKey(p, key('a'))).toBe(true)
      expect(p.uncommitQuickFilter).toHaveBeenCalledTimes(1)
      expect(p.appendQuickFilter).toHaveBeenCalledWith('a')
      expect(p.uncommitQuickFilter.mock.invocationCallOrder[0]).toBeLessThan(
        p.appendQuickFilter.mock.invocationCallOrder[0],
      )
    })

    it('Backspace uncommits, then backspaces', () => {
      const p = pane('filter', true, false, true)
      expect(routeTypingKey(p, key('Backspace'))).toBe(true)
      expect(p.uncommitQuickFilter).toHaveBeenCalledTimes(1)
      expect(p.backspaceQuickFilter).toHaveBeenCalledTimes(1)
      expect(p.uncommitQuickFilter.mock.invocationCallOrder[0]).toBeLessThan(
        p.backspaceQuickFilter.mock.invocationCallOrder[0],
      )
    })

    it('+ and - fall through', () => {
      const p = pane('filter', true, false, true)
      expect(routeTypingKey(p, key('+'))).toBe(false)
      expect(routeTypingKey(p, key('-'))).toBe(false)
      expect(p.appendQuickFilter).not.toHaveBeenCalled()
    })
  })

  it('lets navigation keys through and keeps the filter', () => {
    const p = pane('filter', true)
    for (const k of ['ArrowDown', 'Enter', 'Tab', 'PageDown', 'Home']) {
      expect(routeTypingKey(p, key(k))).toBe(false)
    }
    expect(p.clearQuickFilter).not.toHaveBeenCalled()
    expect(p.clearJumpState).not.toHaveBeenCalled()
  })

  it('never swallows a command combo', () => {
    const p = pane('filter', true)
    expect(routeTypingKey(p, key('a', { metaKey: true }))).toBe(false)
    expect(routeTypingKey(p, key('Backspace', { metaKey: true }))).toBe(false)
  })

  it('stands aside while renaming', () => {
    expect(routeTypingKey(pane('filter', false, true), key('a'))).toBe(false)
  })
})

describe('routeTypingKey in jump mode', () => {
  it('feeds the jump buffer and clears it on a reset key', () => {
    const p = pane('jump')
    expect(routeTypingKey(p, key('a'))).toBe(true)
    expect(p.handleJumpKeystroke).toHaveBeenCalledWith('a')
    expect(routeTypingKey(p, key('ArrowDown'))).toBe(false)
    expect(p.clearJumpState).toHaveBeenCalled()
    expect(p.appendQuickFilter).not.toHaveBeenCalled()
  })

  it('starts a jump on a non-Latin letter, and still leaves punctuation to its command', () => {
    const p = pane('jump')
    expect(routeTypingKey(p, key('д'))).toBe(true)
    expect(p.handleJumpKeystroke).toHaveBeenCalledWith('д')
    expect(routeTypingKey(p, key('-'))).toBe(false)
    expect(routeTypingKey(p, key(' '))).toBe(false)
  })
})
