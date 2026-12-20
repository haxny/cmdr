//! RAR browse + extract tests (macOS only: the reader is the system libarchive),
//! driven over libarchive's own RAR fixtures (`test-fixtures/rar/README.md`).
//!
//! Names, sizes, modes, and entry counts come from the matching libarchive v3.7.4
//! test `.c` file. Content checks use a known prefix (the RAR4 `test.txt` is
//! "test text document\r\n", the HTML file starts `<!DOCTYPE HTML PUBLIC`) or the
//! SHA-256 of what `bsdtar -xO` (the same libarchive, which CRC-checks every entry
//! it extracts) yields for that entry.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use cmdr_fs::rt::Runtime;

use super::super::libarchive::LibArchive;
use super::super::{ArchiveByteSource, ArchiveError, ArchiveFormat, ArchiveIndex, BytesSource};

const RAR4_BASIC: &[u8] = include_bytes!("../../test-fixtures/rar/test_read_format_rar.rar");
const RAR4_COMPRESS_NORMAL: &[u8] = include_bytes!("../../test-fixtures/rar/test_read_format_rar_compress_normal.rar");
const RAR4_ENCRYPTED_DATA: &[u8] = include_bytes!("../../test-fixtures/rar/test_read_format_rar_encryption_data.rar");
const RAR4_ENCRYPTED_HEADER: &[u8] =
    include_bytes!("../../test-fixtures/rar/test_read_format_rar_encryption_header.rar");
const RAR4_MULTIVOLUME_PART1: &[u8] =
    include_bytes!("../../test-fixtures/rar/test_rar_multivolume_single_file.part1.rar");
const RAR5_MULTIPLE_FILES: &[u8] = include_bytes!("../../test-fixtures/rar/test_read_format_rar5_multiple_files.rar");
const RAR5_MULTIPLE_FILES_SOLID: &[u8] =
    include_bytes!("../../test-fixtures/rar/test_read_format_rar5_multiple_files_solid.rar");
const RAR5_SOLID: &[u8] = include_bytes!("../../test-fixtures/rar/test_read_format_rar5_solid.rar");
const RAR5_WIN32: &[u8] = include_bytes!("../../test-fixtures/rar/test_read_format_rar5_win32.rar");

fn source(bytes: &[u8]) -> Arc<dyn ArchiveByteSource> {
    Arc::new(BytesSource::new(bytes.to_vec()))
}

fn parse(bytes: &[u8]) -> Result<(ArchiveIndex, Arc<dyn ArchiveByteSource>), ArchiveError> {
    let src = source(bytes);
    let index = ArchiveIndex::parse(Arc::clone(&src), ArchiveFormat::Rar, None)?;
    Ok((index, src))
}

/// The error a parse that must fail returned.
fn parse_err(bytes: &[u8]) -> ArchiveError {
    match parse(bytes) {
        Ok(_) => panic!("parse unexpectedly succeeded"),
        Err(err) => err,
    }
}

/// `(name, size)` of every child of `dir`, in listing order (dirs first, then by name).
fn listing(index: &ArchiveIndex, dir: &str) -> Vec<(String, Option<u64>, bool)> {
    index
        .list(dir)
        .expect("dir lists")
        .into_iter()
        .map(|n| (n.name, n.size, n.is_dir))
        .collect()
}

async fn read_all(index: &ArchiveIndex, src: Arc<dyn ArchiveByteSource>, inner: &str) -> Result<Vec<u8>, ArchiveError> {
    let mut reader = index.open_read(inner, src, None, &Runtime::current())?;
    let mut out = Vec::new();
    while let Some(chunk) = reader.next_chunk().await {
        out.extend_from_slice(&chunk?);
    }
    Ok(out)
}

