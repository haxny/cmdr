//! Builders for SYNTHETIC `.zfo` bytes. Everything here is obviously fake data
//! (`test_user_1`, `12345678`, box ids like `abc1234`); no real data-box file is
//! ever read, copied, or imitated. The XML shapes follow this crate's own reading
//! of the ISDS format (`DETAILS.md` § "Element names"), so a green test proves the
//! reader agrees with that reading, not that it matches a real file.

/// How the BER container's lengths are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lengths {
    /// Every length is definite (what DER and most ISDS files use).
    Definite,
    /// Every constructed element uses the indefinite form, ended by `00 00`.
    Indefinite,
    /// Indefinite, and the content is a constructed OCTET STRING of small
    /// primitive chunks (what a streaming BER encoder writes for a big payload).
    ChunkedIndefinite,
}

/// DER length bytes for `len`.
fn length_bytes(len: usize) -> Vec<u8> {
    if len < 0x80 {
        return vec![len as u8];
    }
    let be = len.to_be_bytes();
    let first = be.iter().position(|b| *b != 0).unwrap_or(be.len() - 1);
    let mut out = vec![0x80 | (be.len() - first) as u8];
    out.extend_from_slice(&be[first..]);
    out
}

/// One TLV with a definite length.
pub fn definite(tag: u8, content: &[u8]) -> Vec<u8> {
    let mut out = vec![tag];
    out.extend(length_bytes(content.len()));
    out.extend_from_slice(content);
    out
}

/// One constructed TLV with an indefinite length (`tag 80 content 00 00`).
pub fn indefinite(tag: u8, content: &[u8]) -> Vec<u8> {
    let mut out = vec![tag, 0x80];
    out.extend_from_slice(content);
    out.extend_from_slice(&[0, 0]);
    out
}

fn wrap(style: Lengths, tag: u8, content: &[u8]) -> Vec<u8> {
    match style {
        Lengths::Definite => definite(tag, content),
        Lengths::Indefinite | Lengths::ChunkedIndefinite => indefinite(tag, content),
    }
}

const OID_SIGNED_DATA: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x07, 0x02];
const OID_DATA: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x07, 0x01];
const OID_SHA256: &[u8] = &[0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x01];

/// The OCTET STRING holding `content`, in the shape `style` asks for.
fn octet_string(style: Lengths, content: &[u8], chunk_len: usize) -> Vec<u8> {
    match style {
        Lengths::Definite | Lengths::Indefinite => definite(0x04, content),
        Lengths::ChunkedIndefinite => {
            let chunks: Vec<u8> = content.chunks(chunk_len).flat_map(|c| definite(0x04, c)).collect();
            indefinite(0x24, &chunks)
        }
    }
}

/// A CMS `SignedData` container around `content`, with NO real signature (an empty
/// signer set): the structure a reader walks, nothing a verifier could accept.
pub fn cms_wrapping(content: &[u8], style: Lengths) -> Vec<u8> {
    cms_wrapping_chunked(content, style, 1000)
}

/// Like [`cms_wrapping`], with the chunk size of a chunked content chosen by the
/// caller (`chunk_len` is ignored for the other styles). A small size puts the
/// chunk borders inside XML tags, as a streaming encoder's borders fall anywhere.
pub fn cms_wrapping_chunked(content: &[u8], style: Lengths, chunk_len: usize) -> Vec<u8> {
    let version = definite(0x02, &[1]);
    let digest_algs = wrap(style, 0x31, &wrap(style, 0x30, &definite(0x06, OID_SHA256)));
    let econtent = wrap(style, 0xa0, &octet_string(style, content, chunk_len.max(1)));
    let encap = wrap(style, 0x30, &[definite(0x06, OID_DATA), econtent].concat());
    let certs = wrap(style, 0xa0, &[]);
    let signers = wrap(style, 0x31, &[]);
    let signed_data = wrap(style, 0x30, &[version, digest_algs, encap, certs, signers].concat());
    let explicit = wrap(style, 0xa0, &signed_data);
    wrap(style, 0x30, &[definite(0x06, OID_SIGNED_DATA), explicit].concat())
}

