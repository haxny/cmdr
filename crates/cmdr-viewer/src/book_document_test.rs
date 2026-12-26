use std::io::{Cursor, Write};

use super::*;

fn epub(files: &[(&str, &[u8])]) -> Cursor<Vec<u8>> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in files {
        zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(bytes).unwrap();
    }
    let mut cursor = zip.finish().unwrap();
    cursor.set_position(0);
    cursor
}

const CONTAINER: &[u8] = br#"<container><rootfiles><rootfile full-path="OPS/book.opf"/></rootfiles></container>"#;
const PACKAGE: &[u8] = br#"<package xmlns:dc="http://purl.org/dc/elements/1.1/">
<metadata><dc:title>Saturn &amp; spol.</dc:title><dc:creator>Jan Autor</dc:creator></metadata>
<manifest><item id="two" href="text/2.xhtml"/><item id="one" href="text/1.xhtml"/></manifest>
<spine><itemref idref="one"/><itemref idref="two"/></spine></package>"#;
const PNG: &[u8] = b"\x89PNG\r\n\x1a\nfake";

#[test]
fn an_epub_reads_in_spine_order_with_its_title_and_pictures() {
    let one = br#"<html><head><title>no</title></head><body><a id="x"/><p>First</p>
<img src="../img/a.png"/><a href="2.xhtml#y">next</a><a href="https://example.org">web</a></body></html>"#;
    let html = render_epub(epub(&[
        ("META-INF/container.xml", CONTAINER),
        ("OPS/book.opf", PACKAGE),
        ("OPS/text/1.xhtml", one),
        ("OPS/text/2.xhtml", b"<body><p>Second</p></body>"),
        ("OPS/img/a.png", PNG),
    ]))
    .unwrap();
    assert!(
        html.starts_with("<h1>Saturn &amp; spol.</h1><p>Jan Autor</p>"),
        "{html}"
    );
    assert!(html.find("First").unwrap() < html.find("Second").unwrap());
    assert!(html.contains("src=\"data:image/png;base64,"), "{html}");
    assert!(!html.contains("2.xhtml"), "{html}");
    assert!(html.contains("https://example.org"));
    assert!(!html.contains(">no<"));
}

#[test]
fn a_hostile_chapter_loses_its_script_and_handlers() {
    let one = br#"<body><script>alert(1)</script><p onclick="x()">ok</p><img src="evil.svg"/></body>"#;
    let html = render_epub(epub(&[
        ("META-INF/container.xml", CONTAINER),
        ("OPS/book.opf", PACKAGE),
        ("OPS/text/1.xhtml", one),
        ("OPS/text/evil.svg", b"<svg onload='x()'/>"),
    ]))
    .unwrap();
    assert!(
        !html.contains("alert") && !html.contains("onclick") && !html.contains("data:"),
        "{html}"
    );
}

#[test]
fn a_zip_that_is_no_book_says_so() {
    assert!(
        render_epub(epub(&[("a.txt", b"a")]))
            .unwrap_err()
            .starts_with("Not a readable EPUB")
    );
}

#[test]
fn the_kind_takes_both_the_extension_and_the_content() {
    assert_eq!(book_kind(Some("EPUB"), b"PK\x03\x04"), Some(BookKind::Epub));
    assert_eq!(book_kind(Some("zip"), b"PK\x03\x04"), None);
    assert_eq!(book_kind(Some("epub"), b"text"), None);
    assert_eq!(book_kind(Some("zfo"), b"text"), None);
}

#[test]
fn a_message_shows_its_envelope_and_lists_its_attachments() {
    use cmdr_zfo::test_fixtures::{FakeFile, Lengths, cms_wrapping, message_xml};
    let xml = message_xml(&[FakeFile {
        name: "smlouva <1>.pdf",
        bytes: b"%PDF",
    }]);
    let html = zfo_html(
        &cms_wrapping(xml.as_bytes(), Lengths::Definite),
        &cmdr_zfo::Limits::default(),
    )
    .unwrap();
    assert!(html.starts_with("<pre>"), "{html}");
    assert!(html.contains("<table>") && html.contains("1 kB"), "{html}");
    assert!(!html.contains("<1>"), "{html}");
}