fn sha256_hex(bytes: &[u8]) -> String {
    // No hashing crate in this crate's graph: shell out to the system `shasum`,
    // which every macOS has.
    use std::io::Write as _;
    let mut child = std::process::Command::new("/usr/bin/shasum")
        .args(["-a", "256"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("spawn shasum");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(bytes)
        .expect("write to shasum");
    let out = child.wait_with_output().expect("shasum output");
    String::from_utf8(out.stdout).expect("utf8")[..64].to_string()
}

fn is_damage(err: &ArchiveError) -> bool {
    matches!(err, ArchiveError::Corrupt(_) | ArchiveError::Io(_))
}

// ---- Listing ---------------------------------------------------------------

#[test]
fn rar4_basic_lists_files_symlink_and_dirs_with_their_modes() {
    let (index, _src) = parse(RAR4_BASIC).expect("parse");
    assert_eq!(
        listing(&index, ""),
        vec![
            ("testdir".to_string(), None, true),
            ("testemptydir".to_string(), None, true),
            ("test.txt".to_string(), Some(20), false),
            ("testlink".to_string(), Some(0), false),
        ]
    );
    // The child comes BEFORE its parent in this archive; the tree still nests it.
    assert_eq!(
        listing(&index, "testdir"),
        vec![("test.txt".to_string(), Some(20), false)]
    );
    assert_eq!(listing(&index, "testemptydir"), Vec::new());

    let file = index.get("test.txt").expect("file");
    assert_eq!(file.mode, Some(0o644));
    let link = index.get("testlink").expect("symlink");
    assert!(link.is_symlink);
    // The explicit dir entry (after its child) still lands its recorded date.
    let dir = index.get("testdir").expect("dir");
    assert!(dir.modified.is_some(), "explicit dir entry carries its mtime");
    assert!(!index.has_encrypted_entries());
}

#[test]
fn rar4_compressed_lists_nested_files() {
    let (index, _src) = parse(RAR4_COMPRESS_NORMAL).expect("parse");
    assert_eq!(
        listing(&index, ""),
        vec![
            ("testdir".to_string(), None, true),
            ("testemptydir".to_string(), None, true),
            ("LibarchiveAddingTest.html".to_string(), Some(20111), false),
            ("testlink".to_string(), Some(0), false),
        ]
    );
    assert_eq!(
        listing(&index, "testdir"),
        vec![
            ("LibarchiveAddingTest.html".to_string(), Some(20111), false),
            ("test.txt".to_string(), Some(20), false),
        ]
    );
}

#[test]
fn rar5_plain_and_solid_list_four_files() {
    for bytes in [RAR5_MULTIPLE_FILES, RAR5_MULTIPLE_FILES_SOLID] {
        let (index, _src) = parse(bytes).expect("parse");
        let expected: Vec<_> = (1..=4).map(|i| (format!("test{i}.bin"), Some(4096), false)).collect();
        assert_eq!(listing(&index, ""), expected);
    }
}

#[test]
fn rar5_solid_lists_seven_files() {
    let (index, _src) = parse(RAR5_SOLID).expect("parse");
    let mut expected = vec![("test.bin".to_string(), Some(1200), false)];
    expected.extend((1..=6).map(|i| (format!("test{i}.bin"), Some(4096), false)));
    assert_eq!(listing(&index, ""), expected);
}

#[test]
fn rar5_win32_keeps_the_dir_and_the_read_only_bit() {
    let (index, _src) = parse(RAR5_WIN32).expect("parse");
    let dir = index.get("testdir").expect("dir");
    assert!(dir.is_dir);
    assert_eq!(index.get("test2.bin").expect("ro file").mode, Some(0o444));
    assert_eq!(index.get("test1.bin").expect("file").mode, Some(0o644));
    assert_eq!(index.get("test.bin").expect("file").size, Some(1200));
    assert_eq!(index.list("").expect("root").len(), 8);
}

// ---- Reading ---------------------------------------------------------------

#[tokio::test]
async fn rar4_reads_a_stored_file() {
    let (index, src) = parse(RAR4_BASIC).expect("parse");
    let data = read_all(&index, Arc::clone(&src), "test.txt").await.expect("read");
    assert_eq!(data, b"test text document\r\n");
    let nested = read_all(&index, src, "testdir/test.txt").await.expect("read nested");
    assert_eq!(nested, b"test text document\r\n");
}

#[tokio::test]
async fn rar4_reads_a_compressed_file() {
    let (index, src) = parse(RAR4_COMPRESS_NORMAL).expect("parse");
    let top = read_all(&index, Arc::clone(&src), "LibarchiveAddingTest.html")
        .await
        .expect("read");
    assert_eq!(top.len(), 20111);
    assert!(top.starts_with(b"<!DOCTYPE HTML PUBLIC"), "html prefix");
    let nested = read_all(&index, src, "testdir/LibarchiveAddingTest.html")
        .await
        .expect("read nested");
    assert_eq!(nested, top);
}

#[tokio::test]
async fn rar5_solid_reads_the_last_entry() {
    let (index, src) = parse(RAR5_SOLID).expect("parse");
    let last = read_all(&index, Arc::clone(&src), "test6.bin")
        .await
        .expect("read last");
    assert_eq!(last.len(), 4096);
    assert_eq!(
        sha256_hex(&last),
        "0b79ce23670b7c2e5a0d4b62f0de7b0c745522be9ed6a9ec70da6991c2f010f2"
    );
    let first = read_all(&index, src, "test.bin").await.expect("read first");
    assert_eq!(
        sha256_hex(&first),
        "588870a2dade35c2650fbb7898c9a9c7f21fce7c281198604e8d0c9737f2c375"
    );

    let (index, src) = parse(RAR5_MULTIPLE_FILES_SOLID).expect("parse");
    let last = read_all(&index, src, "test4.bin").await.expect("read last");
    assert_eq!(
        sha256_hex(&last),
        "2627f40180217252956edb9a426e8d3e344adaf89019d3bccbe04f6c3416dcdd"
    );
}

#[tokio::test]
async fn rar5_plain_reads_a_middle_entry() {
    let (index, src) = parse(RAR5_MULTIPLE_FILES).expect("parse");
    let data = read_all(&index, src, "test3.bin").await.expect("read");
    assert_eq!(data.len(), 4096);
}

#[tokio::test]
async fn reading_a_directory_or_a_missing_entry_is_typed() {
    let (index, src) = parse(RAR4_BASIC).expect("parse");
    assert!(matches!(
        index.open_read("testdir", Arc::clone(&src), None, &Runtime::current()),
        Err(ArchiveError::IsADirectory(_))
    ));
    assert!(matches!(
        index.open_read("nope.txt", src, None, &Runtime::current()),
        Err(ArchiveError::NotFound(_))
    ));
}

#[tokio::test]
async fn one_pass_subtree_extract_streams_a_directory() {
    let (index, src) = parse(RAR4_COMPRESS_NORMAL).expect("parse");
    let mut reader = index.open_subtree_extract("testdir", src, None, &Runtime::current());
    let mut got: HashMap<String, Vec<u8>> = HashMap::new();
    while let Some(member) = reader.next_member().await.expect("next_member") {
        let mut data = Vec::new();
        while let Some(chunk) = reader.next_chunk().await.expect("next_chunk") {
            data.extend_from_slice(&chunk);
        }
        got.insert(member.inner_path, data);
    }
    assert_eq!(got.len(), 2);
    assert_eq!(got["testdir/test.txt"], b"test text document\r\n");
    assert_eq!(got["testdir/LibarchiveAddingTest.html"].len(), 20111);
}

#[tokio::test]
async fn one_pass_subtree_extract_over_a_solid_archive_reads_every_file() {
    let (index, src) = parse(RAR5_SOLID).expect("parse");
    let mut reader = index.open_subtree_extract("", src, None, &Runtime::current());
    let mut got: HashMap<String, usize> = HashMap::new();
    while let Some(member) = reader.next_member().await.expect("next_member") {
        let mut len = 0;
        while let Some(chunk) = reader.next_chunk().await.expect("next_chunk") {
            len += chunk.len();
        }
        got.insert(member.inner_path, len);
    }
    assert_eq!(got.len(), 7);
    assert_eq!(got["test.bin"], 1200);
    assert_eq!(got["test6.bin"], 4096);
}

// ---- Encryption ------------------------------------------------------------

#[tokio::test]
async fn data_encrypted_rar_lists_but_reading_is_refused_without_a_prompt() {
    let (index, src) = parse(RAR4_ENCRYPTED_DATA).expect("headers are plaintext, so it lists");
    assert_eq!(
        listing(&index, ""),
        vec![
            ("bar.txt".to_string(), Some(16), false),
            ("foo.txt".to_string(), Some(16), false),
        ]
    );
    assert!(index.has_encrypted_entries());
    assert!(index.get("foo.txt").expect("file").encrypted);
    let err = read_all(&index, Arc::clone(&src), "foo.txt")
        .await
        .expect_err("encrypted");
    assert_eq!(err, ArchiveError::EncryptedUnsupported);

    let mut reader = index.open_subtree_extract("", src, None, &Runtime::current());
    let mut saw_encrypted = false;
    loop {
        match reader.next_member().await {
            Ok(Some(_)) => {
                if let Err(err) = reader.next_chunk().await {
                    saw_encrypted = err == ArchiveError::EncryptedUnsupported;
                    break;
                }
            }
            Ok(None) => break,
            Err(err) => {
                saw_encrypted = err == ArchiveError::EncryptedUnsupported;
                break;
            }
        }
    }
    assert!(
        saw_encrypted,
        "the subtree extract reports the typed EncryptedUnsupported signal"
    );
}

#[test]
fn header_encrypted_rar_is_refused_at_parse_without_a_prompt() {
    let err = parse_err(RAR4_ENCRYPTED_HEADER);
    assert_eq!(err, ArchiveError::EncryptedUnsupported);
}

// ---- Damage, hostile sources -----------------------------------------------

#[tokio::test]
async fn a_truncated_rar_fails_as_damage_without_panicking() {
    for bytes in [RAR4_COMPRESS_NORMAL, RAR5_SOLID, RAR5_MULTIPLE_FILES, RAR4_BASIC] {
        let cut = &bytes[..bytes.len() * 6 / 10];
        match parse(cut) {
            Err(err) => assert!(is_damage(&err), "parse error must be damage, got {err:?}"),
            Ok((index, src)) => {
                // The listing survived the cut; the data past it must not.
                let mut failures = 0;
                let files: Vec<String> = index
                    .list("")
                    .expect("root")
                    .into_iter()
                    .filter(|n| !n.is_dir && !n.is_symlink)
                    .map(|n| n.path)
                    .collect();
                for path in files {
                    if let Err(err) = read_all(&index, Arc::clone(&src), &path).await {
                        assert!(is_damage(&err), "read error must be damage, got {err:?}");
                        failures += 1;
                    }
                }
                assert!(failures > 0, "some entry lies past the cut");
            }
        }
    }
}

#[test]
fn bytes_that_are_not_a_rar_fail_cleanly() {
    let err = parse_err(b"definitely not a rar archive, just text");
    assert!(
        matches!(err, ArchiveError::Corrupt(_) | ArchiveError::NotAnArchive),
        "got {err:?}"
    );
    let err = parse_err(&[]);
    assert!(
        matches!(err, ArchiveError::Corrupt(_) | ArchiveError::NotAnArchive),
        "got {err:?}"
    );
}

/// A byte source that fails every read with a live I/O fault.
struct FailingSource;

impl ArchiveByteSource for FailingSource {
    fn size(&self) -> u64 {
        4096
    }
    fn read_at(&self, _offset: u64, _buf: &mut [u8]) -> std::io::Result<usize> {
        Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, "denied"))
    }
}

