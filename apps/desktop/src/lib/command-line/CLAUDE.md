# Command line (logic)

The pure logic of the line under the panes: parse, run, Tab-complete `cd`, history. The UI lives elsewhere and only
calls this.

## Module map

- `command-line.ts`: `parseCommandLine`, `findCommandForLine`, `runCommandLine`, `completeCd`.
- `command-line-history.ts` (injected load/save, so it is unit-testable) and `command-line-history-store.ts` (wires it
  to the backend list).

## Must-knows

- **No shell, ever.** The line takes `cd [path]` and Cmdr commands by name or id. `/Users`, `~/x`, `ls -la`, `sudo …`
  and anything with `|`, `;`, `&&`, `>`, a backtick or `$(` are refused, never navigated. Only `cd` navigates.
- **Fuzzy command match needs three characters**, and only after an exact name or id match among palette-visible
  commands. Shorter queries are unknown, so a typo can't run a random command.
- **Only the path part goes to completion.** `complete_go_to_path` neither trims nor strips `cd `, so `completeCd`
  passes the text after `cd ` and rebuilds `cd <completed>`. A path with a space gets an opening `"` that stays open;
  `parseCommandLine` strips an unterminated quote.
- **Refused input never reaches history.** The caller pushes only what ran. The backend dedupes and caps at 50 too.

Details: `DETAILS.md`.
