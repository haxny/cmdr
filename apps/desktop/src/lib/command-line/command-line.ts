/**
 * Pure logic of the command line under the panes: parse a typed line, run it, Tab-complete a `cd` path.
 *
 * The line accepts `cd [path]` and Cmdr commands by name or id, nothing else. No shell, ever:
 * a line that looks like a path or a program (`/Users`, `ls -la`) is refused, never navigated.
 */

import { completeGoToPath } from '#lib/tauri-commands/index.js'
import type { PaletteCondition } from '#lib/commands/index.js'
import { getPaletteCommands } from '#lib/commands/command-registry.js'
import { searchCommands } from '#lib/commands/fuzzy-search.js'
import type { ExplorerAPI } from '../../routes/(main)/explorer-api'

export type FoundCommand = { id: string; label: string }

export type ParsedLine =
  | { kind: 'empty' }
  | { kind: 'cd'; path: string }
  | { kind: 'command'; commandId: string; label: string }
  | { kind: 'refused'; reason: 'shell' | 'unknown'; suggestion?: FoundCommand }

/**
 * The palette's answer to "does this conditional command apply right now?" (`paletteConditionHolds` from
 * `#lib/command-palette/palette-conditions`). Required, so no lookup can forget it. Injected so tests stay pure.
 */
export type PaletteHolds = (condition: PaletteCondition) => boolean

/** A fuzzy query shorter than this gets no suggestion. */
const MIN_SUGGEST_LENGTH = 3

const SHELL_MARKERS = ['|', ';', '&&', '>', '`', '$(']
/** `cd`, `cd <path>`, and the no-space habits `cd..`, `cd/x`, `cd~/x`, `cd./x` (Total Commander, DOS). */
const CD_PATTERN = /^cd(?:\s+(.*)|([./~].*))?$/i
/** The text after `cd` that completion works on, with or without the space. */
const CD_COMPLETE_PATTERN = /^cd(?:\s+|(?=[./~]))(.*)$/is
/** A trailing "…" (or "..."), which labels that open more UI carry and a typed name may leave out. */
const TRAILING_ELLIPSIS = /\s*(?:…|\.\.\.)$/

function looksLikeShell(text: string): boolean {
  if (/^sudo(\s|$)/i.test(text)) return true
  return SHELL_MARKERS.some((marker) => text.includes(marker))
}

/** Path-shaped text is never a command name, whatever fuzzy matching would make of it. */
function looksLikePath(text: string): boolean {
  return /^[/~.]/.test(text) || text.includes('/')
}

/** Drops the quote a completed or hand-typed path may start with, and the matching one that may close it. */
function stripQuotes(path: string): string {
  const quote = path.at(0)
  if (quote !== '"' && quote !== "'") return path
  const inner = path.slice(1)
  return inner.endsWith(quote) ? inner.slice(0, -1) : inner
}

export function parseCommandLine(
  text: string,
  findCommand: (query: string) => FoundCommand | undefined,
  suggestCommand: (query: string) => FoundCommand | undefined = () => undefined,
): ParsedLine {
  const trimmed = text.trim()
  if (trimmed === '') return { kind: 'empty' }

  const cd = CD_PATTERN.exec(trimmed)
  if (cd) {
    const rest = (cd.at(1) ?? cd.at(2) ?? '').trim()
    const path = stripQuotes(rest)
    // `cd "` and `cd ""` name nothing: going home would be a surprise.
    if (rest !== '' && path === '') return { kind: 'refused', reason: 'unknown' }
    return { kind: 'cd', path }
  }

  if (looksLikeShell(trimmed)) return { kind: 'refused', reason: 'shell' }
  // An exact name runs even when it holds a `/` ("Pin / unpin server"); anything else path-shaped stops here.
  const found = findCommand(trimmed)
  if (found) return { kind: 'command', commandId: found.id, label: found.label }
  if (looksLikePath(trimmed)) return { kind: 'refused', reason: 'unknown' }

  const suggestion = suggestCommand(trimmed)
  return suggestion ? { kind: 'refused', reason: 'unknown', suggestion } : { kind: 'refused', reason: 'unknown' }
}

/**
 * The one command whose display name or id equals the query, ignoring case, among the palette's
 * commands. Nothing else runs: a fuzzy or prefix hit would execute a command the person didn't name.
 */
