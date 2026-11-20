# cmdr-datovka-db

Reads a desktop Datovka (CZ.NIC) message database into the entries of a read-only folder tree: one folder per message,
holding what `cmdr-zfo` makes of the signed message the row stores. Volume-free: a local path in, `(name, bytes)`
entries out. `cmdr-archive` (`ArchiveFormat::DatovkaDb`) turns them into a browsable tree. Depends on `cmdr-zfo`,
`rusqlite` (the workspace's one bundled SQLite), and `cmdr-fs` for its connection factory.

## Module map

- `src/open.rs`: `DatovkaDb::open` (read-only, immutable), `looks_like_sqlite`, `is_message_database`. `src/schema.rs`:
  columns read with `PRAGMA table_info`, never assumed.
- `src/list.rs`: the cheap half, `messages` rows only. `src/folder.rs`: the costly half, one message's entries.
  `src/fallback.rs`: a folder rebuilt from the rows. `src/test_fixtures.rs`: synthetic databases, `pub` under `testing`.

## Must-knows

- **Strictly read-only.** The file opens through `cmdr_fs::sqlite_util::open_read_only_immutable`
  (`mode=ro&immutable=1`; every SQLite open must go through `sqlite_util`), so SQLite creates no `-journal`, `-wal`, or
  `-shm` beside the user's database; `query_only` is on too. ❌ Never write, `VACUUM`, `ATTACH`, or open without the
  URI.
- **Never open a network file.** SQLite's locking over SMB or NFS corrupts databases. `open` takes a LOCAL path only;
  the archive layer copies anything else to a private temp file first (`crates/cmdr-archive/src/read/DETAILS.md`).
- **Never claim verification.** Nothing here checks a signature. The stored `is_verified` column is never read or shown.
  A folder rebuilt from rows says in its FIRST entry it is not the signed message.
- **Detect by tables, not by name or `user_version`** (it is 0 in every version). `tag.db`, `prefs.db`, and the other
  databases next to a Datovka one must never be claimed. Columns vary by version: ask `Schema`, never assume.
- **Listing reads `messages` only.** ❌ Don't touch `raw_message_data` or `files` from `list_messages`: a database of
  tens of thousands of messages must list in one pass. Text columns are cut inside SQLite (`substr`), the count is
  capped, and a blob's `length()` is checked before it is read.
- **Reuse `cmdr_zfo::read_folder`.** ❌ Don't re-implement the ISDS reading. Names go through `cmdr_zfo::safe_names`.
- **Every text field is hostile**, the annotation included.
- **Fixtures are synthetic and obviously fake.** ❌ Never read, copy, or imitate a real Datovka database or `.zfo`.

Schema evidence, folder design, the fallback, limits: `DETAILS.md`. Read it before any non-trivial work here.
