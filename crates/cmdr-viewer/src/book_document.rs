//! Files the viewer shows as a readable document, the way it shows rendered Markdown: an EPUB
//! e-book and a data-box message (`.zfo`). Each becomes HTML through the Markdown view's
//! sanitizer, which is the security boundary: both kinds of file come from strangers.
//!
//! Everything read out of a file is bounded, so a zip bomb costs a cap, not the memory.

use std::io::{self, Read, Seek, SeekFrom};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use quick_xml::events::{BytesStart, Event};

use super::encoding::{DETECT_HEAD_BYTES, decode_line, detect_from_head};
use super::markdown_render::{ImageMarker, sanitize_html};
use super::source::OpenedFile;

/// A kind of file the rendered view turns into a document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum BookKind {
    Epub,
    Zfo,
}

/// The kind the extension `ext` and the first bytes `head` agree on.
pub(super) fn book_kind(ext: Option<&str>, head: &[u8]) -> Option<BookKind> {
    let ext = ext?;
    if ext.eq_ignore_ascii_case("epub") && head.starts_with(b"PK\x03\x04") {
        Some(BookKind::Epub)
    } else if ext.eq_ignore_ascii_case("zfo") && cmdr_zfo::looks_like_zfo(head) {
        Some(BookKind::Zfo)
    } else {
        None
    }
}

/// The most of one file inside a book that is read.
const MAX_PART_BYTES: u64 = 8 * 1024 * 1024;
/// The most rendered text the view is handed. Longer books are cut off and say so.
const MAX_TEXT_BYTES: usize = 8 * 1024 * 1024;
/// The most picture bytes embedded in one book; later pictures are left out.
const MAX_IMAGE_BYTES: u64 = 24 * 1024 * 1024;

/// The opened file as something a zip reader can seek in, reading only what it asks for.
struct SourceReader<'a> {
    file: &'a OpenedFile,
    at: u64,
}

impl Read for SourceReader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let read = self
            .file
            .source
            .read_at(self.at, buf)
            .map_err(|error| io::Error::other(error.to_string()))?;
        self.at += read as u64;
        Ok(read)
    }
}

impl Seek for SourceReader<'_> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let at = match to {
            SeekFrom::Start(at) => Some(at),
            SeekFrom::End(by) => self.file.total_bytes.checked_add_signed(by),
            SeekFrom::Current(by) => self.at.checked_add_signed(by),
        };
        self.at = at.ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        Ok(self.at)
    }
}

/// The document as sanitized HTML; a file that can't be read as its kind says why, in place of it.
pub(super) fn render_book(kind: BookKind, file: &OpenedFile) -> String {
    let rendered = match kind {
        BookKind::Epub => render_epub(SourceReader { file, at: 0 }),
        BookKind::Zfo => render_zfo(file),
    };
    rendered.unwrap_or_else(|reason| format!("<p><em>{}</em></p>", escape(&reason)))
}

pub(super) fn render_epub(reader: impl Read + Seek) -> Result<String, String> {
    let mut zip = zip::ZipArchive::new(reader).map_err(|error| format!("Not a readable EPUB: {error}"))?;
    let container = part_text(&mut zip, "META-INF/container.xml")?;
    let package_path = elements(&container, "rootfile")
        .find_map(|element| element.get("full-path"))
        .ok_or("Not a readable EPUB: it names no package document")?;
    let package = part_text(&mut zip, &package_path)?;
    let base = folder(&package_path);

    let manifest: std::collections::HashMap<String, String> = elements(&package, "item")
        .filter_map(|item| Some((item.get("id")?, item.get("href")?)))
        .collect();
    let spine: Vec<String> = elements(&package, "itemref")
        .filter_map(|item| manifest.get(&item.get("idref")?).map(|href| join(base, href)))
        .collect();

    let mut html = String::new();
    for name in ["title", "creator"] {
        if let Some(text) = text_of(&package, name) {
            let tag = if name == "title" { "h1" } else { "p" };
            html.push_str(&format!("<{tag}>{}</{tag}>", escape(&text)));
        }
    }
    let images = std::sync::Arc::new(std::sync::Mutex::new(Images {
        read: std::collections::HashMap::new(),
        left: MAX_IMAGE_BYTES,
    }));
    for chapter in spine {
        if html.len() >= MAX_TEXT_BYTES {
            html.push_str("<hr><p><em>The rest of the book is too long to show.</em></p>");
            break;
        }
        let Ok(text) = part_text(&mut zip, &chapter) else {
            continue;
        };
        let body = expand_self_closing(body_of(&text));
        // The pictures are read before sanitizing: the sanitizer's callback can't hold the zip.
        let wanted: Vec<(String, String)> = image_sources(&body)
            .into_iter()
            .map(|src| (src.clone(), join(folder(&chapter), &src)))
            .collect();
        let embedded: std::collections::HashMap<String, String> = wanted
            .into_iter()
            .filter_map(|(src, path)| {
                let data = images
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .data_uri(&mut zip, &path)?;
                Some((src, data))
            })
            .collect();
        html.push_str("<hr>");
        html.push_str(&sanitize_html(&body, move |src| match embedded.get(src) {
            Some(data) => ImageMarker::Embedded(data.clone()),
            None => ImageMarker::Blocked,
        }));
    }
    Ok(drop_links_into_the_book(&html))
}

