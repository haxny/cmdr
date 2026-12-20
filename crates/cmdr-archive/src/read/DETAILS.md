# Archive reading core — details

Pull-tier docs for the read-only reading engine. Must-know invariants live in `CLAUDE.md`. Read this before any
non-trivial work here: editing, planning, reorganizing, or advising.

This module is decoupled from the `Volume` trait on purpose — it deals in archive-native types and the
[volume layer](../volume.rs) maps them — so it's fully unit-testable without a host or any volume machinery. The
`ArchiveVolume` layer, routing, remote-backed byte source, and the `ArchiveError → VolumeError` mapping live in the
parent `../../DETAILS.md`.

## What this module does

Parse an archive's directory into a synthetic directory tree, and stream-decompress individual entries. Browse +
extract-out, read-only. It does **not** touch the `Volume` trait, capability flags, `scan_for_copy`, registration, or
any write path.

## Decision: drive rc-zip's sans-IO fsm directly, not `rc-zip-tokio`

We depend on `rc-zip` (the sans-IO core) and drive its `ArchiveFsm` (central directory) and `EntryFsm` (per-entry
decompress) ourselves, over `ArchiveByteSource`. We deliberately do **not** use the `rc-zip-tokio` wrapper, for two
reasons that are both load-bearing here:

1. **Owned, cached streams.** `rc-zip-tokio`'s only public entry reader (`EntryHandle::reader()`) borrows its
   `ArchiveHandle`, which itself borrows the byte source. That can't back a reader we hand out and keep alive alongside
   a cached, owned index. Driving `EntryFsm` ourselves lets the reader own its state (a `spawn_blocking` producer) and
   read from a shared `Arc<dyn ArchiveByteSource>` with no self-referential lifetime.
2. **Off-executor decompression.** `rc-zip-tokio` decompresses inside its `AsyncRead::poll_read` — i.e. on the async
   executor. Project principle 3 (never block the runtime) requires CPU-bound decompress off it. Our reader runs the
   whole `EntryFsm` loop on a `spawn_blocking` thread.

`rc-zip` still owns everything hard: the EOCD/zip64 hunt, central-directory parsing, filename encoding detection, and
the per-method decoders (deflate/bzip2/lzma/zstd via cargo features on `rc-zip`). `rc-zip` is vendored
(`vendor/rc-zip/CMDR-PATCH.md`): it sits on `zstd` 0.14, and its zstd decoder reads an entry that fills its output
buffer mid-read. A future remote source implements the same `ArchiveByteSource` trait — one uniform seam for local and
remote — which is cleaner than `rc-zip-tokio`'s GAT `HasCursor` for our caching needs.

## The byte-source seam (`ArchiveByteSource`)

A tiny, **blocking**, positioned reader: `size()` + `read_at(offset, buf)`. Blocking (not async) because both the
central-directory parse and every entry decompress already run on `spawn_blocking`, so a sync `read_at` is the natural
fit and keeps the trait trivial. `Send + Sync`, shared as `Arc` across concurrent reads — `read_at` is a `pread` with no
shared cursor, so parallel entry reads don't contend.

- `LocalFileSource`: `positioned_io::RandomAccessFile` over the real file. Backs a LOCAL archive.
- `TailCachedSource` (a decorator, `Volume`-free): caches the file's tail so the central-directory parse (rc-zip hunts
  the EOCD + directory near the end) is ONE ranged read of a slow backend, not many. Applied only to the remote source.
- `BytesSource`: in-memory (tests + small resident archives).
- The REMOTE byte source (`VolumeByteSource`) lives in the `Volume`-aware `../volume.rs`; it bridges the blocking
  `read_at` to the parent volume's async `read_range`. See `../../DETAILS.md` § "Remote-backed archives (read path)". No
  change to the parser or reader.

## Central-directory parse → synthetic tree

`ArchiveIndex::parse` runs in two stages, split so the tree logic is pure and I/O-free:

1. Each format's parser drives its state machine (zip: `ArchiveFsm`; tar/7z: their crates over a `SourceReader`) and
   yields a `Vec<(RawEntry, H)>`. For zip, a `read_at` returning 0 while the fsm still wants data is a truncated archive
   (`Corrupt`).
2. `build_index<H>` sanitizes each name (below), classifies it (file / explicit dir / symlink / encrypted), stashes each
   readable entry's handle for later reads, then `build_tree` synthesizes the hierarchy.

**Synthetic dirs.** Most archives carry no explicit directory entries: `a/b/c.txt` alone must produce browsable `a/` and
`a/b/`. `build_tree` walks each accepted entry's ancestors shallowest-first, creating a synthetic dir node for any
that's missing (no timestamp — it's inferred). An explicit dir entry (trailing slash or dir mode bits) that arrives
later _upgrades_ the implied one in place (fills its real mtime) rather than duplicating it; order-independent. Children
are stored per-directory, pre-sorted directories-first then case-insensitive by name.