/// A byte source whose reads panic: the callback must not unwind into C.
struct PanickingSource;

impl ArchiveByteSource for PanickingSource {
    fn size(&self) -> u64 {
        4096
    }
    fn read_at(&self, _offset: u64, _buf: &mut [u8]) -> std::io::Result<usize> {
        panic!("byte source exploded");
    }
}

#[test]
fn a_failing_byte_source_surfaces_as_typed_io() {
    let err = ArchiveIndex::parse(Arc::new(FailingSource), ArchiveFormat::Rar, None).expect_err("io");
    assert!(matches!(err, ArchiveError::Io(_)), "got {err:?}");
}

#[test]
fn a_panicking_byte_source_is_caught_at_the_callback() {
    let err = ArchiveIndex::parse(Arc::new(PanickingSource), ArchiveFormat::Rar, None).expect_err("panic");
    assert!(is_damage(&err), "got {err:?}");
}

// ---- Multi-volume: one part handed over as a plain file must not hang or panic --
// (sets proper: `rar_multivolume_test.rs`)

#[tokio::test]
async fn a_lone_multivolume_part_lists_and_fails_its_read_cleanly() {
    let result = tokio::time::timeout(std::time::Duration::from_secs(10), async {
        let (index, src) = parse(RAR4_MULTIVOLUME_PART1)?;
        let node = index.get("LibarchiveAddingTest.html").expect("listed");
        assert_eq!(node.size, Some(20111));
        read_all(&index, src, "LibarchiveAddingTest.html").await
    })
    .await
    .expect("no hang");
    match result {
        Err(err) => assert!(
            matches!(err, ArchiveError::Corrupt(_) | ArchiveError::Unsupported(_)),
            "got {err:?}"
        ),
        Ok(data) => panic!("one part of three can't hold all 20111 bytes, got {}", data.len()),
    }
}

