/**
 * The file-name patterns the user last took in the Tags window's From file name panel, newest first, at most ten,
 * remembered across sheets and restarts in `app-status.json` (`app-status-tag-store.ts` validates them on load).
 */
import { TAG_NAME_PATTERNS_MAX, loadTagNamePatterns, saveTagNamePatterns } from '#lib/app-status-tag-store.js'
import type { NamePattern } from '#lib/ipc/bindings.js'

/** What the panel opens with when nothing was taken before. */
export const DEFAULT_NAME_PATTERN: NamePattern = { kind: 'format', pattern: '%track% %title%' }

/** The regular-expression sample the box shows in regex mode while no regex was taken before. */
export const DEFAULT_REGEX_PATTERN: NamePattern = { kind: 'regex', pattern: '(?<track>\\d+) (?<title>.+)' }

/** The pattern the panel opens with: the last one taken, else `%track% %title%`. */
export function firstPattern(history: readonly NamePattern[]): NamePattern {
  return history[0] ?? DEFAULT_NAME_PATTERN
}

/** The pattern to show when the mode is switched to `kind`: the last one taken in that mode, else its sample. */
export function patternForMode(history: readonly NamePattern[], kind: NamePattern['kind']): NamePattern {
  return (
    history.find((entry) => entry.kind === kind) ?? (kind === 'regex' ? DEFAULT_REGEX_PATTERN : DEFAULT_NAME_PATTERN)
  )
}

export function loadNamePatterns(): Promise<NamePattern[]> {
  return loadTagNamePatterns()
}

/** `history` with `pattern` in front: a repeat (same mode and text) moves up instead of being listed twice. */
export function withPattern(history: readonly NamePattern[], pattern: NamePattern): NamePattern[] {
  const others = history.filter((entry) => entry.kind !== pattern.kind || entry.pattern !== pattern.pattern)
  return [pattern, ...others].slice(0, TAG_NAME_PATTERNS_MAX)
}

/** Remembers `pattern` after `history`; fire and forget. Returns the new list. */
export function rememberNamePattern(history: readonly NamePattern[], pattern: NamePattern): NamePattern[] {
  const next = withPattern(history, pattern)
  void saveTagNamePatterns(next)
  return next
}
