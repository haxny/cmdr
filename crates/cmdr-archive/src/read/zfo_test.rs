//! The `.zfo` reading arm: the tree it builds from a synthetic data-box file, the
//! bytes each entry streams, and the typed errors for hostile or broken input.

use std::sync::Arc;

use cmdr_fs::rt::Runtime;
use cmdr_zfo::test_fixtures::{FakeFile, Lengths, cms_wrapping, message_xml, receipt_xml};

use crate::read::{ArchiveByteSource, ArchiveError, ArchiveFormat, ArchiveIndex, BytesSource};

fn source(bytes: Vec<u8>) -> Arc<dyn ArchiveByteSource> {
    Arc::new(BytesSource::new(bytes))
}

fn two_attachments(style: Lengths) -> Vec<u8> {
    let xml = message_xml(&[
        FakeFile {
            name: "Žádost.pdf",
            bytes: b"%PDF fake",
        },
        FakeFile {
            name: "příloha.txt",
            bytes: "obsah".as_bytes(),
        },
    ]);
    cms_wrapping(xml.as_bytes(), style)
}

async fn read(index: &ArchiveIndex, path: &str, src: &Arc<dyn ArchiveByteSource>) -> Vec<u8> {
    let mut reader = index
        .open_read(path, Arc::clone(src), None, &Runtime::current())
        .expect("opens");
    let mut out = Vec::new();
    while let Some(chunk) = reader.next_chunk().await {
        out.extend_from_slice(&chunk.expect("chunk"));
    }
    out
}

#[tokio::test]
async fn a_message_lists_its_files_flat_with_sizes_and_reads_each_back() {
    for style in [Lengths::Definite, Lengths::Indefinite, Lengths::ChunkedIndefinite] {
        let src = source(two_attachments(style));
        let index = ArchiveIndex::parse(Arc::clone(&src), ArchiveFormat::Zfo, None).expect("parses");
        let listed = index.list("").expect("root lists");
        let names: Vec<&str> = listed.iter().map(|n| n.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "00 Message from Test Sender 1 & Co. - Test annotation (2026-01-02).txt",
                "envelope.txt",
                "message.xml",
                "příloha.txt",
                "Žádost.pdf"
            ],
            "{style:?}"
        );
        assert_eq!(index.get("Žádost.pdf").and_then(|n| n.size), Some(9));
        assert_eq!(read(&index, "Žádost.pdf", &src).await, b"%PDF fake");
        assert_eq!(read(&index, "příloha.txt", &src).await, "obsah".as_bytes());
        let envelope = String::from_utf8(read(&index, "envelope.txt", &src).await).unwrap();
        assert!(envelope.contains("have not been verified"), "{envelope}");
        assert_eq!(
            index.get("envelope.txt").and_then(|n| n.size),
            Some(envelope.len() as u64)
        );
    }
}

#[tokio::test]
async fn a_delivery_receipt_lists_receipt_text_and_xml() {
    let src = source(cms_wrapping(receipt_xml().as_bytes(), Lengths::Definite));
    let index = ArchiveIndex::parse(Arc::clone(&src), ArchiveFormat::Zfo, None).expect("parses");
    let names: Vec<String> = index.list("").unwrap().into_iter().map(|n| n.name).collect();
    assert_eq!(
        names,
        [
            "00 Delivery receipt for message 12345678.txt",
            "receipt.txt",
            "receipt.xml"
        ]
    );
    assert!(!index.has_encrypted_entries());
    assert!(index.quarantined().is_empty());
}

#[tokio::test]
async fn a_directory_or_missing_path_is_a_typed_error() {
    let src = source(two_attachments(Lengths::Definite));
    let index = ArchiveIndex::parse(Arc::clone(&src), ArchiveFormat::Zfo, None).expect("parses");
    assert!(matches!(
        index.open_read("", Arc::clone(&src), None, &Runtime::current()),
        Err(ArchiveError::IsADirectory(_))
    ));
    assert!(matches!(
        index.open_read("nope.txt", src, None, &Runtime::current()),
        Err(ArchiveError::NotFound(_))
    ));
}