// ---- Remote/slow sources: skipping, not reading ----------------------------

/// Counts every byte the reader pulls from the source.
struct CountingSource {
    inner: BytesSource,
    bytes_read: Arc<AtomicU64>,
}

impl ArchiveByteSource for CountingSource {
    fn size(&self) -> u64 {
        self.inner.size()
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read_at(offset, buf)?;
        self.bytes_read.fetch_add(n as u64, Ordering::SeqCst);
        Ok(n)
    }
}

#[test]
fn listing_a_non_solid_rar_skips_entry_data_instead_of_reading_it() {
    let bytes_read = Arc::new(AtomicU64::new(0));
    let src: Arc<dyn ArchiveByteSource> = Arc::new(CountingSource {
        inner: BytesSource::new(RAR4_COMPRESS_NORMAL.to_vec()),
        bytes_read: Arc::clone(&bytes_read),
    });
    // A small block, so the test can tell a skip from a read on a 14 KB fixture.
    let mut archive = LibArchive::open_with_block_size(src, 512).expect("open");
    let mut names = Vec::new();
    while let Some(meta) = archive.next_entry().expect("next") {
        names.push(meta.path);
        archive.skip_data().expect("skip");
    }
    assert_eq!(names.len(), 6);
    let read = bytes_read.load(Ordering::SeqCst);
    assert!(
        read < RAR4_COMPRESS_NORMAL.len() as u64 / 2,
        "listing read {read} of {} bytes; entry data must be skipped",
        RAR4_COMPRESS_NORMAL.len()
    );
}