struct Images {
    read: std::collections::HashMap<String, String>,
    left: u64,
}

impl Images {
    fn data_uri<R: Read + Seek>(&mut self, zip: &mut zip::ZipArchive<R>, path: &str) -> Option<String> {
        if let Some(data) = self.read.get(path) {
            return Some(data.clone());
        }
        let bytes = part_bytes(zip, path).ok()?;
        // By content, never by name: only raster pictures, so nothing scriptable gets a `data:` URI.
        let mime = match bytes.as_slice() {
            [0xFF, 0xD8, 0xFF, ..] => "image/jpeg",
            [0x89, b'P', b'N', b'G', ..] => "image/png",
            [b'G', b'I', b'F', b'8', ..] => "image/gif",
            [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "image/webp",
            _ => return None,
        };
        self.left = self.left.checked_sub(bytes.len() as u64)?;
        let data = format!("data:{mime};base64,{}", STANDARD.encode(&bytes));
        self.read.insert(path.to_string(), data.clone());
        Some(data)
    }
}

fn part_bytes<R: Read + Seek>(zip: &mut zip::ZipArchive<R>, name: &str) -> Result<Vec<u8>, String> {
    let part = zip
        .by_name(name)
        .map_err(|error| format!("Not a readable EPUB: {name}: {error}"))?;
    let mut bytes = Vec::new();
    part.take(MAX_PART_BYTES)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("Not a readable EPUB: {name}: {error}"))?;
    Ok(bytes)
}

fn part_text<R: Read + Seek>(zip: &mut zip::ZipArchive<R>, name: &str) -> Result<String, String> {
    let bytes = part_bytes(zip, name)?;
    let encoding = detect_from_head(&bytes[..bytes.len().min(DETECT_HEAD_BYTES)]);
    let body = bytes.strip_prefix(encoding.bom_bytes()).unwrap_or(&bytes);
    Ok(decode_line(body, encoding))
}

/// One element's attributes, by local name.
struct Element(Vec<(String, String)>);

impl Element {
    fn get(&self, name: &str) -> Option<String> {
        self.0
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.clone())
    }
}

fn element(start: &BytesStart<'_>) -> Element {
    Element(
        start
            .attributes()
            .flatten()
            .map(|attribute| {
                let key = attribute.key.local_name().as_ref().to_string();
                let raw: &str = attribute.value.as_ref();
                let value =
                    quick_xml::escape::unescape(raw).map_or_else(|_| raw.to_string(), |value| value.into_owned());
                (key, value)
            })
            .collect(),
    )
}

/// Every element called `name` in `xml`, whatever its namespace prefix. Stops at the first fault.
fn elements<'a>(xml: &'a str, name: &'a str) -> impl Iterator<Item = Element> + 'a {
    let mut reader = quick_xml::Reader::from_str(xml);
    std::iter::from_fn(move || {
        loop {
            match reader.read_event() {
                Ok(Event::Start(start) | Event::Empty(start)) if start.local_name().as_ref() == name => {
                    return Some(element(&start));
                }
                Ok(Event::Eof) | Err(_) => return None,
                Ok(_) => {}
            }
        }
    })
}

/// The text of the first element called `name`.
fn text_of(xml: &str, name: &str) -> Option<String> {
    let mut reader = quick_xml::Reader::from_str(xml);
    loop {
        match reader.read_event() {
            Ok(Event::Start(start)) if start.local_name().as_ref() == name => {
                let end = start.to_end().into_owned();
                let raw = reader.read_text(end.name()).ok()?;
                let raw: &str = raw.as_ref();
                let text = quick_xml::escape::unescape(raw).map_or_else(|_| raw.to_string(), |text| text.into_owned());
                return Some(text.trim().to_string()).filter(|text| !text.is_empty());
            }
            Ok(Event::Eof) | Err(_) => return None,
            Ok(_) => {}
        }
    }
}

