# cmdr-hxn: Cmdr for people who tag audio

A fork of [Cmdr](https://github.com/vdavid/cmdr), the keyboard-first two-pane file manager, for people who come from
Total Commander and keep music and audiobooks in order without leaving their file manager. It follows Cmdr's releases,
and everything Cmdr does is here too ([Cmdr's own README](../README.md)).

## What this fork adds

**Audio tags** (turn on Settings → "Tag editor in Multi-Rename")

- Edit tags of the whole selection in one window (⌥T), with `<multiple values>` where files differ
- Tags from file names, with patterns like `%artist% - (%year%) %album%/%track% %title%` or a regex, and a preview
- Switch between Multi-Rename and Tags in both directions, keeping your work
- Compare two sources of the same audio side by side, play both at once, and copy tags either way
- A built-in player with a seek bar
- Tags are read back and checked after writing, and unwritten edits are kept if a write fails

**Renaming and working with files**

- foobar2000-style masks in Multi-Rename
- A command line under the panes (⌘L)
- Send the selected files and folders to your audio player (⌥P)

**More formats to browse like folders**

- `.iso` disc images
- `.zfo` messages from the Czech data box system, and Datovka databases

## Install

Download the DMG from [releases](https://github.com/haxny/cmdr-hxn/releases). Apple Silicon only, ad-hoc signed (not
notarized): on first launch, right-click the app and choose Open. It runs beside official Cmdr with its own settings,
and doesn't update itself.

## Licence

The same as Cmdr: [Business Source License](../LICENSE). Free for personal use; business use needs a licence from
[Cmdr's author](https://getcmdr.com/pricing).

## Feedback

Missing something for your tagging routine? [Open an issue](https://github.com/haxny/cmdr-hxn/issues).
