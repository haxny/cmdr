/**
 * The one-line hint above the command line: what Enter will do, a suggestion to accept with Tab, why a
 * line was refused, or the folders a `cd` completion could mean. Pure, so the copy rules are testable.
 */
import type { ParsedLine } from './command-line'

export type CommandLineHint =
  | { kind: 'none' }
  | { kind: 'runs'; label: string }
  | { kind: 'suggest'; label: string }
  | { kind: 'shell' }
  | { kind: 'unknown' }
  | { kind: 'options'; text: string }
  | { kind: 'notice'; notice: CommandLineNotice }

/**
 * What the last Enter or Tab ran into, until the text changes: a command the dispatch refused, a `cd`
 * that went nowhere, or Tab on a pane whose folders aren't on this Mac.
 */
export type CommandLineNotice = 'commandRefused' | 'cdFailed' | 'notLocal'

/** Past this many characters the option list is cut with an ellipsis: the hint is one line. */
export const MAX_OPTIONS_LENGTH = 120

export interface HintInput {
  parsed: ParsedLine
  /** Enter was pressed on this exact text. A refusal shows only then, so typing isn't scolded mid-word. */
  submitted: boolean
  /** The candidates the last Tab found, when it found more than one. */
  options: readonly string[]
  notice?: CommandLineNotice
}

export function hintFor({ parsed, submitted, options, notice }: HintInput): CommandLineHint {
  if (notice) return { kind: 'notice', notice }
  if (options.length > 1) return { kind: 'options', text: formatOptions(options) }
  switch (parsed.kind) {
    case 'command':
      return { kind: 'runs', label: parsed.label }
    case 'refused':
      if (parsed.suggestion) return { kind: 'suggest', label: parsed.suggestion.label }
      if (!submitted) return { kind: 'none' }
      return parsed.reason === 'shell' ? { kind: 'shell' } : { kind: 'unknown' }
    case 'cd':
    case 'empty':
      return { kind: 'none' }
  }
}

/** A completion option's last segment, keeping its trailing `/`: `/a/alpha/` → `alpha/`. */
function lastSegment(option: string): string {
  const trimmed = option.endsWith('/') ? option.slice(0, -1) : option
  const name = trimmed.slice(trimmed.lastIndexOf('/') + 1)
  return option.endsWith('/') ? `${name}/` : name
}

export function formatOptions(options: readonly string[]): string {
  const text = options.map(lastSegment).join(' ')
  return text.length > MAX_OPTIONS_LENGTH ? `${text.slice(0, MAX_OPTIONS_LENGTH - 1)}…` : text
}