/// The folder of a path inside the zip, with its trailing `/`.
fn folder(path: &str) -> &str {
    &path[..path.rfind('/').map_or(0, |at| at + 1)]
}

/// The zip entry a reference `href` written in the folder `base` points at.
fn join(base: &str, href: &str) -> String {
    let href = href.split(['#', '?']).next().unwrap_or_default();
    let href = urlencoding::decode(href).map_or_else(|_| href.to_string(), |href| href.into_owned());
    let mut names: Vec<&str> = Vec::new();
    for name in base.split('/').chain(href.split('/')) {
        match name {
            "" | "." => {}
            ".." => {
                names.pop();
            }
            name => names.push(name),
        }
    }
    names.join("/")
}

/// What's between `<body …>` and `</body>`, or the whole text when there's no body.
fn body_of(xhtml: &str) -> &str {
    let lower = xhtml.to_ascii_lowercase();
    let Some(open) = lower.find("<body") else {
        return xhtml;
    };
    let Some(start) = lower[open..].find('>').map(|at| open + at + 1) else {
        return "";
    };
    let end = lower.rfind("</body").filter(|end| *end >= start).unwrap_or(lower.len());
    &xhtml[start..end]
}

/// XHTML closes any element with `/>`; an HTML parser does so only for void ones, and would
/// put the rest of the chapter inside an `<a id="x"/>`.
fn expand_self_closing(xhtml: &str) -> String {
    const VOID: [&str; 8] = ["br", "hr", "img", "input", "meta", "link", "col", "wbr"];
    let mut out = String::with_capacity(xhtml.len());
    let mut rest = xhtml;
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let Some(end) = rest.find('>') else { break };
        let tag = &rest[..=end];
        let name: String = tag[1..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == ':' || *c == '-')
            .collect();
        match tag.strip_suffix("/>") {
            Some(open) if !name.is_empty() && !VOID.contains(&name.to_ascii_lowercase().as_str()) => {
                out.push_str(open);
                out.push_str("></");
                out.push_str(&name);
                out.push('>');
            }
            _ => out.push_str(tag),
        }
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out
}

/// Every `src` of an `<img>` in `html`, as written.
fn image_sources(html: &str) -> Vec<String> {
    html.split("<img")
        .skip(1)
        .filter_map(|after| {
            let tag = &after[..after.find('>')?];
            let value = &tag[tag.find("src=")? + 4..];
            let quote = value.chars().next().filter(|c| *c == '"' || *c == '\'')?;
            let value = &value[1..];
            Some(value[..value.find(quote)?].to_string())
        })
        .collect()
}

/// Links from one chapter to another name files the viewer can't open: their text stays, the
/// link goes. Web and mail links stay.
fn drop_links_into_the_book(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(at) = rest.find(" href=\"") {
        out.push_str(&rest[..at]);
        let value = &rest[at + 7..];
        let Some(end) = value.find('"') else { break };
        let href = &value[..end];
        if ["http:", "https:", "mailto:"]
            .iter()
            .any(|scheme| href.starts_with(scheme))
        {
            out.push_str(&rest[at..at + 7 + end + 1]);
        }
        rest = &value[end + 1..];
    }
    out.push_str(rest);
    out
}

fn render_zfo(file: &OpenedFile) -> Result<String, String> {
    let limits = cmdr_zfo::Limits::default();
    if file.total_bytes > limits.max_input_bytes {
        return Err("This message is too big to show.".to_string());
    }
    let mut bytes = Vec::new();
    SourceReader { file, at: 0 }
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    zfo_html(&bytes, &limits)
}

/// A message's summary, its envelope (or a receipt's record), and its attachments by name.
pub(super) fn zfo_html(bytes: &[u8], limits: &cmdr_zfo::Limits) -> Result<String, String> {
    let entries = cmdr_zfo::read_folder(bytes, limits).map_err(|error| error.to_string())?;
    let mut html = String::new();
    // In order: the summary, the full record, the XML, then the attachments.
    for entry in entries.iter().take(2) {
        html.push_str(&format!(
            "<pre>{}</pre>",
            escape(&String::from_utf8_lossy(&entry.bytes))
        ));
    }
    let attachments = entries.get(3..).unwrap_or_default();
    if !attachments.is_empty() {
        html.push_str("<table><tbody>");
        for entry in attachments {
            html.push_str(&format!(
                "<tr><td>{}</td><td>{} kB</td></tr>",
                escape(&entry.name),
                entry.bytes.len().div_ceil(1024)
            ));
        }
        html.push_str("</tbody></table>");
    }
    Ok(html)
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
#[path = "book_document_test.rs"]
mod book_document_test;
