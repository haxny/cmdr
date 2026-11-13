# Command line

The line under the panes, opened with ⌘L (`pane.commandLine`) or → in the Full view: parse, run, Tab-complete `cd`,
history, and the bar itself.

## Module map

- `command-line.ts`: `parseCommandLine`, `findCommandForLine`, `runCommandLine`, `completeCd`.
- `command-line-history.ts` (injected load/save, so it is unit-testable) and `command-line-history-store.ts` (wires it
  to the backend list).
- `CommandLine.svelte` (the bar, mounted by `+page.svelte` above the F-key bar), `command-line-state.svelte.ts`
  (`openCommandLine` / `closeCommandLine`, focus return, the window's one history), `command-line-hint.ts`.

## Must-knows

- **No shell, ever.** The line takes `cd [path]` and Cmdr commands by exact display name or id, nothing else. `/Users`,
  `~/x`, `a/b`, `ls -la`, `sudo …` and non-`cd` lines with `|`, `;`, `&&`, `>`, a backtick or `$(` are refused, never
  navigated. The 'shell' reason only picks the hint; safety is that nothing spawns.
- **Fuzzy never runs.** A command runs only on an exact (case-insensitive) name or id among palette commands whose
  `paletteCondition` holds (`holds` is required: pass `paletteConditionHolds` from
  `lib/command-palette/palette-conditions.ts`, the palette's own answer). An exact name wins before the path-shape
  refusal, so "Pin / unpin server" runs. The top fuzzy hit of three or more characters is a `suggestion` on the refused
  line; Tab fills its label, Enter then runs it exactly.
- **Only the path part goes to completion.** `complete_go_to_path` neither trims nor strips `cd `, so `completeCd`
  passes the text after `cd ` and rebuilds `cd <completed>`. A path with a space gets an opening `"` that stays open;
  `parseCommandLine` strips an unterminated quote.
- **History holds the canonical form** (`historyTextFor`: `cd <path>` or the command's display name), and refused input
  never reaches it: the bar pushes `historyTextFor(parsed)` only after a run returns `'done'`.
- **The focused bar counts as a dialog** (`isCommandLineFocused()` in `+page.svelte` § `dialogsOnScreen`), and its
  keydown keeps every key whose command is `BLOCKED_BY_DIALOGS`. Drop either and ⌘⌫ typed in the bar trashes the
  selected files. Pointer roads (`explorer`, `mouse`) close a focused bar first (`leaveCommandLineFor`).
- **The line closes only after a run happened** (a command that `'ran'`, a `cd` the pane took), and only its own opening
  (`getCommandLineGeneration`). Refusals keep the text and say why.
- **Tab is debounced and single-flight** (150 ms, a Tab during a lookup is ignored), so a hung mount can't pile up
  backend completions.

Details: `DETAILS.md`.
