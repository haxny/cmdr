/**
 * Pure key predicates for the type-to-jump intercept. Shared by
 * `DualPaneExplorer.handleKeyDown` (the DOM keydown path) and `routePanelKey`
 * (the Quick Look panel-forwarded path) so the two intercepts stay byte-identical
 * — landmine L9 (the panel mirror must match the main intercept). Factoring them
 * here avoids the copy that would let the two drift.
 *
 * These predicates deliberately stay hand-rolled rather than resolving through the
 * command registry: type-to-jump matches a CLASS of keys (any printable character),
 * not a combo. They're already exact in the way that matters — every one bails on
 * ⌘/⌃/⌥, so no modifier combo can be swallowed as typing.
 */

/**
 * True if a letter or digit in ANY script (Cyrillic, Greek, CJK, …) with no
 * command-modifier. Named keys (`Enter`, `Dead`, `F5`) are words, so they never
 * match the one-character pattern. A Latin-only test here once left every
 * non-Latin layout unable to jump or filter (cmdr-reports#56).
 */
export function isTypeToJumpChar(e: KeyboardEvent): boolean {
  if (e.metaKey || e.ctrlKey || e.altKey) return false
  return /^[\p{L}\p{N}]$/u.test(e.key)
}

/**
 * True for ANY single printable character with no command-modifier (Shift is
 * allowed). Superset of `isTypeToJumpChar` that also covers punctuation, space,
 * etc. Used ONLY while a jump is already active (buffer non-empty): once you're
 * typing a name, every printable key extends the buffer instead of triggering a
 * single-char command like `-` (deselect) or Space (toggle selection). After the
 * buffer-reset timeout the buffer empties, so a lone `-` becomes a command again.
 */
export function isPrintableJumpContinuation(e: KeyboardEvent): boolean {
  if (e.metaKey || e.ctrlKey || e.altKey) return false
  return e.key.length === 1
}

/** Keys that should clear an in-flight type-to-jump buffer (then fall through). */
export function isTypeToJumpResetKey(e: KeyboardEvent): boolean {
  switch (e.key) {
    case 'Escape':
    case 'Enter':
    case 'Tab':
    case 'Backspace':
    case 'ArrowUp':
    case 'ArrowDown':
    case 'ArrowLeft':
    case 'ArrowRight':
    case 'PageUp':
    case 'PageDown':
    case 'Home':
    case 'End':
      return true
    default:
      return false
  }
}

/** The slice of a pane the typing intercept drives. `FilePaneAPI` satisfies it. */
export interface TypingKeyTarget {
  isRenaming(): boolean
  isJumpActive(): boolean
  handleJumpKeystroke(char: string): void
  clearJumpState(): void
  /** True when typing in this pane narrows the list (the `filter` mode) instead of jumping. */
  isQuickFilterMode(): boolean
  /** True while the quick filter holds a pattern. */
  isQuickFilterActive(): boolean
  appendQuickFilter(char: string): void
  /** Drops the last character of the pattern (clearing it when that was the last one). */
  backspaceQuickFilter(): void
  clearQuickFilter(): void
  /** True while the pattern is kept (first Esc): the list stays filtered but typing no longer edits it. */
  isQuickFilterCommitted(): boolean
  /** First Esc on an active pattern: keep the filtered list, stop taking input. */
  commitQuickFilter(): void
  /** Re-opens a committed pattern for editing. */
  uncommitQuickFilter(): void
}

/**
 * Whether plain typing narrows the list, per the `fileExplorer.typeToJump.mode` setting. The
 * network views have no backend listing to filter, so there typing always jumps.
 */
export function typingFilters(mode: 'filter' | 'jump', isNetworkView: boolean): boolean {
  return mode === 'filter' && !isNetworkView
}

/**
 * THE typing intercept, shared by `key-dispatch.ts` (the DOM keydown path) and
 * `pane-commands.ts` `routePanelKey` (the Quick Look panel path), so the two
 * can't drift (landmine L9). Returns true when it consumed the key; on false the
 * caller hands the key to the pane's own handler.
 *
 * Jump mode: letters/digits (and, mid-jump, any printable) feed the buffer;
 * reset keys clear it and fall through.
 *
 * Filter mode (Total Commander's quick filter): letters/digits start the
 * pattern and, once it's active, any printable extends it. Backspace edits it
 * and Esc COMMITS it (the list stays filtered), both consumed while a pattern is
 * active, so Backspace only goes to the parent folder once the filter is empty.
 * While committed, Esc clears, a letter/digit or Backspace re-opens editing, and
 * everything else (Space, `+`, `-`) falls through to its normal command, so Space
 * selects in the filtered list. Arrows, Enter, and the rest
 * fall through and leave the filter alone: you navigate within the filtered list.
 *
 * A ⌃S session (`quick-filter-session.svelte.ts`) takes this same Filter route on both of its
 * kinds, even with an empty pattern: `isQuickFilterMode` and `isQuickFilterActive` say yes, and
 * the session sends the pattern's edits to whichever controller is on.
 */
export function routeTypingKey(pane: TypingKeyTarget, e: KeyboardEvent): boolean {
  if (pane.isRenaming()) return false
  if (pane.isQuickFilterMode()) return routeFilterKey(pane, e)

  if (isTypeToJumpChar(e) || (pane.isJumpActive() && isPrintableJumpContinuation(e))) {
    pane.handleJumpKeystroke(e.key)
    return true
  }
  if (isTypeToJumpResetKey(e)) {
    pane.clearJumpState()
    // Fall through; Enter/arrows/Backspace/ESC keep their existing meaning.
  }
  return false
}

/** `routeTypingKey` in Filter mode: what extends, edits, commits, or clears the pattern. */
function routeFilterKey(pane: TypingKeyTarget, e: KeyboardEvent): boolean {
  const active = pane.isQuickFilterActive()
  if (active && pane.isQuickFilterCommitted()) return routeCommittedFilterKey(pane, e)
  if (isTypeToJumpChar(e) || (active && isPrintableJumpContinuation(e))) {
    pane.appendQuickFilter(e.key)
    return true
  }
  if (!active || e.metaKey || e.ctrlKey || e.altKey) return false
  if (e.key === 'Backspace') {
    pane.backspaceQuickFilter()
    return true
  }
  if (e.key === 'Escape') {
    pane.commitQuickFilter()
    return true
  }
  return false
}

/** The committed pattern: Esc clears, letters and Backspace re-open it, the rest isn't ours. */
function routeCommittedFilterKey(pane: TypingKeyTarget, e: KeyboardEvent): boolean {
  if (e.metaKey || e.ctrlKey || e.altKey) return false
  if (e.key === 'Escape') {
    pane.clearQuickFilter()
    return true
  }
  if (isTypeToJumpChar(e)) {
    pane.uncommitQuickFilter()
    pane.appendQuickFilter(e.key)
    return true
  }
  if (e.key === 'Backspace') {
    pane.uncommitQuickFilter()
    pane.backspaceQuickFilter()
    return true
  }
  return false
}