#[test]
fn broken_and_foreign_input_is_a_typed_error_never_a_panic() {
    let whole = two_attachments(Lengths::Definite);
    for cut in [0, 1, 10, whole.len() / 2, whole.len() - 1] {
        let result = ArchiveIndex::parse(source(whole[..cut].to_vec()), ArchiveFormat::Zfo, None);
        assert!(
            matches!(result, Err(ArchiveError::Corrupt(_) | ArchiveError::NotAnArchive)),
            "cut {cut}: {result:?}"
        );
    }
    let junk = ArchiveIndex::parse(source(b"PK\x03\x04 not a zfo".to_vec()), ArchiveFormat::Zfo, None);
    assert!(matches!(
        junk,
        Err(ArchiveError::NotAnArchive | ArchiveError::Corrupt(_))
    ));
    let other_xml = cms_wrapping(b"<?xml version=\"1.0\"?><something/>", Lengths::Definite);
    assert!(matches!(
        ArchiveIndex::parse(source(other_xml), ArchiveFormat::Zfo, None),
        Err(ArchiveError::Unsupported(_))
    ));
}

#[test]
fn a_hostile_name_set_never_reaches_the_tree_unsafe() {
    let xml = message_xml(&[
        FakeFile {
            name: "../../etc/passwd",
            bytes: b"x",
        },
        FakeFile {
            name: "a.txt",
            bytes: b"1",
        },
        FakeFile {
            name: "a.txt",
            bytes: b"2",
        },
    ]);
    let src = source(cms_wrapping(xml.as_bytes(), Lengths::Definite));
    let index = ArchiveIndex::parse(src, ArchiveFormat::Zfo, None).expect("parses");
    let names: Vec<String> = index.list("").unwrap().into_iter().map(|n| n.name).collect();
    assert_eq!(
        names,
        [
            "00 Message from Test Sender 1 & Co. - Test annotation (2026-01-02).txt",
            "a (2).txt",
            "a.txt",
            "envelope.txt",
            "message.xml",
            "passwd"
        ]
    );
    assert!(index.quarantined().is_empty());
}

#[test]
fn a_file_over_the_input_cap_is_too_large() {
    // A source that only claims to be huge: nothing is read before the size check.
    struct Huge;
    impl ArchiveByteSource for Huge {
        fn size(&self) -> u64 {
            u64::MAX / 2
        }
        fn read_at(&self, _offset: u64, _buf: &mut [u8]) -> std::io::Result<usize> {
            panic!("a source over the cap must not be read");
        }
    }
    let result = ArchiveIndex::parse(Arc::new(Huge), ArchiveFormat::Zfo, None);
    assert!(matches!(result, Err(ArchiveError::TooLarge(_))), "{result:?}");
}

#[tokio::test]
async fn the_summary_entry_shows_the_gist_and_a_nested_zfo_stays_a_plain_file() {
    let inner = cms_wrapping(message_xml(&[]).as_bytes(), Lengths::Definite);
    let xml = message_xml(&[FakeFile {
        name: "Doručenka.zfo",
        bytes: &inner,
    }]);
    let src = source(cms_wrapping(xml.as_bytes(), Lengths::Definite));
    let index = ArchiveIndex::parse(Arc::clone(&src), ArchiveFormat::Zfo, None).expect("parses");
    let summary_name = "00 Message from Test Sender 1 & Co. - Test annotation (2026-01-02).txt";
    let summary = String::from_utf8(read(&index, summary_name, &src).await).unwrap();
    assert!(summary.contains("Subject: Test annotation"), "{summary}");
    assert!(summary.contains("have not been verified"), "{summary}");
    // The nested file is an ordinary entry with its exact bytes; whether Enter opens
    // it as a folder is the volume router's call (`a.zfo/b.zfo` is a plain inner
    // path there, see `archive_boundary_candidate`).
    let nested = index.get("Doručenka.zfo").expect("listed");
    assert!(!nested.is_dir);
    assert_eq!(read(&index, "Doručenka.zfo", &src).await, inner);
}