**Path collisions are first-writer-wins (order-dependent, by design).** A malformed archive can carry both a file and a
directory at the same path. Whoever claims the path first keeps it: `foo` (file) then `foo/bar` → `foo` stays a file and
`foo/bar` is **dropped** (a file can't hold children — it is not left as an unreachable orphan); `foo/bar` then `foo`
(file) → the implied directory `foo` wins and the later file is dropped. Duplicate filenames (two files, same path) are
last-writer-wins instead — the later entry replaces the earlier node. A dropped file is also removed from the handle
map, so it can never be read via `open_read` even though its handle was parsed. Pinned by
`file_shadowing_a_directory_path_*` (both orders, unit and integration).

**The recorded unix mode (`ArchiveNode::mode`), and why it is an `Option`.** A `run.sh` inside a release archive is
executable, and this module is the only layer that can read what the archive recorded — the copy engine puts it on what
an extract writes (`crates/cmdr-operations/src/transfer/volume/DETAILS.md` § "What mode a landed file wears"). Each
format reads its own carrier and answers `None` where there is nothing to read, ❌ never a plausible `0o644`:

- **zip**: rc-zip has already decided whether the external attributes hold a unix mode, reading them as one only for a
  Unix or macOS creator. A Windows/DOS creator's attributes become a `0o666`/`0o777` stand-in that is the DOS read-only
  flag wearing a mode's clothes; it is indistinguishable from a real mode here, which is fine, because the copy engine's
  fold lands it exactly where a plain new file would have gone anyway.
- **tar**: the header's mode field, which every tar carries.
- **7z**: the high 16 bits of the Windows attribute word, and only when `FILE_ATTRIBUTE_UNIX_EXTENSION` (`0x8000`) is
  set — p7zip's convention. A 7z written on Windows records no mode and answers `None` (verified against the p7zip
  source, 2026-09-05).

Only the low nine bits travel. setuid, setgid, and sticky are dropped at the parser: an archive is untrusted input, and
no archive is authority enough to hand a landed file one of those. A synthesized directory node has no mode either —
nothing recorded one for it.

`ArchiveNode` is archive-native (name, inner path, is_dir/is_symlink, sizes, mtime, encrypted, mode). The volume layer
maps it onto `FileEntry`. Inner paths are `/`-separated, no leading/trailing slash; the archive root is `""`. Lookups
(`get`/`list`/`is_directory`/`open_read`) trim surrounding slashes so `/dir/` and `dir` resolve the same node.

## AppleDouble sidecars: paired, hidden, and carried as xattrs

macOS archivers store each item's xattrs (Finder tags, comments, FinderInfo, a resource fork, quarantine) as an
AppleDouble sidecar, and both macOS extractors restore them and never show the sidecar. So does this index, for browsing
too (David's call, 2026-10-11: a pane matches what an extract lands, `ditto -x`, and Archive Utility). The codec (byte
layout, hostile-input rules, the compress side's "worth keeping" test) is `crate::apple_double`; this section is how the
index uses it.

- **Where they are, per format** (`SidecarLayout`, verified with the checked-in fixtures in `test_fixtures`, made by
  `ditto -c -k --sequesterRsrc` and `/usr/bin/tar -czf` on macOS 27.0, 2026-10-12):
  - **zip** (`MacosxFolder`): `__MACOSX/<parent>/._<name>`, written AFTER the item. Only the ROOT `__MACOSX` counts.
    Everything under it is hidden; a `._name` there pairs with `<parent>/<name>` and is read on demand
    (`ArchiveIndex::item_xattrs`), one entry read per item that HAS one. A `._name` sibling outside `__MACOSX` is an
    ordinary file in a zip.
  - **tar** (`Siblings`): `._<name>` right BEFORE `<name>`, plus the same xattrs again as `SCHILY.xattr.*` pax records
    on the item. A forward scan can't come back, so the parse reads every possible sidecar's bytes as it passes
    (`RawEntry::sidecar_bytes`) and the pax xattrs off each entry, and the index HOLDS both (`held_xattrs`). That's what
    lets the one-pass sequential extract hand each member its xattrs (`SubtreeMember::xattrs`) without reading anything
    mid-decode. A `._name` whose `name` isn't in the archive (as an entry or an implied folder) is an ordinary file:
    nothing reads it as xattrs, so it's the only copy of what it holds.
  - **7z** (`None`): no convention, so nothing pairs.
- **Pairing runs after the sanitizer**, on accepted paths only, so a sidecar can only ever name a path the tree could
  hold. `._`, `._.`, and `._..` name nothing and never pair. A sidecar never becomes a node, so listing, the copy scan's
  counts, and the walk never see one, and `open_read` refuses its path (the handle sits in the store under the sidecar's
  own key, reachable only through `item_xattrs`).
- **Total, by construction.** A sidecar that's missing, malformed, encrypted with no password, or past the cap adds
  nothing and is logged; the item's bytes are the copy. Duplicate names: the parse-held value wins over a lazily read
  one, and within the held set the later record wins.
- **Folders too**: `item_xattrs` answers for a folder's path the same way, which is what
  `ArchiveVolume::folder_metadata` serves (`../../DETAILS.md` § "The `ArchiveVolume` layer").

## Resource caps (memory-amplification defense)

The synthetic tree materializes one node (with a path string) per ancestor prefix of every entry, so a small central
directory can expand into a huge tree — a browse-time DoS. Two caps bound the tree on both axes, and a third bounds a
decoder:

- **Per-entry depth** (`name::MAX_COMPONENT_DEPTH`, 256): an entry named `a/a/…` with N components costs O(N) nodes
  whose path strings sum to O(N²) bytes; a `u16` name field allows N ≈ 32k (≈1 GB from one entry). Over-deep entries are
  **quarantined** at sanitize time (`QuarantineReason::TooDeep`), before any tree building, so the archive stays
  browsable. 256 is an order of magnitude past any real archive's nesting.
- **Total node count** (`raw::MAX_TREE_NODES`, 2,000,000): the many-entries backstop. Exceeding it fails the whole parse
  with `ArchiveError::TooLarge` rather than risking an OOM. Checked once per seed in `build_tree` (a seed adds at most
  `MAX_COMPONENT_DEPTH` nodes, so the overshoot is bounded). Well beyond real archives (Linux kernel ~90k files,
  Chromium ~400k); per-node path length is separately bounded by the 64 KB name field, so worst-case memory is bounded
  too. Tested via `build_tree`'s injectable cap (`tree_building_fails_when_node_count_exceeds_the_cap`) rather than a
  multi-million-node fixture.

Two more bound AppleDouble metadata (§ "AppleDouble sidecars"): **one sidecar** (`apple_double::MAX_SIDECAR_BYTES`, 16
MiB, room for a resource fork) is checked against the claimed size AND the decoder's actual output, since a zip entry
can claim anything and inflate to more; and **the xattrs one index holds** from a tar's parse
(`sidecars::MAX_HELD_XATTR_BYTES`, 32 MiB), since a cached index lives as long as its volume. Past either, the xattrs
are dropped and logged, never an error.

A further cap sits in a decoder, not the tree: **an xz block's LZMA2 dictionary** (`format::XZ_MEMORY_LIMIT_KIB`, 256
MiB plus 1 MiB). The block header names the dictionary and `lzma-rust2` allocates and zeroes it up front, so 40 hostile
bytes asked for 4 GiB of real memory. `XzReader::new_mem_limit` refuses before allocating with
`io::ErrorKind::OutOfMemory`, which `From<io::Error>` types as `TooLarge`. The constant's doc carries why 256 MiB (4×
the largest preset). 7z has no equivalent knob: `sevenz-rust2` hardcodes an unlimited decoder memory limit (verified on
0.23.0, 2026-10-05).

