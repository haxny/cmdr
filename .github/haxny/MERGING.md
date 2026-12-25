# Merging an upstream release into the fork

`merge-upstream.sh` does the merge. It settles generated files and message catalogs (`merge-catalogs.py`) and lists the
rest for a person.

## What broke past merges

- **Conflicts** stopped most failed builds. They cluster where both sides append to one list: command ids and registry,
  the menu bar, the dispatch and parity tests, `Cargo.toml`, `FilePane.svelte`.
- **Clean merges that broke afterwards**: an upstream feature taking a name the fork had (command id, message key, IPC
  command), a moved module or changed type, a shared dependency bumped in upstream's crates only, a config upstream
  mirrors per platform, a pinned list (menu bar, keymap, demo engine) missing the fork's row.

## Rules

- A new fork command id, message key, IPC command, or menu id names the fork's own feature (`tags.editValue`,
  `edit_audio_tags`), never a bare word upstream may want (`tags.edit`, `edit_tags`).
- Put fork code in fork files. In an upstream file, add one call or one row, at a stable place.
- A fork crate takes the same version of a shared dependency as upstream's crates.
- A `tauri.conf.json` change goes into the per-platform configs too.
- After the merge, run all tests (`cargo nextest run --workspace`, `vitest run`), not only the fork's. Then run
  `disable-inherited-workflows.sh`, since a release may add workflows.
