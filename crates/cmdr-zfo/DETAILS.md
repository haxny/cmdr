# cmdr-zfo details

## What a `.zfo` is, and what the folder shows

A `.zfo` is a CMS (PKCS#7) `SignedData` container, BER encoded (indefinite lengths and chunked OCTET STRINGs occur),
whose encapsulated content is ISDS XML. Slice 1 presents it as a read-only folder, the way `.rar` and `.zip` open:

- **Message:** `envelope.txt` (readable envelope, attachment list, events), `message.xml` (the XML exactly as the file
  holds it), then each attachment under its sanitized name.
- **Delivery receipt (dodejka):** `receipt.txt` and `receipt.xml`.

There is deliberately no "signature not verified" marker file. Instead `envelope.txt` and `receipt.txt` both open with a
paragraph saying the signature and time stamp have not been verified. The archive volume has no folder-level info line
to put the same words on, so that line is the one place the wording lives; a pane-level notice would need a new `Volume`
seam and UI, which slice 1 leaves out.

## The plan (slice 1)

1. This crate: `ber` (find `eContent`), `xml` (read the envelope, events, `dmFile`s), `names`, `render`, `read_folder`.
2. `cmdr-fs`: `ArchiveFormat::Zfo` and the `.zfo` suffix. `cmdr-archive`: the magic sniff, and a new reading arm
   (`EntryStore::Zfo`) that serves the entries from memory through the existing `ArchiveEntryReader`.
3. The pane: `.zfo` joins the supported archive suffixes, so Enter, F5, F3, and open-with-default-app ride the same code
   `.rar` uses; no new IPC command.

Out of scope: verifying the signature or time stamp, a pane-level notice, writing a `.zfo`, `.zfo` inside an archive
parent that is remote (it reads through the same byte-source seam as every format).

## Decisions

- **Own minimal BER reader, no ASN.1 crate.** Only one path is walked (`ContentInfo` to `eContent`), and the
  hostile-input rules (checked lengths, depth cap, finish-every-level so a truncated file is never half-accepted) are
  easier to hold in 60 lines we own than to audit in a general decoder. `ber_test.rs` covers definite, indefinite,
  chunked, truncation at every byte, claimed-length bombs, and depth bombs.
- **Elements are matched by local name, anywhere.** See "Element names". It makes a wrong guess about nesting harmless,
  at the cost of taking the first occurrence of a field.
- **A cap leaves an attachment out with a reason, it doesn't fail the folder.** `Limits` defaults: 160 MiB file, 50 MiB
  per attachment, 100 MiB total, 1,000 attachments, XML depth 64 (ISDS itself caps a message at 20 MB). Memory is the
  file plus the decoded attachments, transiently per decode (`cmdr-archive` decodes once for the tree and once per
  opened file, and keeps nothing between). An over-cap attachment is listed in `envelope.txt` as "not shown: ...". A
  file over the input cap, or with too many attachments, is a typed error and the folder doesn't open.
- **No `DOCTYPE`.** An ISDS document never has one; refusing it removes entity handling from the threat model.
- **Names:** last path component, separators / colon / controls / bidi and zero-width marks replaced by `_`, leading
  dots stripped, cut to 200 bytes with the extension kept, unique case-insensitively with ` (2)` before the extension,
  and the four generated names reserved. No Unicode normalization is applied (no dependency for it); the archive layer's
  own sanitizer runs after.

## Element names (UNVERIFIED against a real file)

Written from knowledge of the ISDS web-service schema; the public C# snippet (a gist that decodes the PKCS#7) could not
be fetched in the session that wrote this, and no real `.zfo` was read on purpose (they hold private legal data). So
every name below is **unverified**, and the tests only prove the reader agrees with `test_fixtures.rs`, which follows
the same reading.

- Envelope text fields: `dmID`, `dbIDSender`, `dmSender`, `dmSenderAddress`, `dbIDRecipient`, `dmRecipient`,
  `dmRecipientAddress`, `dmAnnotation`, `dmSenderRefNumber`, `dmRecipientRefNumber`, `dmToHands`, `dmDeliveryTime`,
  `dmAcceptanceTime`, `dmMessageStatus`.
- Events: `dmEvent` containing `dmEventTime` and `dmEventDescr`.
- Attachments: `dmFile` with attributes `dmFileDescr` (name), `dmMimeType`, `dmFileMetaType`, containing
  `dmEncodedContent` (base64).
- Document kind: any `dmFile` means a message; otherwise a root ending in `DeliveryInfoResponse` or a `dmDelivery`
  element means a receipt; otherwise a `dmDm` element or a `MessageDownloadResponse` root means a message (no
  attachments). Anything else is `UnknownDocument`.
- Not read at all: `dmHash`, `dmQTimestamp`, `dmAttachmentSize`, and the sender/recipient type and legal-title fields.

When a real file shows a different name or nesting, fix `xml.rs` and `test_fixtures.rs` together and replace this list
with `(verified on <file kind>, <date>)`.

## Public surface

Five root items (`read_folder`, `looks_like_zfo`, `Limits`, `ZfoEntry`, `ZfoError`), no handle type, no public module
beyond the `testing`-gated `test_fixtures`. The parsed model stays private: the host needs entries, not a schema. The
ceiling lives in `index-crate-isolation`; a wider surface is argued here first.
