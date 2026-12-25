//! Disc images end to end: what macOS's `hdiutil makehybrid` wrote (Rock Ridge,
//! Joliet, UDF, and a bridge of them), and damaged or hostile images failing
//! typed.

use std::io::Read as _;
use std::sync::Arc;

use cmdr_fs::rt::Runtime;

use super::*;
use crate::{ArchiveFormat, ArchiveIndex, BytesSource};

const BRIDGE: &[u8] = include_bytes!("../../test-fixtures/iso/bridge.iso.gz");
const JOLIET: &[u8] = include_bytes!("../../test-fixtures/iso/joliet.iso.gz");
const PLAIN: &[u8] = include_bytes!("../../test-fixtures/iso/plain.iso.gz");
const UDF: &[u8] = include_bytes!("../../test-fixtures/iso/udf.iso.gz");

const DIR: &str = "Spisy a přílohy";
const LONG: &str = "Spisy a přílohy/Žluťoučký kůň úpěl ďábelské ódy, hodně dlouhé jméno souboru.txt";
const DEEP: &str = "Spisy a přílohy/druhá úroveň/třetí/deep.txt";

fn image(gz: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(gz)
        .read_to_end(&mut out)
        .expect("a committed fixture");
    out
}

/// `bytes` without its Rock Ridge announcement, so the next tree down is read.
fn without_rock_ridge(mut bytes: Vec<u8>) -> Vec<u8> {
    for at in 0..bytes.len() - 6 {
        if bytes[at..at + 6] == *b"SP\x07\x01\xbe\xef" {
            bytes[at] = b'X';
        }
    }
    bytes
}

fn index_of(bytes: Vec<u8>) -> Result<(ArchiveIndex, Arc<dyn ArchiveByteSource>), ArchiveError> {
    let source: Arc<dyn ArchiveByteSource> = Arc::new(BytesSource::new(bytes));
    let index = ArchiveIndex::parse(Arc::clone(&source), ArchiveFormat::Iso, None)?;
    Ok((index, source))
}

/// The files' names, macOS's `.DS_Store` litter apart.
fn names(index: &ArchiveIndex, dir: &str) -> Vec<String> {
    let mut names: Vec<String> = index
        .list(dir)
        .expect("a folder")
        .into_iter()
        .map(|node| node.name)
        .filter(|name| name != ".DS_Store")
        .collect();
    names.sort();
    names
}

async fn read_all(
    index: &ArchiveIndex,
    source: Arc<dyn ArchiveByteSource>,
    inner: &str,
) -> Result<Vec<u8>, ArchiveError> {
    let mut reader = index.open_read(inner, source, None, &Runtime::current())?;
    let mut out = Vec::new();
    while let Some(chunk) = reader.next_chunk().await {
        out.extend_from_slice(&chunk?);
    }
    Ok(out)
}

fn big() -> Vec<u8> {
    (0..200_000u32).map(|i| ((i * 7 + i / 251) % 256) as u8).collect()
}

async fn reads_the_whole_tree(bytes: Vec<u8>) {
    let (index, source) = index_of(bytes).expect("a disc image");
    let root = names(&index, "");
    for name in [DIR, "big.bin", "empty.txt", "hello.txt"] {
        assert!(root.iter().any(|n| n == name), "{name} in {root:?}");
    }
    let hello = read_all(&index, Arc::clone(&source), "hello.txt").await.expect("hello");
    assert_eq!(hello, b"hello from test_user_1\n");
    assert_eq!(
        read_all(&index, Arc::clone(&source), "big.bin").await.expect("big"),
        big()
    );
    assert_eq!(
        read_all(&index, Arc::clone(&source), "empty.txt").await.expect("empty"),
        b""
    );
    assert_eq!(
        read_all(&index, Arc::clone(&source), LONG).await.expect("long name"),
        "Příliš žluťoučký kůň\n".as_bytes()
    );
    assert_eq!(read_all(&index, source, DEEP).await.expect("deep"), b"deep\n");
}

/// A disc with no Joliet tree and no Rock Ridge names has only the short capitals.
#[tokio::test]
async fn a_plain_disc_lists_its_short_names_and_reads() {
    let (index, source) = index_of(image(PLAIN)).expect("a disc image");
    assert!(names(&index, "").iter().any(|name| name == "HELLO.TXT"));
    let hello = read_all(&index, source, "HELLO.TXT").await.expect("hello");
    assert_eq!(hello, b"hello from test_user_1\n");
}

