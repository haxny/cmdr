//! Multi-volume RAR sets (macOS only: the reader is the system libarchive),
//! over libarchive's own 3-part RAR4 fixture (`test-fixtures/rar/README.md`).
//!
//! The expected SHA-256 is what libarchive's `archive_read_open_filenames` over
//! all three parts yields (the same library, CRC-checked), and it equals the
//! `LibarchiveAddingTest.html` inside `test_read_format_rar_compress_normal.rar`.

use std::sync::Arc;
use std::time::Duration;

use cmdr_fs::rt::Runtime;

use super::super::extract::SubtreeMember;
use super::super::volume_set::VolumeSetSource;
use super::super::{ArchiveByteSource, ArchiveError, ArchiveFormat, ArchiveIndex, BytesSource};

const PART1: &[u8] = include_bytes!("../../test-fixtures/rar/test_rar_multivolume_single_file.part1.rar");
const PART2: &[u8] = include_bytes!("../../test-fixtures/rar/test_rar_multivolume_single_file.part2.rar");
const PART3: &[u8] = include_bytes!("../../test-fixtures/rar/test_rar_multivolume_single_file.part3.rar");

const NAME: &str = "LibarchiveAddingTest.html";
const SIZE: u64 = 20111;
const SHA256: &str = "ee16390e87152d7dec632ae2b37566da6135966e46b5166e6f40a1c827fa61ad";

fn bytes(b: &[u8]) -> Arc<dyn ArchiveByteSource> {
    Arc::new(BytesSource::new(b.to_vec()))
}

fn set(parts: &[&[u8]]) -> Arc<dyn ArchiveByteSource> {
    let (first, rest) = parts.split_first().expect("at least part 1");
    Arc::new(VolumeSetSource::new(
        bytes(first),
        rest.iter().map(|p| bytes(p)).collect(),
    ))
}

async fn read_entry(src: Arc<dyn ArchiveByteSource>) -> Result<Vec<u8>, ArchiveError> {
    tokio::time::timeout(Duration::from_secs(10), async {
        let index = ArchiveIndex::parse(Arc::clone(&src), ArchiveFormat::Rar, None)?;
        let mut reader = index.open_read(NAME, src, None, &Runtime::current())?;
        let mut out = Vec::new();
        while let Some(chunk) = reader.next_chunk().await {
            out.extend_from_slice(&chunk?);
        }
        Ok(out)
    })
    .await
    .expect("never hangs")
}

fn sha256_hex(data: &[u8]) -> String {
    use std::io::Write as _;
    let mut child = std::process::Command::new("/usr/bin/shasum")
        .args(["-a", "256"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("spawn shasum");
    child.stdin.take().expect("stdin").write_all(data).expect("feed shasum");
    let out = child.wait_with_output().expect("shasum output");
    String::from_utf8_lossy(&out.stdout)
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .to_string()
}

#[test]
fn a_set_lists_the_spanning_entry_with_its_full_size() {
    let index = ArchiveIndex::parse(set(&[PART1, PART2, PART3]), ArchiveFormat::Rar, None).expect("parse");
    let names: Vec<String> = index.list("").expect("root").into_iter().map(|n| n.name).collect();
    assert_eq!(names, [NAME]);
    assert_eq!(index.get(NAME).expect("listed").size, Some(SIZE));
}

#[tokio::test]
async fn a_set_reads_the_spanning_entry_in_full() {
    let data = read_entry(set(&[PART1, PART2, PART3]))
        .await
        .expect("read the whole set");
    assert_eq!(data.len() as u64, SIZE);
    assert_eq!(sha256_hex(&data), SHA256);
}

#[tokio::test]
async fn a_missing_later_part_is_named() {
    let err = read_entry(set(&[PART1, PART2])).await.expect_err("part 3 is gone");
    assert_eq!(err, ArchiveError::Corrupt("RAR: part 3 of the set is missing".into()));
}

#[tokio::test]
async fn a_lone_part_one_names_part_two() {
    let err = read_entry(set(&[PART1])).await.expect_err("parts 2 and 3 are gone");
    assert_eq!(err, ArchiveError::Corrupt("RAR: part 2 of the set is missing".into()));
}

#[tokio::test]
async fn a_set_streams_through_the_one_pass_extract() {
    let src = set(&[PART1, PART2, PART3]);
    let index = ArchiveIndex::parse(Arc::clone(&src), ArchiveFormat::Rar, None).expect("parse");
    let mut extract = index.open_subtree_extract("", src, None, &Runtime::current());
    let mut total: Vec<u8> = Vec::new();
    let mut members: Vec<SubtreeMember> = Vec::new();
    tokio::time::timeout(Duration::from_secs(10), async {
        while let Some(member) = extract.next_member().await.expect("member") {
            members.push(member);
            while let Some(chunk) = extract.next_chunk().await.expect("chunk") {
                total.extend_from_slice(&chunk);
            }
        }
    })
    .await
    .expect("never hangs");
    assert_eq!(members.len(), 1);
    assert_eq!(sha256_hex(&total), SHA256);
}
