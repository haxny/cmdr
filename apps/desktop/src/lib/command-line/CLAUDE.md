# Command line (logic)

The pure logic of the line under the panes: parse, run, Tab-complete `cd`, history. The UI lives elsewhere and only
calls this.

## Module map

- `command-line.ts`: `parseCommandLine`, `findCommandForLine`, `runCommandLine`, `completeCd`.
- `command-line-history.ts` (injected load/save, so it is unit-testable) and `command-line-history-store.ts` (wires it
  to the backend list).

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
  never reaches it: the caller pushes only what ran.

Details: `DETAILS.md`.
