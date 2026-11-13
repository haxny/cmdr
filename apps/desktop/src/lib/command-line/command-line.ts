/**
 * Pure logic of the command line under the panes: parse a typed line, run it, Tab-complete a `cd` path.
 *
 * The line accepts `cd [path]` and Cmdr commands by name or id, nothing else. No shell, ever:
 * a line that looks like a path or a program (`/Users`, `ls -la`) is refused, never navigated.
 */

import type { GoToPathOutcome } from '#lib/go-to-path/go-to-path.js'
import { completeGoToPath } from '#lib/tauri-commands/index.js'
import { getPaletteCommands } from '#lib/commands/command-registry.js'
import { searchCommands } from '#lib/commands/fuzzy-search.js'
import type { ExplorerAPI } from '../../routes/(main)/explorer-api'

export type ParsedLine =
  | { kind: 'empty' }
  | { kind: 'cd'; path: string }
  | { kind: 'command'; commandId: string; label: string }
  | { kind: 'refused'; reason: 'shell' | 'unknown' }

type FoundCommand = { id: string; label: string }

/** A fuzzy query shorter than this is too ambiguous to run as a command. */
const MIN_FUZZY_LENGTH = 3

const SHELL_MARKERS = ['|', ';', '&&', '>', '`', '$(']
const CD_PATTERN = /^cd(?:\s+(.*))?$/i

function looksLikeShell(text: string): boolean {
  if (/^sudo(\s|$)/i.test(text)) return true
  return SHELL_MARKERS.some((marker) => text.includes(marker))
}

/** Drops the quote a completed or hand-typed path may start with, and the one that may close it. */
function stripQuotes(path: string): string {
  const withoutOpening = path.startsWith('"') ? path.slice(1) : path
  return withoutOpening.endsWith('"') ? withoutOpening.slice(0, -1) : withoutOpening
}

export function parseCommandLine(text: string, findCommand: (query: string) => FoundCommand | undefined): ParsedLine {
  const trimmed = text.trim()
  if (trimmed === '') return { kind: 'empty' }
  if (looksLikeShell(trimmed)) return { kind: 'refused', reason: 'shell' }

  const cd = CD_PATTERN.exec(trimmed)
  if (cd) return { kind: 'cd', path: stripQuotes((cd.at(1) ?? '').trim()) }

  const found = findCommand(trimmed)
  if (found) return { kind: 'command', commandId: found.id, label: found.label }
  return { kind: 'refused', reason: 'unknown' }
}

/**
 * Exact case-insensitive match on display name or id among palette-visible commands first;
 * otherwise the top fuzzy hit, but only for a query of at least three characters.
 */
export function findCommandForLine(query: string): FoundCommand | undefined {
  const needle = query.trim().toLowerCase()
  if (needle === '') return undefined

  const exact = getPaletteCommands().find(
    (c) => c.displayName.toLowerCase() === needle || c.id.toLowerCase() === needle,
  )
  if (exact) return { id: exact.id, label: exact.displayName }

  if (needle.length < MIN_FUZZY_LENGTH) return undefined
  const top = searchCommands(query.trim()).at(0)?.command
  return top ? { id: top.id, label: top.displayName } : undefined
}

export interface RunDeps {
  goToPath: (explorer: ExplorerAPI | undefined, input: string) => Promise<GoToPathOutcome | undefined>
  execute: (id: string) => void
  explorer: ExplorerAPI | undefined
}

/** `'done'` closes the line; `'stay'` keeps it open (refused, empty, or a `cd` that went nowhere). */
export async function runCommandLine(parsed: ParsedLine, deps: RunDeps): Promise<'done' | 'stay'> {
  switch (parsed.kind) {
    case 'cd': {
      const outcome = await deps.goToPath(deps.explorer, parsed.path === '' ? '~' : parsed.path)
      return outcome === undefined || outcome.kind === 'invalid' ? 'stay' : 'done'
    }
    case 'command':
      deps.execute(parsed.commandId)
      return 'done'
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
  const match = /^cd\s+(.*)$/is.exec(text) ?? (/^cd$/i.test(text.trim()) ? ['', ''] : null)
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
