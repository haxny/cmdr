# cmdr-datovka-db details

## What the database is, and what the tree shows

A desktop Datovka database is a SQLite file named `<login>_<year>___0.db` (login: the 6-character box login; backups
`...___0~<yyyymmdd-hhmmss>.db`). `PRAGMA user_version` is 0 in every version, so detection is by tables and columns.
**Evidence** (schema only, read from the user's own files by the human before this work; no row, name, or message was
read by the author or is in any test): tables `messages` (`dmID` INTEGER primary key, `is_verified`, `_origin`, the
`dmSender*` / `dmRecipient*` fields, `dmAnnotation`, `dmDeliveryTime`, `dmAcceptanceTime`, `dmMessageStatus`,
`dmAttachmentSize`, `_dmType`), `files` (`message_id`, `_dmFileDescr`, `_dmMimeType`, `_dmFileMetaType` `main` / `encl`,
`dmEncodedContent` TEXT in newer files and BLOB in older ones, `attNum` in newer ones), `events`, `raw_message_data`
(`message_id`, `message_type` 0/1/2, `data`: the WHOLE signed message as base64 text in a BLOB-typed column, starting
`MIAGCS`), `raw_delivery_info_data` (the delivery receipt, same shape), `supplementary_message_data` (`dmVODZ`,
`attsNum` in newer ones), and some more this crate never reads. `test_fixtures.rs` follows that description, so a green
test proves agreement with it, not with a real file.

The tree: the root holds one **About text** (`00 About this database.txt`: the read-only and not-verified stance, the
counts) and one folder per message. A folder holds exactly the entries `cmdr_zfo::read_folder` makes of the stored
signed message (summary, `envelope.txt`, `message.xml`, attachments), then the delivery receipt's entries when
`raw_delivery_info_data` has one.

## Decisions (2026-11-20)

- **Own crate, not inside `cmdr-archive`.** `cmdr-zfo` stays free of SQLite (a pure bytes-to-entries reader, also fine
  for wasm), and `cmdr-archive` stays a tree-and-volume layer. The database reader is a second `cmdr-zfo` consumer with
  its own dependency (`rusqlite`, already in the graph with the same features, so no second `sqlite3.c`, opened only
  through `cmdr-fs`'s `sqlite_util`, which installs the process-wide page-cache slab before any connection; the
  immutable factory lives there). Cost: one more crate and one more surface ceiling. `cmdr-zfo` gained three small
  public helpers (`safe_names`, `one_line`, `plausible_day`) instead of this crate copying its name rules.
- **Folder name: `<dmID> - <sender> - <subject> (<yyyy-mm-dd of delivery>)`**, parts left out when missing, sender cut
  to 40 and subject to 60 bytes, `/ \ :` to `_`, then `cmdr_zfo::safe_names` (bidi and zero-width marks, controls,
  200-byte cap, case-insensitive uniqueness). The ID leads because the user asked for "dmID plus the gist" and it makes
  the name unique and stable across the NAS copy and a local backup. The folder's modified time is the delivery time
  when the text parses (`time.rs`), so a pane can sort by date.
- **Flat list, no received/sent grouping.** `raw_message_data.message_type` (0/1/2 seen) and `_dmType` (`V`, `E` seen)
  are not documented to this crate's author; the schema alone does not say which value is received. Guessing would label
  people's mail wrongly, so the root lists every message newest `dmID` first and grouping waits for evidence.
- **Lazy by construction.** `list_messages` is one pass over `messages` (200,000-row cap, newest kept, the About text
  says so). A message is decoded only when its folder is opened (`folder_entries`). The archive layer keeps names and
  sizes of the last four folders, not bytes.
- **Fallback.** A message with no stored original, an unreadable one (not base64, not CMS, not ISDS XML), or one over
  the size cap gets a folder rebuilt from the `messages`, `files`, and `events` rows: `00 Not the signed original.txt`
  (says it is NOT the signed message, why, and that rows are editable), `envelope from database.txt`, and the
  attachments decoded from base64 under the same caps (count, per attachment, total) as `cmdr-zfo`. An invalid or
  over-cap attachment stays out and is named with the reason.
- **Receipt namespacing.** Receipt entries get the prefix `Delivery receipt - `; the message's own names win and a clash
  takes ` (2)`. An unreadable receipt leaves the message intact and adds `Delivery receipt - not readable.txt`.
- **Name rule for routing: the `___0` marker, then magic, then tables.** `.db` alone is never enough. A renamed copy is
  not routed (reversible: `is_datovka_db_name` in `cmdr-fs`, mirrored in `archive-paths.ts`).

## Safety

- **Immutable read-only open.** `sqlite_util::open_read_only_immutable`:
  `file:<percent-encoded path>?mode=ro&immutable=1` with `SQLITE_OPEN_READ_ONLY`; the path is escaped so no file-name
  character can end it or add a parameter. Pragmas on the handle: `query_only`, `trusted_schema = OFF`,
  `cell_size_check = ON`. `SQLITE_LIMIT_LENGTH` is 256 MiB, so a hostile value errors instead of allocating a gigabyte.
  Immutable means SQLite ignores a journal or WAL, so `open` refuses (`DbError::InUse`) when a non-empty `-journal` or
  `-wal` sits next to the file: reading the main file alone could show a state Datovka never had. The check comes AFTER
  the schema check, so a database Datovka is writing is still recognized as one.
- **Hostile files.** Every failure is a typed `DbError`; a truncated or scrambled database is tested to fail without a
  panic. `cell_size_check` turns a few kinds of page corruption into errors. SQLite itself is a large attack surface on
  a hostile file; the file is only ever one the user chose to open, and is opened read-only.
- **Bytes, not characters.** A stored value's size is measured with `length(CAST(.. AS BLOB))` for TEXT (`length()` of
  TEXT counts characters and stops at a NUL, so a multi-byte or NUL-laden value would pass the cap) and `length()` for a
  BLOB; `SQLITE_LIMIT_LENGTH` (224 MiB) bounds even the one read that loads a TEXT to measure it.
- **Routing cost.** `is_message_database` is cached by (path, size, mtime), 64 files; a repeat is one `stat`.
- **Caps.** Same as `cmdr-zfo` (`Limits`: input 160 MiB, attachment 50 MiB, total 100 MiB, 1,000 attachments). A stored
  value is length-checked in SQL before it is read; its base64 text is capped at 4/3 of the input cap.
- **Not checked:** that the `dmID` inside a stored signed message equals the row's key (Datovka does not check it
  either); a hostile database could show one message's contents under another's name.

## Public surface

Nine root items (see `index-crate-isolation-ceilings.go`): `DatovkaDb` (`open`, `list_messages`, `folder_entries`,
`about_text`), `is_message_database`, `looks_like_sqlite`, `has_unfinished_journal`, `MessageHead`, `MessageList`,
`DbError`, and the re-exports `Limits` and `ZfoEntry`. No handle beyond `DatovkaDb`, no public module beyond the
`testing`-gated `test_fixtures`. A wider surface is argued here first.
