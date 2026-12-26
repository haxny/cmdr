//! The three harmless kinds of damage the lenient parse of a read skips over and the strict parse of a write refuses, so
//! none of the file's tags could be written:
//!
//! - an ID3v2 URL frame (`WOAS`, `WCOM`, ...) with a stray text-encoding byte, which a URL frame never has. The byte is
//!   dropped: the URL stays, and the write puts back a well-formed frame;
//! - an ID3v1 tag at the end with no year (four NUL bytes, as many rippers leave it). The parse goes without the tag,
//!   which stays in the file as it was;
//! - a Lyrics3 block after the audio with a field the strict parse refuses (some rippers wrote a two-character `IND`).
//!   The parse goes without the block, which stays in the file as it was.

use std::io::{self, Read, Seek, SeekFrom};

/// The audio kept after the tag, so the parser finds the stream it expects.
const AUDIO_HEAD: u64 = 64 * 1024;

/// The file's ID3v2 tag (and the first audio after it) with what the strict parse refuses left out, or `None` when
/// there is nothing to leave out, or the tag uses a feature this doesn't rewrite (unsynchronisation, an extended header,
/// a footer).
pub(crate) fn repaired_head<R: Read + Seek>(source: &mut R) -> Option<Vec<u8>> {
    repair(source).ok().flatten()
}

/// The length of the file without a trailing ID3v1 tag the strict parse refuses for its year.
fn end_before_bad_id3v1<R: Read + Seek>(file: &mut R, len: u64) -> io::Result<Option<u64>> {
    let Some(at) = len.checked_sub(128) else {
        return Ok(None);
    };
    let mut tag = [0u8; 128];
    file.seek(SeekFrom::Start(at))?;
    file.read_exact(&mut tag)?;
    Ok((&tag[..3] == b"TAG" && !tag[93..97].iter().all(u8::is_ascii_digit)).then_some(at))
}

/// Where a trailing Lyrics3v2 block starts, whether or not an ID3v1 tag follows it, in the file's first `len` bytes.
/// `None` unless the block's own size leads exactly to its start marker.
fn start_of_lyrics3<R: Read + Seek>(file: &mut R, len: u64) -> io::Result<Option<u64>> {
    const START: &[u8; 11] = b"LYRICSBEGIN";
    const END: &[u8; 9] = b"LYRICS200";
    let mut end = len;
    if let Some(at) = len.checked_sub(128) {
        let mut magic = [0u8; 3];
        file.seek(SeekFrom::Start(at))?;
        file.read_exact(&mut magic)?;
        if &magic == b"TAG" {
            end = at;
        }
    }
    // Six digits of size, then the end marker.
    let Some(footer_at) = end.checked_sub(15) else {
        return Ok(None);
    };
    let mut footer = [0u8; 15];
    file.seek(SeekFrom::Start(footer_at))?;
    file.read_exact(&mut footer)?;
    if &footer[6..] != END {
        return Ok(None);
    }
    let size = std::str::from_utf8(&footer[..6])
        .ok()
        .and_then(|s| s.parse::<u64>().ok());
    let Some(at) = size.and_then(|size| footer_at.checked_sub(size)) else {
        return Ok(None);
    };
    let mut start = [0u8; 11];
    file.seek(SeekFrom::Start(at))?;
    file.read_exact(&mut start)?;
    Ok((&start == START).then_some(at))
}

fn repair<R: Read + Seek>(file: &mut R) -> io::Result<Option<Vec<u8>>> {
    let len = file.seek(SeekFrom::End(0))?;
    let cut = match start_of_lyrics3(file, len)? {
        Some(at) => Some(at),
        None => end_before_bad_id3v1(file, len)?,
    };
    let end = cut.unwrap_or(len);
    file.seek(SeekFrom::Start(0))?;
    let mut header = [0u8; 10];
    file.read_exact(&mut header)?;
    let version = header[3];
    if &header[..3] != b"ID3" {
        // No ID3v2 tag at all: the audio's head is the whole repair.
        if cut.is_none() {
            return Ok(None);
        }
        let mut out = header.to_vec();
        Read::by_ref(file)
            .take(AUDIO_HEAD.min(end.saturating_sub(10)))
            .read_to_end(&mut out)?;
        return Ok(Some(out));
    }
    if !matches!(version, 3 | 4) || header[5] != 0 {
        return Ok(None);
    }
    let size = synchsafe(&header[6..10]);
    let mut body = vec![0; size];
    file.read_exact(&mut body)?;

    let mut frames = Vec::with_capacity(size);
    let mut repaired = false;
    let mut at = 0;
    while let Some(head) = body.get(at..at + 10) {
        if !head[..4].iter().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit()) {
            break;
        }
        let len = if version == 4 {
            synchsafe(&head[4..8])
        } else {
            u32::from_be_bytes([head[4], head[5], head[6], head[7]]) as usize
        };
        let Some(data) = body.get(at + 10..at + 10 + len) else {
            return Ok(None);
        };
        let is_url = head[0] == b'W' && &head[..4] != b"WXXX";
        let url = if is_url {
            &data[data.iter().take_while(|b| **b == 0).count()..]
        } else {
            data
        };
        repaired |= url.len() != data.len() && !url.is_empty();
        let url = if url.is_empty() { data } else { url };
        frames.extend_from_slice(&head[..4]);
        frames.extend_from_slice(&if version == 4 {
            to_synchsafe(url.len())
        } else {
            (url.len() as u32).to_be_bytes()
        });
        frames.extend_from_slice(&head[8..10]);
        frames.extend_from_slice(url);
        at += 10 + len;
    }
    if !repaired && cut.is_none() {
        return Ok(None);
    }
    let mut out = header[..6].to_vec();
    out.extend_from_slice(&to_synchsafe(frames.len()));
    out.append(&mut frames);
    let audio = end.saturating_sub((10 + size) as u64);
    Read::by_ref(file).take(AUDIO_HEAD.min(audio)).read_to_end(&mut out)?;
    Ok(Some(out))
}

fn synchsafe(bytes: &[u8]) -> usize {
    bytes.iter().fold(0, |sum, b| (sum << 7) | usize::from(b & 0x7f))
}

fn to_synchsafe(len: usize) -> [u8; 4] {
    [21, 14, 7, 0].map(|shift| ((len >> shift) & 0x7f) as u8)
}