/// What `hdiutil` writes: Rock Ridge announced, the real names in Joliet.
#[tokio::test]
async fn a_joliet_disc_that_announces_rock_ridge_keeps_its_long_names() {
    reads_the_whole_tree(image(JOLIET)).await;
}

#[tokio::test]
async fn a_joliet_disc_lists_and_reads() {
    reads_the_whole_tree(without_rock_ridge(image(JOLIET))).await;
}

#[tokio::test]
async fn a_udf_disc_lists_and_reads() {
    reads_the_whole_tree(image(UDF)).await;
}

#[test]
fn a_udf_link_lists_as_a_link() {
    let (index, _source) = index_of(image(UDF)).expect("a disc image");
    let link = index
        .list("")
        .expect("the root")
        .into_iter()
        .find(|node| node.name == "link-to-hello");
    assert!(link.expect("the link").is_symlink);
}

#[tokio::test]
async fn a_bridge_disc_lists_and_reads() {
    reads_the_whole_tree(image(BRIDGE)).await;
}

#[test]
fn a_disc_image_is_known_by_its_first_descriptor() {
    for gz in [PLAIN, JOLIET, UDF, BRIDGE] {
        let bytes = image(gz);
        assert!(starts_a_disc_image(&bytes[..ISO_MAGIC_PREFIX_LEN]));
        assert!(!starts_a_disc_image(&bytes[..512]));
    }
    assert!(!starts_a_disc_image(&vec![0; ISO_MAGIC_PREFIX_LEN]));
}

#[test]
fn a_file_that_is_no_disc_says_so() {
    assert!(matches!(index_of(vec![0; 100_000]), Err(ArchiveError::NotAnArchive)));
    assert!(matches!(index_of(Vec::new()), Err(ArchiveError::NotAnArchive)));
}

#[tokio::test]
async fn a_cut_off_image_fails_its_read_and_never_gives_short_bytes() {
    let full = image(PLAIN);
    let needle = &big()[..64];
    let at = full.windows(64).position(|w| w == needle).expect("big.bin's bytes");
    let (index, source) = index_of(full[..at + 1000].to_vec()).expect("the folders come first");
    assert!(read_all(&index, source, "big.bin").await.is_err());
}

#[test]
fn a_folder_that_contains_itself_is_walked_once() {
    let mut bytes = without_rock_ridge(image(JOLIET));
    // Joliet's root: the supplementary descriptor's root record.
    let svd = (16..32)
        .map(|sector| sector * 2048)
        .find(|&at| bytes[at] == 2)
        .expect("a Joliet descriptor");
    let root = le32(&bytes[svd..], 158) as usize * 2048;
    let root_extent = bytes[svd + 158..svd + 166].to_vec();
    // Point every folder record in the root back at the root.
    let mut at = root;
    while bytes[at] != 0 {
        let len = usize::from(bytes[at]);
        let is_child = !(bytes[at + 32] == 1 && bytes[at + 33] <= 1);
        if bytes[at + 25] & 2 != 0 && is_child {
            bytes[at + 2..at + 10].copy_from_slice(&root_extent);
        }
        at += len;
    }
    index_of(bytes).expect("a loop ends the walk, it doesn't hang it");
}

/// Damage anywhere in the file system must end in a tree or a typed error.
#[test]
fn damaged_images_never_panic() {
    for gz in [PLAIN, JOLIET, UDF] {
        let good = image(gz);
        let joliet = without_rock_ridge(good.clone());
        for base in [&good, &joliet] {
            let mut state = 0x2545_f491_4f6c_dd1du64;
            for _ in 0..300 {
                let mut bytes = base.clone();
                for _ in 0..24 {
                    state ^= state << 13;
                    state ^= state >> 7;
                    state ^= state << 17;
                    // Past the system area, where the structures are.
                    let span = bytes.len() - 32 * 1024;
                    let at = 32 * 1024 + (state as usize % span.min(512 * 1024));
                    bytes[at] = (state >> 32) as u8;
                }
                let _ = index_of(bytes);
            }
        }
    }
}

#[test]
fn a_name_never_forges_a_folder_level() {
    assert_eq!(join("a", "b/c"), "a/b_c");
    assert_eq!(join("", "../x"), ".._x");
}

#[test]
fn recorded_times_read_as_unix_seconds() {
    assert_eq!(unix_time((1970, 1, 1), (0, 0, 0), 0), Some(0));
    assert_eq!(unix_time((2026, 12, 25), (12, 0, 0), 60), Some(1_798_196_400));
    assert_eq!(unix_time((2026, 13, 1), (0, 0, 0), 0), None);
}
