//! A minimal BER reader: just enough to walk a CMS `SignedData` container down to
//! its encapsulated content (`eContent`) and hand those bytes back.
//!
//! Hostile-input stance: every length is checked against the bytes that remain
//! BEFORE anything is sliced or allocated, nesting is capped at [`MAX_DEPTH`] and
//! walked with bounded recursion (no stack growth with input size), and a
//! truncated file is a typed [`ZfoError`], never a panic. Indefinite lengths
//! (`80 ... 00 00`) and constructed (chunked) OCTET STRINGs are handled, since BER
//! encoders emit both. Nothing here verifies a signature.

use crate::error::ZfoError;

/// How deep the reader follows nested elements it has to skip or concatenate. The
/// real container is under ten levels; this is the depth-bomb cut-off.
const MAX_DEPTH: usize = 32;

/// `1.2.840.113549.1.7.2` (CMS `signedData`), DER content bytes.
const OID_SIGNED_DATA: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x07, 0x02];

const TAG_SEQUENCE: u8 = 0x30;
const TAG_SET: u8 = 0x31;
const TAG_INTEGER: u8 = 0x02;
const TAG_OID: u8 = 0x06;
const TAG_OCTET_STRING: u8 = 0x04;
const TAG_OCTET_STRING_CONSTRUCTED: u8 = 0x24;
/// `[0]`, constructed: the EXPLICIT wrapper CMS uses for content.
const TAG_CONTEXT_0: u8 = 0xa0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Len {
    Definite(usize),
    Indefinite,
}

#[derive(Debug, Clone, Copy)]
struct Header {
    tag: u8,
    len: Len,
}

/// A cursor over one level's window. Positions are absolute within the original
/// input, so a child reader and its parent agree on where bytes are.
struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
    indefinite: bool,
}

impl<'a> Reader<'a> {
    fn new(buf: &'a [u8]) -> Self {
        Self {
            buf,
            pos: 0,
            indefinite: false,
        }
    }

    /// Reads one identifier + length. A definite length is validated against the
    /// bytes left in this window before it's returned.
    fn header(&mut self) -> Result<Header, ZfoError> {
        let tag = *self.buf.get(self.pos).ok_or(ZfoError::Truncated)?;
        if tag & 0x1f == 0x1f {
            return Err(ZfoError::Malformed("multi-byte tag numbers are not used here"));
        }
        let first = *self.buf.get(self.pos + 1).ok_or(ZfoError::Truncated)?;
        let mut next = self.pos + 2;
        let len = if first < 0x80 {
            Len::Definite(usize::from(first))
        } else if first == 0x80 {
            if tag & 0x20 == 0 {
                return Err(ZfoError::Malformed("indefinite length on a primitive element"));
            }
            Len::Indefinite
        } else {
            let count = usize::from(first & 0x7f);
            if count > 8 {
                return Err(ZfoError::Malformed("length field longer than eight bytes"));
            }
            let bytes = self.buf.get(next..next + count).ok_or(ZfoError::Truncated)?;
            next += count;
            let value = bytes.iter().fold(0u64, |acc, b| (acc << 8) | u64::from(*b));
            Len::Definite(usize::try_from(value).map_err(|_| ZfoError::Truncated)?)
        };
        if let Len::Definite(len) = len
            && len > self.buf.len() - next
        {
            return Err(ZfoError::Truncated);
        }
        self.pos = next;
        Ok(Header { tag, len })
    }

    /// Reads a header and requires `tag`; any other element means this isn't the
    /// `SignedData` shape.
    fn expect(&mut self, tag: u8) -> Result<Header, ZfoError> {
        let header = self.header()?;
        if header.tag == tag {
            Ok(header)
        } else {
            Err(ZfoError::NotSignedData)
        }
    }

    /// Whether this level has no more children. For an indefinite level that's the
    /// `00 00` marker (not consumed here); running out of bytes first is truncation.
    fn is_end(&self) -> Result<bool, ZfoError> {
        if self.indefinite {
            match self.buf.get(self.pos..self.pos + 2) {
                Some(marker) => Ok(marker == [0, 0]),
                None => Err(ZfoError::Truncated),
            }
        } else {
            Ok(self.pos >= self.buf.len())
        }
    }

