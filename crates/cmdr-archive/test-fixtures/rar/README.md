# RAR fixtures

Small RAR archives for the RAR reader tests. All come unmodified from libarchive's own test suite.

- Source: <https://github.com/libarchive/libarchive>, tag `v3.7.4`, directory `libarchive/test/`. Each file there is
  `<name>.uu`; decoded with `uudecode`.
- Licence: BSD-2-Clause (libarchive, Copyright the libarchive contributors).
- Nothing here was made with RAR or UnRAR tooling. No RAR/UnRAR code is in this repo.
- Listings below are from `bsdtar -tvf` (libarchive 3.7.4, the system library the reader uses). Expected values in the
  "assertions" lines come from the matching libarchive test `.c` file at the same tag.

| Fixture                                                     | Generation                                  | Source in libarchive v3.7.4                                      | Size                 |
| ----------------------------------------------------------- | ------------------------------------------- | ---------------------------------------------------------------- | -------------------- |
| `test_read_format_rar.rar`                                  | RAR4, plain                                 | `test_read_format_rar.rar.uu`, test `test_read_format_rar_basic` | 336 B                |
| `test_read_format_rar_compress_normal.rar`                  | RAR4, compressed, with dirs                 | `test_read_format_rar_compress_normal.rar.uu`                    | 14617 B              |
| `test_read_format_rar5_multiple_files.rar`                  | RAR5, plain                                 | `test_read_format_rar5_multiple_files.rar.uu`                    | 1656 B               |
| `test_read_format_rar5_multiple_files_solid.rar`            | RAR5, solid                                 | `test_read_format_rar5_multiple_files_solid.rar.uu`              | 677 B                |
| `test_read_format_rar5_solid.rar`                           | RAR5, solid, 7 files                        | `test_read_format_rar5_solid.rar.uu`                             | 1050 B               |
| `test_read_format_rar5_win32.rar`                           | RAR5, directory entry plus read-only file   | `test_read_format_rar5_win32.rar.uu`                             | 2968 B               |
| `test_read_format_rar_encryption_data.rar`                  | RAR4, file data encrypted, headers readable | `test_read_format_rar_encryption_data.rar.uu`                    | 185 B                |
| `test_read_format_rar_encryption_header.rar`                | RAR4, headers encrypted (AES-256)           | `test_read_format_rar_encryption_header.rar.uu`                  | 220 B                |
| `test_rar_multivolume_single_file.part1.rar` .. `part3.rar` | RAR4, 3-volume set, one stored file         | `test_rar_multivolume_single_file.part{1,2,3}.rar.uu`            | 7000 + 7000 + 6432 B |

## Gaps

- No RAR4 solid archive exists in libarchive's suite (checked every RAR4 fixture's main header flags), so RAR4 solid is
  not covered. RAR5 solid is.
- No RAR5 fixture has files nested inside a directory. The RAR4 `test_read_format_rar.rar` and `..._compress_normal.rar`
  carry the `testdir/` tree; RAR5 only has the bare `testdir` entry in `..._win32.rar`.
- The multi-volume set is RAR4 only (the RAR5 sets are 12 to 21 KB per part, 8 parts).

## Expected contents (bsdtar order = archive order)

### `test_read_format_rar.rar`

```
-rw-r--r--  20 test.txt
lrwxrwxrwx   0 testlink -> test.txt
-rw-r--r--  20 testdir/test.txt
drwxr-xr-x   0 testdir
drwxr-xr-x   0 testemptydir
```

Assertions (`test_read_format_rar_basic`): modes 33188 (file), 41471 (symlink), 16877 (dir); `test.txt` and
`testdir/test.txt` are 20 bytes; 5 entries. Note `testdir/test.txt` comes BEFORE its parent `testdir`, so the tree
builder must not rely on parent-first order.

### `test_read_format_rar_compress_normal.rar`

```
-rw-r--r--  20111 LibarchiveAddingTest.html
lrwxrwxrwx      0 testlink -> LibarchiveAddingTest.html
-rw-r--r--     20 testdir/test.txt
-rw-r--r--  20111 testdir/LibarchiveAddingTest.html
drwxr-xr-x      0 testdir
drwxr-xr-x      0 testemptydir
```