## Zip Slip guarantee (`sanitize_entry_name`)

Entry names are attacker-controlled. `sanitize_entry_name` is the **single choke point** every entry passes before it
enters the tree; its guarantee: _no `Accepted` path, joined under any root, escapes that root._ Enforced at the index
layer (not only at extraction) so an escaping path never even becomes a browsable node — defense in depth.

Rules: split on both `/` and `\`; drop empty and `.` components (collapses leading/trailing/doubled slashes); **clamp**
absolute paths to the root (strip leading slashes — the entry stays visible, can't escape, matches `unzip`);
**quarantine** (reject) any entry with a `..` component (it can't be safely clamped to one in-root location), that
normalizes to nothing, or that nests past the depth cap (see Resource caps above). Quarantined raw names are recorded on
the index (`quarantined()`) with their reason for diagnostics; they're absent from the tree.

Note `..` matches only a whole component — `..foo` and `foo..bar` are legitimate filenames. (rc-zip's own
`Entry::sanitized_name` uses a coarser `contains("..")` substring test and doesn't normalize `\`; we don't use it.)

**The decision is proven, not only tested.** `walk_components` is the sanitizer's whole decision, allocation-free: it
scans bytes for `/` and `\` (ASCII, so every cut is a char boundary), hands each kept component to a closure, and
returns the verdict; `sanitize_entry_name` only joins the kept components. Two Kani proofs (`name/proofs.rs`,
`pnpm check kani`) cover every name up to 12 bytes over `{a, ., /, \}`, which is every name as far as the walk can tell:
each kept component is a plain name (never empty, `.`, `..`, or holding a separator), and the verdict is traversal
exactly when a `..` component is there, empty exactly when nothing is kept, and too deep exactly past the cap (a cap of
3 standing in for `MAX_COMPONENT_DEPTH`). The `archive_entry_name` fuzz target checks the joined `String` on top. Why
the hand-rolled scan: with `str::split`, `Vec`, or `String` inside the decision, Kani timed out at four bytes (4M SAT
variables at three; Kani 0.68.0, M1 Max, 2026-11-03), and the walk proves 12 bytes in about 95 s. A `..` quarantines on
sight, so it wins over a depth bomb it follows.

## Zip cloaking: one name per entry, the central directory's

A zip names each entry twice, in its local file header and in its central-directory record, and nothing forces the two
to agree. "Zip cloaking" (GHSA-m665-v7pm-7grj) exploits a reader pair that disagrees: the `zip` crate's
`ZipStreamReader` extracts by local-header names, while `ZipArchive` lists central-directory ones, so a scanner and an
extractor see different files. Cmdr has no such pair: rc-zip's `ArchiveFsm` lists from the central directory, and both
entry readers (rc-zip's `EntryFsm` and the `zip` crate's `by_index_decrypt`) start from that central record. The local
header supplies where the data begins (and, for rc-zip, the compression method), never the name (verified by reading
`vendor/rc-zip/src/fsm/entry/mod.rs`, rc-zip 5.4.1, 2026-10-29, and the crates.io `zip` crate's
`ZipArchive::by_index_with_options`, zip 9.5.1, 2026-11-17). The sanitizer and every extract destination see the central
name, so a cloaked zip extracts exactly what it lists. ❌ Never read entries through `ZipStreamReader` or rc-zip's
streaming reader (`ReadZipStreaming`): they trust local headers. A mutation rewrites each kept entry's local header from
the central name, so an edit also removes the cloak (`mutator_archive_shape_test.rs`). We don't opt into the `zip`
crate's strict `enforce_header_consistency`: it would refuse real zips over harmless drift (timestamps, zip64 sizes) to
defend a differential we don't have. Tests: the `cloaked_*` cases in `archive_test.rs`, built with
`test_fixtures::cloak_first_central_name`.

## Streaming reads, off the executor (`ArchiveEntryReader`)

Mirrors the SMB backend's channel-backed read (see `apps/desktop/src-tauri/src/file_system/volume/DETAILS.md` § "Pattern
B"):

- A `spawn_blocking` producer owns the `Arc<dyn ArchiveByteSource>` and the entry handle, seeks to the entry's local
  header offset, and drives `EntryFsm` (read compressed bytes → decompress) entirely off the executor. It spawns on the
  `cmdr_fs::rt::Runtime` the caller passes to `open_read` / `open_subtree_extract` / `item_xattrs` (the volume layer
  hands down `host.runtime()`), so the core never asks for an ambient one; `crates/cmdr-archive/clippy.toml` bans that.
- It sends decompressed chunks (≤ 128 KiB each) through a bounded channel (capacity 4). Peak in-flight memory is
  `capacity × chunk` (~512 KiB) regardless of the entry's uncompressed size — never the whole entry (principle 5, the
  trait's "must stream" rule). The `streams_large_entry_in_bounded_chunks` test pins the per-chunk bound.
- `next_chunk().await` pulls from the channel. Dropping the reader drops the receiver; the producer's next `send` fails
  and it stops — that's the cancel path, no extra signalling.

`total_size()` reports the entry's full uncompressed size (from the central directory) up front; `bytes_read()` tracks
delivery. Concurrency: each reader has its own `EntryFsm` and read offset, so N concurrent reads over one source are
independent (`concurrent_reads_are_independent`).

The fsm reads ahead (its buffer always has spare room), so it asks to read past the entry's own bytes and reaches the
real file end even for a complete entry — EOF alone is not truncation. Truncation is EOF _plus_ a `process` that then
makes no progress; that yields a typed `Corrupt` error rather than a spin on repeated empty reads
(`truncated_entry_data_errors_instead_of_hanging`).

## Typed errors (`ArchiveError`)

Every failure is a distinct variant so callers classify by `matches!`, never by message substring; `String` payloads are
display-only. `From<rc_zip::Error>` maps: `DirectoryEndSignatureNotFound → NotAnArchive` (a non-zip / RAR / 7z / plain
file — magic-byte format detection is the routing layer's job, not ours), other `Format → Corrupt`,
`Unsupported → Unsupported` (a method this build can't decode, or an LZMA variant), `Decompression → Corrupt`,
`IO(UnexpectedEof) → Corrupt` (truncated) else `Io`.

**Encryption** isn't in `rc_zip::Error` — we detect it ourselves from general-purpose flag bit 0 or the AE-x marker
method. Browsing an encrypted archive always works (names live in the central directory). Extraction is covered below.

## Decryption (zip): a `zip`-crate seam alongside rc-zip

rc-zip parses the index but does NOT decrypt, so an encrypted entry's bytes are read through the `zip` crate (zip2)
instead — `zip.rs`'s `run_decrypt_producer` opens a `ZipArchive` over the same `SourceReader` and calls
`by_index_decrypt` on the entry at the same local header offset. Two crates, one archive: rc-zip stays the index/tree
authority, the `zip` crate is the per-entry decrypt engine. (7z decryption is threaded through `sevenz-rust2` instead —
see below.)

- **Decrypt by LOCAL HEADER OFFSET, never by ordinal or name.** `run_decrypt_producer` finds the `zip`-crate index whose
  `header_start()` equals rc-zip's `header_offset` (`zip_crate_index_at`, a metadata scan with no I/O). Gotcha: the
  ordinals do NOT align. The `zip` crate keys entries by raw name in an `IndexMap` and folds a duplicate into the
  earlier one's slot (the later twin's data wins, matching the tree's "later duplicate wins"), so every index after a
  duplicate is one short of rc-zip's. Decrypting by ordinal then opened the NEXT entry, which passed its own CRC and
  landed under the wrong name (#526). A name would miss on cross-crate decoding drift. An offset the `zip` crate lacks
  is refused as `Unsupported`, never answered with a neighbor. Pinned by
  `archive_test::zip_crate_ordinals_align_with_rc_zip` (distinct per-entry content, an early duplicate name) for
  ZipCrypto and `winzip_aes_mixed_archive_decrypts_each_entry_as_itself` for AES.
- **Both zip encryption kinds decrypt through this one path.** Legacy PKWARE ZipCrypto (macOS Archive Utility /
  `zip -e`) and WinZip AES (the `Method::Aex` marker; `7z -mem=AES256`, recent WinZip) share `by_index_decrypt` — the
  `zip` crate picks the cipher from the entry's own metadata. `aes-crypto` is enabled; `aes 0.9.1` (stable) unifies with
  `smb2`'s SMB3 AEAD stack (the pre-release pin that once forced deferral is gone). `open_read` routes any encrypted
  entry (flag bit 0 or AE-x) through the decrypt producer.
- **Wrong-password detection differs by cipher.** WinZip AES carries a 2-byte password-verification value, so a wrong
  password fails at open (`by_index_decrypt` → `ZipError::InvalidPassword` → `WrongPassword`, deterministic). ZipCrypto
  checks a single byte at open, so ~1/256 of wrong passwords slip through and surface LATE as an end-of-stream CRC
  mismatch: `io::ErrorKind::InvalidData`, which `pump_decrypt` maps to `WrongPassword` by the io KIND (not the message);
  the same late path also catches an AES HMAC failure. No password on an encrypted entry ⇒ `Encrypted` (the
  needs-password signal). The `ArchiveError → VolumeError` mapping (both to typed
  `NeedsPassword { container: Archive, wrong_attempt }`) lives in `../../DETAILS.md`.

## Filename encoding

rc-zip owns this: its central-directory parser detects UTF-8 (flag bit 11) vs the legacy OEM/CP437 code page (chardetng
heuristic + a CP437 suspicious-byte check) and decodes names into UTF-8 `String`s. We consume the decoded `entry.name`
directly. `non_utf8_name_is_decoded_best_effort` pins that a high-byte, non-UTF-8-flagged name decodes without erroring
and preserves its ASCII parts.

## Entry times (zip): a DOS-only time is the writer's wall clock (`zip_times.rs`)

A zip entry's MS-DOS date-and-time field has no zone, and every tool that writes one alone (Windows Explorer, macOS
Archive Utility, most DOS-era zippers) writes the local wall clock; `unzip -l` and Finder show it that way. So a
DOS-only entry lists as that wall clock in the READER's local zone. An entry with a timestamp extra field (Info-ZIP `UT`
`0x5455`, NTFS `0x000a`, PKWARE Unix `0x000d`) records the exact UTC second, and we take rc-zip's reading of it
unchanged. Cmdr's own writer writes both (`../mutation/DETAILS.md`), so its archives list the same in any zone.

- **Why a second walk**: rc-zip reads a DOS-only entry as UTC and its `Entry` doesn't say which source a time came from
  (verified on `rc-zip` 5.4.1, `Entry::set_extra_field`, 2026-10-01). `zip_times::dos_only_wall_clocks` re-reads the
  central directory by hand for each record's DOS field and extra-field tags. The `zip` crate can't stand in: its
  per-entry accessors seek each local header. rc-zip's own parsers would need `winnow` 0.5 as a direct dependency.
- **It's a cross-check, never a second authority**: it finds the directory the way rc-zip does (EOCD, then the zip64
  record its locator points at), and it must agree with rc-zip's parse record for record (signature and CRC-32 in
  order). Any surprise answers `None` and every entry keeps rc-zip's time, logged at debug.
- **Cost**: one more pass over the directory bytes. On a remote source the `TailCachedSource` window usually holds the
  whole directory, so it's no extra round trip; a directory bigger than the window is read twice.
- **Accepted shift**: an archive an older Cmdr wrote (UTC DOS field, no `UT`) now lists hours off by the reader's
  offset. David's call (#340): correct for every other tool's archives beats compatible with a short-lived writer bug.
- **DST edges**: an ambiguous wall clock takes the earlier instant. A skipped one takes the offset in force at the
  instant whose UTC reading equals the wall clock, which is the post-jump offset east of UTC and the pre-jump one west
  of it, so neither jiff's `compatible` nor its `earlier` is the rule; `wall_clock_to_unix` computes it literally.
- Tests: `zip_times_test.rs` reads with a fixed UTC+2 zone and POSIX CET and US Eastern rules (`zip::parse_in`,
  `wall_clock_to_unix`), so they don't depend on the machine's.

## Index cache (`ArchiveIndexCache`)

A plain content cache keyed by `(path, size, mtime)`; hits are a cheap `Arc` clone. Any external edit changes size or
mtime, so it's a natural miss and re-parse — no explicit invalidation. `index_for_local` is **blocking** (stats the
file, parses on a miss); call it from `spawn_blocking`. No eviction policy here — the volume layer owns archive lifetime
(refcount + LRU) and can `clear()` on teardown.

## tar and 7z (read-only, multi-format core)

The read core serves three formats behind ONE tree + query surface. Only parsing and the per-entry read handle differ;
the Zip Slip sanitizer (`name.rs`), the synthetic-tree builder and DoS caps (`index.rs`), the byte-source seam
(`source.rs`), the cache, and `ArchiveEntryReader` are all format-agnostic.

**The generic seam.** Each format's `parse` produces a `Vec<(RawEntry, H)>` — a format-neutral `RawEntry`
(name/is_dir/is_symlink/size/mtime/encrypted) plus a per-format read handle `H`. `index::build_index<H>` runs the SAME
sanitize + `build_tree` + prune over any `H`, returning a `BuiltIndex<H>` the format wraps into an `EntryStore` variant.
`ArchiveIndex::open_read` looks the node up (dir → `IsADirectory`), then dispatches to the store. So a new format is a
new `parse` + producer + `EntryStore` arm; the tree, safety, and caps come for free. `ArchiveVolume` holds the
`ArchiveFormat` (decided from the path at resolve time) and threads it into every parse.

**Layering: nothing points back at `index`.** `raw.rs` is the leaf parser contract (`RawEntry`, `MAX_TREE_NODES`) that
the parsers and the index share. `EntryStore` (in `index.rs`) is the ONLY per-format dispatcher: it opens an entry
reader and, in `spawn_subtree_extract`, picks the one-pass producer, so `extract.rs` stays a format-free channel plus
consumer. `sidecars.rs` never sees the store: `ArchiveIndex::read_sidecar` checks the claimed size
(`LazySidecar::claimed_size_fits`), opens the entry, and hands the reader to `LazySidecar::read_capped`, which bounds
the decoder's actual output. So `index → {raw, sidecars, extract, zip, tar, sevenz}`, each parser → `{raw, extract}`,
and `sidecars → raw`. Why: `index.rs` used to be the vocabulary floor AND the dispatcher, so these five modules sat in
one `module-cycles` tangle (#421). A parser or `sidecars` importing from `index` re-welds it.

**Format detection (`format.rs`).** `format_for_name` is the single source of truth (both
`has_supported_archive_extension` and the FE mirror defer to it). It matches by NAME SUFFIX, longest-first, so `.tar.gz`
is a gzip tar (not the `.tar` its substring suggests, nor a bare `.gz` — a single compressed file with nothing to browse
is deliberately NOT an archive). The boundary detector (`../boundary.rs`) then confirms with per-format magic
(`bytes_match_archive_magic`): zip `PK`, gzip `1f 8b`, bzip2 `BZh`, xz `fd 37 7a 58 5a 00`, zstd `28 b5 2f fd`, 7z
`37 7a bc af 27 1c`, and — the one that isn't at offset 0 — a plain tar's `ustar` at offset 257, so the confirm reads a
512-byte prefix (`ARCHIVE_MAGIC_PREFIX_LEN`).

**Codecs — all pure-Rust, all pull-model `Read`, bounded memory (`format.rs::open_tar_decoder`).** gzip → `flate2`
(`miniz_oxide`), bzip2 → `bzip2` (pure `libbz2-rs-sys` default, no C libbz2), xz → `lzma-rust2`'s `XzReader` (the pure
streaming `.xz` reader `lzma-rs` lacks), zstd → `ruzstd`'s `StreamingDecoder`. Each handles concatenated members
(`gzip -c a b`). tar parsing/streaming rides the `tar` crate over a `SourceReader` (a `Read`+`Seek` cursor on the byte
source); 7z uses `sevenz-rust2`'s `ArchiveReader` (needs `Read`+`Seek`, hence `SourceReader`). LZMA/LZMA2 (the common 7z
codec) is built into `sevenz-rust2`; `bzip2`/`deflate`/`ppmd` are feature-enabled.

**7z decryption (`aes256` on).** A per-archive password threads through `sevenz.rs`'s `parse` AND every re-open
(`SevenZStore::open_read` → `stream_entry`, `stream_subtree`) — each takes `Option<&str>` and builds a `Password` (empty
⇒ plaintext). Two shapes: CONTENT-encrypted (`7z -mhe=off`) has a plaintext header, so `parse` (browsing) works with no
password and only extraction needs one; HEADER-encrypted (`7z -mhe=on`) encrypts the metadata, so `parse` itself needs
the password. `map_sevenz_err` types the crate's signals: `PasswordRequired` ⇒ `Encrypted` (the prompt), an unknown
coder ⇒ `Unsupported`, structural faults ⇒ `Corrupt`. Wrong-password is the subtle case: 7z AES has NO password verifier
(unlike zip AES), so a wrong password decrypts to garbage that first fails a downstream integrity check
(`ChecksumVerificationFailed`, mid-stream wrapped in `io::Error::other`). `map_sevenz_err_pw` / `map_stream_err` recover
the wrapped TYPED error (`io::Error::downcast`, never a message match) and — because a password WAS supplied — type it
`WrongPassword` rather than `Corrupt`; the pump helpers (`reader.rs`) take an io-error classifier so tar keeps plain
`ArchiveError::from` while 7z gets this password-aware mapping. Pinned by `multiformat_test`'s `sevenz_*_encrypted_*`
cases (content + header, right/wrong/no password, plus a solid-block subtree extract) and by the volume-layer
`header_encrypted_7z_*` tests. (Verified on sevenz-rust2 0.21.2, `aes256` on, against writer-built AES fixtures.)

**Access class — the sequential trap (`ArchiveFormat::is_sequential`, `Volume::extraction_is_sequential`).** A plain
`.tar` is RANDOM-access: `TarStore` records each member's data offset, so `open_read` seeks and streams the member's
exact bytes (no decompression). A COMPRESSED tar and 7z are SEQUENTIAL: there's no random access into the decoded
stream.

- **tar (compressed):** `open_read` prefix-decodes the whole stream from the start, matching entries by their sanitized
  name, and streams the target — O(prefix) per entry, bounded memory (data before the target is decoded and discarded).
- **7z:** the header (metadata, at the file end like zip's CD) builds the index with NO decompression. `open_read`
  drives `for_each_entries`; inside a SOLID block the entries share one decode stream, so an earlier entry must be fully
  CONSUMED (read to a sink) to advance the decoder to the target — skipping without reading desyncs it into a checksum
  failure. Reaching the target streams it, then stops.

**One-pass subtree extract (`extract.rs`).** A per-entry `open_read` re-decodes the prefix, so extracting a whole
subtree file-by-file would be O(n²). `ArchiveIndex::open_subtree_extract(inner_root, source)` decodes the stream ONCE
instead: a `spawn_blocking` producer (`tar::stream_subtree` / `sevenz::stream_subtree`) drives a single decoder and, for
each wanted FILE member in ARCHIVE order, emits a header frame then its data chunks through one bounded channel. The
consumer (`SubtreeExtractReader`) pulls members with `next_member()` and drains each with `next_chunk()`. Details that
make it correct and bounded:

- **Files only, never directories.** The wanted set is computed from the parsed tree (files under `inner_root`, each as
  the `SubtreeMember` the producer sends: its tree size, so it matches `scan_for_copy` totals, and its tree date, so an
  extracted file keeps it). Directories — synthetic ones with no archive entry, and empty explicit ones — carry no
  bytes, so the copy engine creates the destination folders from the tree and reserves the one decode pass for
  byte-carrying entries (see the copy planner in `crates/cmdr-operations/src/transfer/volume/DETAILS.md` § "One-pass
  sequential extract").
- **Early stop.** `stream_subtree` removes each delivered path from `wanted` and returns the moment it empties, so a
  subtree near the front of a large archive doesn't decode the tail. A not-wanted entry is still skipped through the one
  decoder (compressed tar) or read to a sink (7z solid block) — the honest single-pass cost of reaching later members.
- **Bounded memory + drop-cancel.** Same channel discipline as `ArchiveEntryReader`: `pump_chunks` bounds each chunk to
  `CHUNK_SIZE` and the channel to `CHANNEL_CAPACITY`, so peak memory is independent of the subtree size; dropping the
  reader closes the channel and the producer's next `send` fails, stopping the decode.
- **Random-access formats yield nothing.** A zip / plain-tar store has no producer (the planner never routes it here —
  it gates on `Volume::extraction_is_sequential`), so `spawn` drops the sink and the stream is empty.

**Remote (SMB/MTP).** tar/7z fall out of the remote seams naturally: `SourceReader` reads over any `ArchiveByteSource`,
including the parent-backed `VolumeByteSource`, so a remote tar/7z browses and extracts through the parent's ranged
reads with no new code. A compressed-tar index parse streams the whole file once over `read_range`; a 7z header parse
benefits from `TailCachedSource`. The plain-tar random-access path issues one `read_range` per member read.

## RAR (libarchive FFI)

Why the system libarchive, and the platform scope: `../../DETAILS.md` § "RAR through the system libarchive". Here, how
it works.

**`libarchive.rs`, the only `unsafe` in the reader.** `LibArchive` owns one `archive*` (RAR + RAR5 formats only) and one
`Box::into_raw`'d `CallbackData` per volume (a `SourceReader`, the block the read callback last handed out, the
callbacks' recorded failure, and whether the part's end was reached). The boxes are owned by the `LibArchive` before
`archive_read_new` runs, so every early return frees them; `Drop` frees the reader FIRST, then each box exactly once, so
the data outlives every callback. Read / skip / seek / switch / close callbacks are `extern "C"` and run inside
`catch_unwind`: a panic or an I/O error is recorded in the box and turns into the callback's error return (`-1` for
read, `ARCHIVE_FATAL` for seek, `0` for skip: libarchive's `client_skip_proxy` reads any skip return as a byte count, so
`0` makes it fall back to the read callback, which then reports the recorded failure), never an unwind into C. Neither
`Send` nor `Sync`: it lives and dies on one `spawn_blocking` thread.

**Multi-volume sets** (`volume_set.rs`). The volume layer finds the parts by name (`RarSetNaming`, walked by `PartWalk`
so the blocking local probe and the async remote one share the rules) and hands a `VolumeSetSource`: reads go to part 1,
and `ArchiveByteSource::volume_parts` lists every part. `LibArchive` registers part 1 with
`archive_read_set_callback_data` and appends the rest with `archive_read_append_callback_data`; libarchive moves to the
next node when a part's read callback returns `0` (`__archive_read_filter_ahead`), calling our switch callback, which
rewinds the part it moves to (as libarchive's own `file_switch` reopens a file), while a seek across parts probes each
with `SEEK_END` then positions with `SEEK_SET` (`__archive_read_filter_seek`). (Verified against libarchive v3.7.4
`archive.h` / `archive_read.c`, and on macOS 27.0.1 by `rar_multivolume_test.rs`: the 3-part fixture reads 20,111 B with
the SHA-256 that libarchive's own `archive_read_open_filenames` yields, 2026-11-06.)

**Errors by code, recorded failure, flag, and errno; never by text.** `classify` (unit-tested) ranks: the callback's
recorded I/O error (`ArchiveError::from`, so a short read is `Corrupt` and a live fault stays `Io`), a recorded panic
(`Corrupt`), the entry's `archive_entry_is_encrypted` (`EncryptedUnsupported`: no password could help, so it rejects
instead of prompting), a set whose LAST part's read callback reached its end
(`Corrupt("RAR: part N of the set is missing")`: libarchive wanted more than the gathered parts hold; a cut-short final
part reads the same way), `ENOMEM` (`TooLarge`), else `Corrupt` with `archive_error_string` as detail only. A
header-encrypted RAR4 is caught because `archive_read_next_header` hands back its freshly cleared entry even on
`ARCHIVE_FATAL`, with the encryption flag set. `read_data` refuses an encrypted entry up front.

**Shape.** `rar::parse` walks every header with `archive_read_data_skip` between them: a seek over a non-solid entry's
data (a 512-byte-block run lists the 14,617-byte `compress_normal` fixture reading 1,134 bytes), a decode for a solid
one. Names go through `build_index` (sanitizer, `MAX_TREE_NODES`, child-before-parent order, which the RAR4 fixtures
have). `RarStore::open_read` re-opens and walks to the first header whose sanitized name matches (like 7z);
`stream_subtree` walks once and streams wanted members in archive order, stopping when the set empties. A read pumps
`archive_read_data` in `CHUNK_SIZE` blocks.

**What the fixtures showed** (`rar_test.rs`, libarchive's own fixtures, `../../test-fixtures/rar/README.md`; verified on
macOS 27.0.1 / libarchive 3.7.4, 2026-11-06): a 60 % cut of each fixture fails the PARSE as `Corrupt` ("Truncated input
file", "Unsupported block header size"); a lone `part1.rar` handed over as a plain file lists its one file (20,111 B)
and its read fails as `Corrupt` ("Truncated RAR file data"), and as a set of one it names part 2 as missing; non-RAR
bytes are `Corrupt` ("Unrecognized archive format"); `encryption_header.rar` is `EncryptedUnsupported` at parse;
`encryption_data.rar` lists and is `EncryptedUnsupported` at read.

## .zfo (ISDS data-box message, via `cmdr-zfo`)

A `.zfo` is one signed container, so the arm in `zfo.rs` keeps no per-entry handle: `parse` reads and decodes the whole
file through `cmdr_zfo::read_folder` for the tree (names, sizes), and every `ZfoStore::open_read` decodes it again to
stream ONE entry. **Decision/Why:** the cached index stays metadata-only (the attachments are never held between reads,
so a 1,000-message pane doesn't pin them), at the cost of one decode per opened file. This is the one reader that
buffers whole entries, which the "never whole-entry buffered" rule normally forbids; it's bounded by `cmdr_zfo::Limits`
(160 MiB file, 50 MiB per attachment, 100 MiB total), and the file size is checked against the cap before any byte is
read. `From<ZfoError> for ArchiveError` types the failures: a size or count cap is `TooLarge`, a broken structure
`Corrupt`, non-ISDS XML `Unsupported`, a non-CMS file `NotAnArchive`. The format is random-access (`is_sequential` is
false), has no sidecars, never encrypts, and records no times or modes (`None`, not a plausible default). What the
folder holds, the verification stance, and the unverified ISDS element names: `crates/cmdr-zfo/DETAILS.md`.

## Datovka database (via `cmdr-datovka-db`)

The one arm whose tree is NOT built whole. `datovka.rs::parse` lists only the `messages` rows (a folder node per message
plus an About text), so a database of tens of thousands of messages opens without decoding an attachment. The nodes
UNDER a message folder come from `DatovkaStore`, which `ArchiveIndex::find` / `list` consult for a path two levels deep
(`folder/entry`); the tree never holds them. **Decision/Why:** a folder costs one message decode when first listed, and
the store keeps only the NAMES and SIZES of the last four folders (`META_SLOTS`), never bytes, so memory stays flat
however many folders are browsed. `open_read` decodes the one message again and streams one entry, like `.zfo`. A decode
failure is shown, not hidden: the folder then holds one `00 Could not read this message.txt`, so the listing, `get`, and
a read agree.

**Where SQLite may open the file.** Only a LOCAL disk (`host_fs::is_local_filesystem`: macOS `MNT_LOCAL`, Linux a list
of local file system magics; any doubt answers "not local"), and only through a source that knows its path
(`ArchiveByteSource::local_path`, answered by `LocalFileSource`). Everything else (a NAS mount, an SMB/SFTP/MTP parent
read through `read_range`, an unknown FUSE mount) is COPIED through the byte source into a private temp file (`0600`,
created exclusively, in the system temp dir, deleted when the index drops) and SQLite opens the copy. **Decision/Why:**
SQLite's locking over SMB or NFS corrupts databases and backups on a NAS are the main use, so refusing would defeat the
feature; reading the bytes once is safe because the original is never handed to SQLite. The copy is capped at 1 GiB
(`MAX_COPY_BYTES`); over it the answer is `TooLarge` with a message that says why and to copy the file to a local
folder. The index cache keeps the index (and so the copy and the open connection) until it evicts the entry or the
volume is dropped.

`From<DbError> for ArchiveError`: not SQLite or not a Datovka database is `NotAnArchive`, an unfinished journal or WAL
beside the file `Unsupported` (close Datovka first), a file SQLite can't read `Corrupt`, over a cap `TooLarge`.

## Testing

`test_fixtures.rs` (lives at the archive root, shared with the volume/mutation/watch tests) builds clean zips with the
`zip` crate (no checked-in blobs; `large_file(true)` for a real zip64 fixture) and byte-patches hostile variants
(traversal name via equal-length patch, encrypted GP flag, overstated EOCD record count, a central name cloaked from its
local header).

`archive_test.rs` covers parse + listing, synthetic dirs, Zip Slip quarantine, zip cloaking, the depth-bomb quarantine,
first-writer-wins file/dir collisions (both orders), the empty archive, a zip64 round-trip, encrypted/corrupt/not-an-
archive typed errors, streaming (bounded chunks + decompression correctness + truncated-entry error), stored reads, a
zstd (method 93) entry, concurrent reads, best-effort encoding, and cache hit/invalidation. `name.rs` and `index.rs`
carry pure unit tests for the sanitizer (incl. the depth cap) and the tree builder (incl. the node-count cap and the
collision orders).

`multiformat_test.rs` builds tar and 7z fixtures in memory (dev-only encoders: `tar`/`flate2`/`bzip2` writers,
`lzma-rust2`'s `XzWriter`, `zstd`, and `sevenz-rust2`'s `compress` feature — the shipped path stays decode-only) and
covers the tar synthetic tree, a per-codec round-trip (plain/gzip/bzip2/xz/zstd), bounded-chunk streaming, the tar Zip
Slip quarantine (a hostile `../evil.txt` injected as a raw ustar header), the symlink-extracts-to-nothing safety, and 7z
browse + solid-block extract of a later member. It also pins the ONE-PASS extractor: a `CountingSource` (counts offset-0
reads = decode passes) proves `open_subtree_extract` decodes a compressed tar / solid 7z subtree exactly once (not once
per file), delivers only the subtree's files, and round-trips a later chunk-spanning member. `format.rs` unit-tests
suffix detection and the sequential class.

`rar_test.rs` (macOS only) runs libarchive's RAR fixtures: exact listings, modes (incl. RAR5's read-only bit), stored,
compressed, and solid reads (the LAST solid entry by SHA-256), the one-pass subtree extract, both encryption shapes,
truncation, a failing and a panicking byte source, a lone multi-volume part, and the skip-not-read byte count.
`rar_multivolume_test.rs` lists, reads, and one-pass-extracts the 3-part set and names a missing part 2 or 3;
`volume_set_test.rs` pins the naming and the gathering rules.