/// One attachment of a synthetic message.
#[derive(Debug, Clone)]
pub struct FakeFile<'a> {
    /// The `dmFileDescr` attribute, verbatim (may be hostile).
    pub name: &'a str,
    /// The decoded bytes (base64-encoded into the XML).
    pub bytes: &'a [u8],
}

/// Minimal base64 (standard alphabet, padded), so fixtures need no dependency.
pub fn base64_encode(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        out.push(ALPHABET[(n >> 18) as usize & 63] as char);
        out.push(ALPHABET[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            ALPHABET[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            ALPHABET[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

/// Escapes text for an XML attribute or element body.
fn esc(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// A synthetic ISDS message document with the given attachments. `dmDm` sits in
/// its own namespace (`p`), different from its parent's (`q`), as in real files.
pub fn message_xml(files: &[FakeFile<'_>]) -> String {
    message_xml_typed(files, &[])
}

/// Like [`message_xml`], with each attachment's `dmFileMetaType` given in `metas`
/// (by position; a missing entry is `main` for the first file, else `enclosure`).
pub fn message_xml_typed(files: &[FakeFile<'_>], metas: &[&str]) -> String {
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
         <q:MessageDownloadResponse xmlns:q=\"http://example.invalid/ns-q\" xmlns:p=\"http://example.invalid/ns-p\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">\
         <q:dmReturnedMessage><p:dmDm>\
         <p:dmID>12345678</p:dmID>\
         <p:dbIDSender>abc1234</p:dbIDSender>\
         <p:dmSender>Test Sender 1 &amp; Co.</p:dmSender>\
         <p:dmSenderAddress>Testova 1, 11000 Praha 1</p:dmSenderAddress>\
         <p:dmSenderType>10</p:dmSenderType>\
         <p:dbIDRecipient>def5678</p:dbIDRecipient>\
         <p:dmRecipient>test_user_1</p:dmRecipient>\
         <p:dmRecipientAddress>Testova 2, 60200 Brno</p:dmRecipientAddress>\
         <p:dmToHands>test_user_2</p:dmToHands>\
         <p:dmAnnotation>Test annotation</p:dmAnnotation>\
         <p:dmSenderRefNumber>REF-1</p:dmSenderRefNumber>\
         <p:dmSenderIdent>IDENT-S</p:dmSenderIdent>\
         <p:dmRecipientRefNumber>REF-2</p:dmRecipientRefNumber>\
         <p:dmRecipientIdent>IDENT-R</p:dmRecipientIdent>\
         <p:dmLegalTitleLaw>99</p:dmLegalTitleLaw>\
         <p:dmLegalTitleYear>2001</p:dmLegalTitleYear>\
         <p:dmLegalTitleSect>7</p:dmLegalTitleSect>\
         <p:dmLegalTitlePar>3</p:dmLegalTitlePar>\
         <p:dmLegalTitlePoint>b</p:dmLegalTitlePoint>\
         <p:dmPersonalDelivery>true</p:dmPersonalDelivery>\
         <p:dmAllowSubstDelivery>false</p:dmAllowSubstDelivery>\
         <p:dmType>K</p:dmType>\
         <p:dmFiles>",
    );
    for (i, f) in files.iter().enumerate() {
        let default_meta = if i == 0 { "main" } else { "enclosure" };
        let meta = metas.get(i).copied().unwrap_or(default_meta);
        xml.push_str(&format!(
            "<p:dmFile dmMimeType=\"application/octet-stream\" dmFileMetaType=\"{meta}\" dmFileDescr=\"{}\">\
             <p:dmEncodedContent>{}</p:dmEncodedContent></p:dmFile>",
            esc(f.name),
            base64_encode(f.bytes)
        ));
    }
    xml.push_str(
        "</p:dmFiles></p:dmDm>\
         <p:dmHash algorithm=\"SHA-256\">AAAA</p:dmHash>\
         <p:dmDeliveryTime>2026-01-02T10:11:12.000+01:00</p:dmDeliveryTime>\
         <p:dmAcceptanceTime>2026-01-03T09:00:00.000+01:00</p:dmAcceptanceTime>\
         <p:dmMessageStatus>6</p:dmMessageStatus>\
         <p:dmAttachmentSize>12</p:dmAttachmentSize>\
         </q:dmReturnedMessage></q:MessageDownloadResponse>",
    );
    xml
}

/// A synthetic SENT message in the newer ISDS shape: its own namespace, an
/// `isds_send` attribute, no XML declaration, nil elements for most optional
/// fields, and no delivery or acceptance time or status.
pub fn sent_message_xml(files: &[FakeFile<'_>]) -> String {
    let mut xml = String::from(
        "<q:MessageDownloadResponse isds_send=\"true\" xmlns:q=\"http://isds.czechpoint.cz/v20/SentMessage\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">\
         <q:dmReturnedMessage><q:dmDm>\
         <q:dmID>12345678</q:dmID>\
         <q:dbIDSender>abc1234</q:dbIDSender>\
         <q:dmSender>Test Sender 1</q:dmSender>\
         <q:dmSenderAddress xsi:nil=\"true\"/>\
         <q:dmSenderType>10</q:dmSenderType>\
         <q:dbIDRecipient>def5678</q:dbIDRecipient>\
         <q:dmRecipient>test_user_1</q:dmRecipient>\
         <q:dmRecipientAddress xsi:nil=\"true\"></q:dmRecipientAddress>\
         <q:dmToHands xsi:nil=\"true\"/>\
         <q:dmAnnotation>Test sent annotation</q:dmAnnotation>\
         <q:dmSenderRefNumber xsi:nil=\"true\"/>\
         <q:dmLegalTitleLaw xsi:nil=\"true\"/>\
         <q:dmPersonalDelivery xsi:nil=\"true\"/>\
         <q:dmFiles>",
    );
    for (i, f) in files.iter().enumerate() {
        let meta = if i == 0 { "main" } else { "enclosure" };
        xml.push_str(&format!(
            "<q:dmFile dmMimeType=\"application/octet-stream\" dmFileMetaType=\"{meta}\" dmFileDescr=\"{}\">\
             <q:dmEncodedContent>{}</q:dmEncodedContent></q:dmFile>",
            esc(f.name),
            base64_encode(f.bytes)
        ));
    }
    xml.push_str(
        "</q:dmFiles></q:dmDm>\
         <q:dmDeliveryTime xsi:nil=\"true\"/>\
         <q:dmAcceptanceTime xsi:nil=\"true\"/>\
         <q:dmMessageStatus xsi:nil=\"true\"/>\
         </q:dmReturnedMessage></q:MessageDownloadResponse>",
    );
    xml
}

/// A synthetic delivery receipt document with two events. Its `dmDm` carries only
/// the ids, as real receipts do.
pub fn receipt_xml() -> String {
    "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
     <q:GetDeliveryInfoResponse xmlns:q=\"http://example.invalid/ns-q\" xmlns:p=\"http://example.invalid/ns-p\">\
     <q:dmDelivery>\
     <p:dmDm><p:dmID>12345678</p:dmID><p:dbIDSender>abc1234</p:dbIDSender><p:dbIDRecipient>def5678</p:dbIDRecipient></p:dmDm>\
     <p:dmMessageStatus>6</p:dmMessageStatus>\
     <p:dmEvents>\
     <p:dmEvent><p:dmEventTime>2026-01-02T10:11:12.000+01:00</p:dmEventTime><p:dmEventDescr>EV0: delivered to the data box</p:dmEventDescr></p:dmEvent>\
     <p:dmEvent><p:dmEventTime>2026-01-03T09:00:00.000+01:00</p:dmEventTime><p:dmEventDescr>EV5: accepted by login</p:dmEventDescr></p:dmEvent>\
     </p:dmEvents>\
     </q:dmDelivery></q:GetDeliveryInfoResponse>"
        .to_string()
}
