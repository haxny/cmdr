//! URL frames (`WOAS`, `WCOM`, ...) with a stray text-encoding byte.
//!
//! An ID3v2 URL frame is the URL alone, with no encoding byte. Some shops write one anyway (a leading `00`), which the
//! lenient parse skips over and the strict parse of a write refuses, so none of the file's tags could be written. The
//! repair drops that byte: the URL stays, and the write puts back a well-formed frame.

use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

/// The audio kept after the tag, so the parser finds the stream it expects.
const AUDIO_HEAD: u64 = 64 * 1024;

/// The file's ID3v2 tag (and the first audio after it) with its URL frames repaired, or `None` when there is nothing
/// to repair or the tag uses a feature this doesn't rewrite (unsynchronisation, an extended header, a footer).
pub(crate) fn repaired_head(path: &Path) -> Option<Vec<u8>> {
    repair(path).ok().flatten()
}

fn repair(path: &Path) -> io::Result<Option<Vec<u8>>> {
    let mut file = File::open(path)?;
    let mut header = [0u8; 10];
    file.read_exact(&mut header)?;
    let version = header[3];
    if &header[..3] != b"ID3" || !matches!(version, 3 | 4) || header[5] != 0 {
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
    if !repaired {
        return Ok(None);
    }
    let mut out = header[..6].to_vec();
    out.extend_from_slice(&to_synchsafe(frames.len()));
    out.append(&mut frames);
    file.take(AUDIO_HEAD).read_to_end(&mut out)?;
    Ok(Some(out))
}

fn synchsafe(bytes: &[u8]) -> usize {
    bytes.iter().fold(0, |sum, b| (sum << 7) | usize::from(b & 0x7f))
}

fn to_synchsafe(len: usize) -> [u8; 4] {
    [21, 14, 7, 0].map(|shift| ((len >> shift) & 0x7f) as u8)
}
