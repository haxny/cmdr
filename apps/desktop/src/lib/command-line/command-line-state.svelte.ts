/**
 * Whether the command line under the panes is open, and where focus goes back to when it closes.
 *
 * ⌘L (`pane.commandLine`) and → in the Full view call `openCommandLine`. Opening again while open only asks
 * the bar to take focus again. `closeCommandLine` puts focus back where it was (the focused pane, through
 * the focus home), so Esc lands on the files.
 */
import { captureFocusOrigin, restoreFocus, type FocusOrigin } from '#lib/ui/focus-restore.js'
import { getAppLogger } from '#lib/logging/logger.js'
import type { CommandLineHistory } from './command-line-history'
import { createPersistedCommandLineHistory } from './command-line-history-store'

const log = getAppLogger('command-line')

let open = $state(false)
/** Bumped on every open, so the bar refocuses its input on a second ⌘L. */
let focusRequest = $state(0)
let focusOrigin: FocusOrigin | null = null

export function isCommandLineOpen(): boolean {
  return open
}

export function getCommandLineFocusRequest(): number {
  return focusRequest
}

export function openCommandLine(): void {
  if (!open) {
    focusOrigin = captureFocusOrigin()
    open = true
  }
  focusRequest += 1
}

export function closeCommandLine(): void {
  if (!open) return
  open = false
  const origin = focusOrigin
  focusOrigin = null
  restoreFocus(origin)
}

let history: { lines: CommandLineHistory; ready: Promise<void> } | undefined

/**
 * The window's one history, loaded on first use. One instance for the window's lifetime, so a line pushed
 * just before the bar closes is there when it reopens, without a second backend read racing the save.
 */
function loadedHistory(): { lines: CommandLineHistory; ready: Promise<void> } {
  if (history) return history
  const lines = createPersistedCommandLineHistory()
  const ready = lines.init().catch((error: unknown) => {
    log.warn("Couldn't load the command line history: {error}", { error })
  })
  history = { lines, ready }
  return history
}

export function getCommandLineHistory(): CommandLineHistory {
  return loadedHistory().lines
}

/** Resolves once the persisted lines are in (or couldn't be read: browsing then starts empty). */
export function commandLineHistoryReady(): Promise<void> {
  return loadedHistory().ready
}

export function resetCommandLineForTests(): void {
  open = false
  focusRequest = 0
  focusOrigin = null
  history = undefined
}

/** The prompt's path: the home folder shortened to `~`, as a shell shows it. */
export function promptPath(path: string, home: string | undefined): string {
  if (!home) return path
  const base = home.endsWith('/') ? home.slice(0, -1) : home
  if (path === base) return '~'
  return path.startsWith(`${base}/`) ? `~${path.slice(base.length)}` : path
}