export function findCommandForLine(query: string, holds: PaletteHolds): FoundCommand | undefined {
  const typed = query.trim().toLowerCase()
  const needle = withoutEllipsis(typed)
  if (needle === '') return undefined
  const exact = getPaletteCommands(holds).find(
    (c) => withoutEllipsis(c.displayName.toLowerCase()) === needle || c.id.toLowerCase() === typed,
  )
  return exact ? { id: exact.id, label: exact.displayName } : undefined
}

/** "Go to folder…" and "Go to folder" (or "Go to folder...") name the same command. */
function withoutEllipsis(label: string): string {
  return label.replace(TRAILING_ELLIPSIS, '')
}

/** The top fuzzy hit for a refused line, to offer (never run). Needs three characters. */
export function suggestCommandForLine(query: string, holds: PaletteHolds): FoundCommand | undefined {
  const text = query.trim()
  if (text.length < MIN_SUGGEST_LENGTH || looksLikePath(text)) return undefined
  const top = searchCommands(text, [], holds).at(0)?.command
  return top ? { id: top.id, label: top.displayName } : undefined
}

/** What Tab puts in the line for a suggestion: its label, which Enter then runs as an exact match. */
export function acceptSuggestion(suggestion: FoundCommand): string {
  return suggestion.label
}

/**
 * The canonical text a run leaves in history: `cd <path>`, or the command's display name. Replaying it
 * never depends on fuzzy matching. Refused and empty lines have none.
 */
export function historyTextFor(parsed: ParsedLine): string | undefined {
  switch (parsed.kind) {
    case 'cd':
      if (parsed.path === '') return 'cd'
      return parsed.path.includes(' ') ? `cd "${parsed.path}"` : `cd ${parsed.path}`
    case 'command':
      return parsed.label
    case 'refused':
    case 'empty':
      return undefined
  }
}

export interface RunDeps {
  /** Jumps like ⌘G; resolves `true` only when the pane went there (`goToPathReporting`). */
  goToPath: (explorer: ExplorerAPI | undefined, input: string) => Promise<boolean>
  /** Runs the command; resolves `true` once it ran, `false` when the dispatch refused it. */
  execute: (id: string) => Promise<boolean>
  explorer: ExplorerAPI | undefined
}

/**
 * `'done'` closes the line; `'stay'` keeps it open (refused, empty, a `cd` that went nowhere, or a command
 * the dispatch refused).
 */
export async function runCommandLine(parsed: ParsedLine, deps: RunDeps): Promise<'done' | 'stay'> {
  switch (parsed.kind) {
    case 'cd': {
      const navigated = await deps.goToPath(deps.explorer, parsed.path === '' ? '~' : parsed.path)
      return navigated ? 'done' : 'stay'
    }
    case 'command':
      return (await deps.execute(parsed.commandId)) ? 'done' : 'stay'
    case 'refused':
    case 'empty':
      return 'stay'
  }
}

function commonPrefix(items: string[]): string {
  let prefix = items[0] ?? ''
  for (const item of items) {
    let i = 0
    while (i < prefix.length && i < item.length && prefix[i] === item[i]) i++
    prefix = prefix.slice(0, i)
  }
  return prefix
}

/** A path with a space goes after an opening `"`; it stays open so the person keeps typing inside it. */
function asCdText(path: string): string {
  return path.includes(' ') ? `cd "${path}` : `cd ${path}`
}

/**
 * Tab on a `cd` line. One match replaces the path, several extend it to their common prefix and are
 * returned as options, none leaves the text alone. Only the path part reaches the backend.
 */
export async function completeCd(
  text: string,
  baseDir: string,
  complete: typeof completeGoToPath,
): Promise<{ text: string; options: string[] }> {
  const unchanged = { text, options: [] as string[] }
  const match = CD_COMPLETE_PATTERN.exec(text) ?? (/^cd$/i.test(text.trim()) ? ['', ''] : null)
  if (!match) return unchanged

  const path = stripQuotes(match[1].replace(/^\s+/, ''))
  const result = await complete(path, baseDir)
  if (result.status === 'error' || result.data.length === 0) return unchanged

  const options = result.data
  const prefix = options.length === 1 ? options[0] : commonPrefix(options)
  // Never shorten what the person typed (a case-insensitive match may differ in case).
  const completed = prefix.length > path.length ? prefix : path
  return { text: completed === path ? text : asCdText(completed), options }
}