### `test_read_format_rar5_multiple_files.rar` and `..._multiple_files_solid.rar`

Same contents in both (test `test_read_format_rar5_multiple_files[_solid]`): four files `test1.bin`, `test2.bin`,
`test3.bin`, `test4.bin`, each 4096 bytes, then EOF.

### `test_read_format_rar5_solid.rar`

`test.bin` (1200), `test1.bin` .. `test6.bin` (4096 each); 7 entries (`test_read_format_rar5_solid_skip_*`).

### `test_read_format_rar5_win32.rar`

```
drwxr-xr-x     0 testdir        (mode AE_IFDIR | 0755)
-rw-r--r--  1200 test.bin       (0644)
-rw-r--r--  4096 test1.bin      (0644)
-r--r--r--  4096 test2.bin      (0444, read-only)
-rw-r--r--  4096 test3.bin .. test6.bin  (0644)
```

(`test_read_format_rar5_extract_win32`.)

### `test_read_format_rar_encryption_data.rar`

Password `12345678` (`test_read_format_rar_encryption_data`). Headers are NOT encrypted:

```
-rw-rw-r--  16 foo.txt   (data encrypted)
-rw-rw-r--  16 bar.txt   (data encrypted)
```

Listing works; reading data without a passphrase is fatal in libarchive. 2 entries. System bsdtar lists it, but
extraction fails even with `--passphrase 12345678` ("Prefix found: Inappropriate file type or format"): treat entries as
encrypted and refuse extraction.

### `test_read_format_rar_encryption_header.rar`

Password `12345678`, AES-256, headers ARE encrypted (`test_read_format_rar_encryption_header`). Names cannot be listed.
System bsdtar: `RAR encryption support unavailable.` The reader should surface a clean "encrypted / unsupported" error,
never panic.

### `test_rar_multivolume_single_file.part1.rar` .. `part3.rar`

One stored file across three volumes (`test_read_format_rar_multivolume_stored_file`): `LibarchiveAddingTest.html`,
20111 bytes, mode 33188, ends with `<P STYLE="margin-bottom: 0in"><BR>\n</P>\n</BODY>\n</HTML>` (no final newline); 1
entry. Its SHA-256 is `ee16390e87152d7dec632ae2b37566da6135966e46b5166e6f40a1c827fa61ad`, the same file as in
`..._compress_normal.rar` (both by libarchive 3.7.4: `archive_read_open_filenames` over the three parts, and
`bsdtar -xO`, 2026-11-06). The libarchive test opens all three parts together (`archive_read_open_filenames`);
`bsdtar -tvf` on one part lists the same name and size, but reading data needs every part.

## SHA-256

```
54769cdaa6aeac494b9ba580804598369ba240f61550620434e08350e4428ec2  test_rar_multivolume_single_file.part1.rar
9dd6b28d2fdf0d012390259548cc86be9535ee6eb5ec630c99fbb5dc8d037ed1  test_rar_multivolume_single_file.part2.rar
7d72ef6e876e98e6a317b7e534c0285615a2953543e68135a8a0dcc94b41cf21  test_rar_multivolume_single_file.part3.rar
7d32e2ef511d0ade372345440838165df828197eff4d7816880dafde690cce03  test_read_format_rar_compress_normal.rar
84ba9afcf0673aab0d1421d931e76a19294b12117483879c4b58598d3d71e83e  test_read_format_rar_encryption_data.rar
67fa99d6f1d07d6dce56da85d22cd6271c16fbc7aad5efc6046b30425cc799b0  test_read_format_rar_encryption_header.rar
d421b86f6290aefad61b2a36737253b2b30fe27c156bd95abfc230f24fe0307e  test_read_format_rar.rar
0aa2c652c06304dedd93019663c1d52d5e85055d5fdb8045bfcc4345b90b4a0f  test_read_format_rar5_multiple_files_solid.rar
65305723965a55a89b7e120d54807c6ae30b69532712aa20d3934296799e923b  test_read_format_rar5_multiple_files.rar
1149dda288494ab6c954d0e3f2a8831318aaf9c69e7da741729bb0c681f924b5  test_read_format_rar5_solid.rar
f33f17c7b3f1a623bba4f81b41565860ae9f1589dfaf7386e62a520543390c49  test_read_format_rar5_win32.rar
```
