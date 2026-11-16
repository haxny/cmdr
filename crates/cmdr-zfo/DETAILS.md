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

## Element names

**Verified by report, not by this crate's author** (a reader that parsed a real 2011 archive, 33 of 33 messages, sent
names and structure only; no file was read here). Newer ISDS (2020+) XML is not systematically tested. The tests prove
the reader agrees with `test_fixtures.rs`, which follows that report.

- **Variant:** by the root's LOCAL name: `MessageDownloadResponse` or `SignedMessageDownloadResponse` is a message,
  `GetDeliveryInfoResponse` or `GetSignedDeliveryInfoResponse` a receipt. Fallback: the first `dmReturnedMessage` means
  message, the first `dmDelivery` receipt; otherwise `UnknownDocument`. Namespace prefixes and URIs are never compared
  (`dmDm` can sit in a different namespace than its parent).
- **Message:**
  `dmReturnedMessage > dmDm > dmID, dbIDSender, dmSender, dmSenderAddress, dmSenderType, dbIDRecipient, dmRecipient, dmRecipientAddress, dmToHands, dmAnnotation, dmSenderRefNumber, dmSenderIdent, dmRecipientRefNumber, dmRecipientIdent, dmLegalTitleLaw / Year / Sect / Par / Point, dmPersonalDelivery, dmAllowSubstDelivery, dmType`,
  and `dmDm > dmFiles > dmFile` (repeats; attributes `dmFileDescr`, `dmFileMetaType`, `dmMimeType`) `> dmEncodedContent`
  (base64). Siblings of `dmDm`: `dmHash` (ignored), `dmDeliveryTime`, `dmAcceptanceTime`, `dmMessageStatus`,
  `dmAttachmentSize` (kB). Times are ISO 8601 with milliseconds and offset, kept as text. Box IDs are 7 characters.
- **Receipt:** `dmDelivery > dmDm` (may hold only `dmID`, `dbIDSender`, `dbIDRecipient`),
  `dmDelivery > dmMessageStatus`, `dmDelivery > dmEvents > dmEvent > dmEventTime, dmEventDescr`.
- **Events:** a `dmEventTime` precedes its `dmEventDescr`; any such pair anywhere is an event. The code is the text
  before the first colon, only when it is `EV` plus digits (`EV0`, `EV5`, `EV11`), else none.
- Matching is by local name, anywhere, first occurrence wins; the code does not check nesting.

**Quirks:** the CMS `eContent` is an OCTET STRING often built from BER chunks with indefinite lengths (joined); no
`eContent` is `NoContent`. All whitespace is stripped from base64 before a standard padded decode; an empty
`dmEncodedContent` is an empty attachment; invalid base64 is `InvalidBase64`, never a silent drop. `xsi:nil="true"`, an
empty or blank text, and an empty attribute (`dmMimeType=""`) all mean missing. `dmPersonalDelivery` and
`dmAllowSubstDelivery` accept `true`/`false` and `1`/`0`; anything else is missing. A missing `dmID` is
`MissingMessageId` (the first `dmID` is the message ID); everything else is optional. Not read: `dmHash`,
`dmQTimestamp`.

## Public surface

Five root items (`read_folder`, `looks_like_zfo`, `Limits`, `ZfoEntry`, `ZfoError`), no handle type, no public module
beyond the `testing`-gated `test_fixtures`. The parsed model stays private: the host needs entries, not a schema. The
ceiling lives in `index-crate-isolation`; a wider surface is argued here first.