    /// A reader over the content of the element whose `header` was just read.
    fn enter(&self, header: Header) -> Reader<'a> {
        match header.len {
            Len::Definite(len) => Reader {
                buf: &self.buf[..self.pos + len],
                pos: self.pos,
                indefinite: false,
            },
            Len::Indefinite => Reader {
                buf: self.buf,
                pos: self.pos,
                indefinite: true,
            },
        }
    }

    /// Moves this reader past a finished `child` (already [`finish`](Self::finish)ed).
    fn leave(&mut self, child: &Reader<'_>) {
        self.pos = if child.indefinite { child.pos } else { child.buf.len() };
    }

    /// Reads past every remaining child of this level, and past the `00 00` of an
    /// indefinite one, so a level is only "done" when it's well-formed to its end.
    fn finish(&mut self) -> Result<(), ZfoError> {
        loop {
            if self.is_end()? {
                if self.indefinite {
                    self.pos += 2;
                }
                return Ok(());
            }
            let header = self.header()?;
            self.skip(header, 0)?;
        }
    }

    /// Skips the content of the element whose `header` was just read.
    fn skip(&mut self, header: Header, depth: usize) -> Result<(), ZfoError> {
        match header.len {
            Len::Definite(len) => {
                self.pos += len;
                Ok(())
            }
            Len::Indefinite => {
                if depth >= MAX_DEPTH {
                    return Err(ZfoError::TooDeep);
                }
                loop {
                    if self.is_end_in_window()? {
                        self.pos += 2;
                        return Ok(());
                    }
                    let child = self.header()?;
                    self.skip(child, depth + 1)?;
                }
            }
        }
    }

    /// The `00 00` check for an indefinite element NESTED inside this window
    /// (whatever kind of level this reader is).
    fn is_end_in_window(&self) -> Result<bool, ZfoError> {
        match self.buf.get(self.pos..self.pos + 2) {
            Some(marker) => Ok(marker == [0, 0]),
            None => Err(ZfoError::Truncated),
        }
    }

    /// Reads and skips the next element, requiring `tag`.
    fn skip_expected(&mut self, tag: u8) -> Result<(), ZfoError> {
        let header = self.expect(tag)?;
        self.skip(header, 0)
    }

    /// Reads an OBJECT IDENTIFIER and returns its content bytes.
    fn oid(&mut self) -> Result<&'a [u8], ZfoError> {
        let header = self.expect(TAG_OID)?;
        let Len::Definite(len) = header.len else {
            return Err(ZfoError::Malformed("indefinite OBJECT IDENTIFIER"));
        };
        let bytes = &self.buf[self.pos..self.pos + len];
        self.pos += len;
        Ok(bytes)
    }

    /// Appends the bytes of the OCTET STRING whose `header` was just read to
    /// `out`, concatenating the chunks of a constructed one.
    fn collect_octets(&mut self, header: Header, out: &mut Vec<u8>, depth: usize) -> Result<(), ZfoError> {
        match header.tag {
            TAG_OCTET_STRING => {
                let Len::Definite(len) = header.len else {
                    return Err(ZfoError::Malformed("indefinite primitive OCTET STRING"));
                };
                out.extend_from_slice(&self.buf[self.pos..self.pos + len]);
                self.pos += len;
                Ok(())
            }
            TAG_OCTET_STRING_CONSTRUCTED => {
                if depth >= MAX_DEPTH {
                    return Err(ZfoError::TooDeep);
                }
                let mut chunks = self.enter(header);
                while !chunks.is_end()? {
                    let chunk = chunks.header()?;
                    chunks.collect_octets(chunk, out, depth + 1)?;
                }
                if chunks.indefinite {
                    chunks.pos += 2;
                }
                self.leave(&chunks);
                Ok(())
            }
            _ => Err(ZfoError::Malformed("the embedded content is not an OCTET STRING")),
        }
    }
}

/// Walks `ContentInfo { signedData, [0] SignedData { version, digestAlgorithms,
/// encapContentInfo { eContentType, [0] OCTET STRING }, ... } }` and returns the
/// OCTET STRING's bytes. The whole container must be well-formed to its end, so a
/// truncated file is never half-accepted. Signatures and certificates are skipped,
/// not read.
pub(crate) fn extract_econtent(data: &[u8]) -> Result<Vec<u8>, ZfoError> {
    let mut top = Reader::new(data);
    let content_info = top.expect(TAG_SEQUENCE)?;
    let mut ci = top.enter(content_info);
    if ci.oid()? != OID_SIGNED_DATA {
        return Err(ZfoError::NotSignedData);
    }
    let explicit = ci.expect(TAG_CONTEXT_0)?;
    let mut ex = ci.enter(explicit);
    let signed = ex.expect(TAG_SEQUENCE)?;
    let mut sd = ex.enter(signed);
    sd.skip_expected(TAG_INTEGER)?; // version
    sd.skip_expected(TAG_SET)?; // digestAlgorithms
    let encap = sd.expect(TAG_SEQUENCE)?;
    let mut eci = sd.enter(encap);
    eci.oid()?; // eContentType: any (ISDS uses `data`; not relied on)
    if eci.is_end()? {
        return Err(ZfoError::NoContent);
    }
    let wrapper = eci.expect(TAG_CONTEXT_0)?;
    let mut wrap = eci.enter(wrapper);
    let octets = wrap.header()?;
    let mut out = Vec::new();
    wrap.collect_octets(octets, &mut out, 0)?;

    // Unwind, proving every level is complete before the content is trusted.
    wrap.finish()?;
    eci.leave(&wrap);
    eci.finish()?;
    sd.leave(&eci);
    sd.finish()?;
    ex.leave(&sd);
    ex.finish()?;
    ci.leave(&ex);
    ci.finish()?;
    Ok(out)
}

/// Whether `header` (a file's first bytes) opens like a CMS `signedData`
/// container: a SEQUENCE, any BER length form, then the `signedData` OID. Short
/// input just answers `false`.
pub(crate) fn looks_like_cms(header: &[u8]) -> bool {
    if header.first() != Some(&TAG_SEQUENCE) {
        return false;
    }
    let after_length = match header.get(1) {
        Some(0x80) => 2,
        Some(n) if *n < 0x80 => 2,
        Some(n) if (0x81..=0x84).contains(n) => 2 + usize::from(n & 0x7f),
        _ => return false,
    };
    let Some(rest) = header.get(after_length..) else {
        return false;
    };
    rest.starts_with(&[TAG_OID, OID_SIGNED_DATA.len() as u8]) && rest[2..].starts_with(OID_SIGNED_DATA)
}

#[cfg(test)]
#[path = "ber_test.rs"]
mod tests;
