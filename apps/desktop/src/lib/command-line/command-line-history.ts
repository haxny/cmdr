/**
 * The command line's history: last 50 distinct lines, newest first, browsed with ↑/↓.
 *
 * Persistence is injected so the walk stays unit-testable; `command-line-history-store.ts` wires it to
 * the backend (which dedupes and caps the same way, so the two lists agree).
 */

export const MAX_HISTORY = 50

export interface CommandLineHistory {
  /** Loads the persisted lines. Call once before browsing. */
  init(): Promise<void>
  /** Remembers a line that ran (never refused input) and resets the cursor. */
  push(text: string): void
  /** The next older line, staying on the oldest at the end. `undefined` when there is none. */
  older(): string | undefined
  /** The next newer line; `undefined` once past the newest (the caller restores the draft). */
  newer(): string | undefined
  resetCursor(): void
  entries(): string[]
}

export function createCommandLineHistory(
  load: () => Promise<string[]>,
  save: (text: string) => Promise<void>,
  onSaveError: (error: unknown) => void,
): CommandLineHistory {
  let items: string[] = []
  let cursor = -1

  return {
    async init() {
      const loaded = await load()
      // A line pushed while the load was in flight is newer than anything on disk: keep it on top.
      items = [...items, ...loaded.filter((line) => !items.includes(line))].slice(0, MAX_HISTORY)
      cursor = -1
    },
    push(text) {
      const line = text.trim()
      if (line === '') return
      items = [line, ...items.filter((item) => item !== line)].slice(0, MAX_HISTORY)
      cursor = -1
      save(line).catch(onSaveError)
    },
    older() {
      if (items.length === 0) return undefined
      cursor = Math.min(cursor + 1, items.length - 1)
      return items[cursor]
    },
    newer() {
      if (cursor < 0) return undefined
      cursor -= 1
      return cursor < 0 ? undefined : items[cursor]
    },
    resetCursor() {
      cursor = -1
    },
    entries: () => [...items],
  }
}
