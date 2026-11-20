# cmdr-zfo details

## What a `.zfo` is, and what the folder shows

A `.zfo` is a CMS (PKCS#7) `SignedData` container, BER encoded (indefinite lengths and chunked OCTET STRINGs occur),
whose encapsulated content is ISDS XML. Slice 1 presents it as a read-only folder, the way `.rar` and `.zip` open:

- **Message:** a summary entry named after the message (see "The summary entry"), `envelope.txt` (readable envelope,
  attachment list with each file's kind, events), `message.xml` (the XML exactly as the file holds it), then each
  attachment under its sanitized name.
- **Delivery receipt (dodejka):** `00 Delivery receipt for message <id>.txt`, `receipt.txt` and `receipt.xml`.

There is deliberately no "signature not verified" marker file. Instead the summary, `envelope.txt` and `receipt.txt` all
open with a paragraph saying the signature and time stamp have not been verified, then one plain line that they can be
checked at the official data-box portal (datovka.gov.cz), only if the reader is comfortable uploading the contents (a
confidentiality decision for the user; Cmdr checks nothing itself). The archive volume has no folder-level info line to
put the same words on; a pane-level notice would need a new `Volume` seam and UI, which stays out.

## The summary entry (decision, 2026-11-20)

The complaint: a `.zfo` folder showed `envelope.txt`, `message.xml` and the attachments, and the sender, subject, and
day were visible only after opening a file. Options weighed:

- **(a) Name the file after the gist.** Chosen. The folder listing is the one surface every pane, F3, copy, and Quick
  Look already share, so the data shows with no new UI and no new IPC. The cost is a second small generated file.
- **(b) A pane-level info line.** Rejected: `cmdr-archive` exposes no folder info to the pane (the `Volume` trait has no
  header or notice seam), and a new one touches IPC, the pane, and every translation.
- **(c) Only reorder `envelope.txt`'s fields.** Not enough alone: it still has to be opened. (The key facts already open
  the file; the summary repeats the short list.)

So the first entry is `00 Message from <sender> - <subject> (<yyyy-mm-dd of delivery>).txt` (parts that are missing are
left out; no delivery time on a sent message means no day; the sender falls back to its box ID), or
`00 Delivery receipt for message <id>.txt`. Its text is the not-verified paragraph, the datovka.gov.cz line, Subject,
From, To, Delivered, Message ID, attachment count, and a pointer to `envelope.txt`, which stays the full record. The
name comes from the file's own text, so it is hostile input: each part is put on one line, `/ \ :` become `_`, sender
and subject are cut to 50 and 80 characters, then the name goes through `names::assign_names` (bidi and zero-width marks
removed, controls replaced, 200-byte cap with `.txt` kept, unique against the fixed names) and attachments are named
against it. The `00 ` prefix is there because a pane sorts by name: without it the summary landed beside `message.xml`,
not first. It is a cosmetic, reversible choice (drop the prefix in `render::summary_name` and the tests follow). Sender
and subject are cut by BYTES (40 and 60, on a character boundary), so Czech two-byte letters can't push the day or
`.txt` out of the 200-byte cap. The day is the one written in the file (month 01-12, day 01-31, else left out), never
checked.

**The entry name carries file-controlled text.** A subject can claim anything, including "valid" or "verified", and it
is shown in the name. The not-verified notice is in the body of the summary, `envelope.txt`, and `receipt.txt`, not in
the name; read the name as what the file says, like every other field. One list of invisible and line-breaking
characters (`names::is_hidden`: bidi, zero-width, U+2028/2029, U+061C, U+206A-206F, tag characters, soft hyphen, U+180E)
serves both the names (replaced by `_`) and the texts (dropped, line separators become spaces).

**Attachment kinds.** `dmFileMetaType` is matched case-insensitively after trimming: `main` is "main document",
`enclosure` and `encl` (Datovka's database spelling) "enclosure", `signature` "marked as a signature file (not
checked)", `meta` "marked as metadata (not checked)"; anything else is shown as the file gave it, on one line without
bidi marks. The label sits in `envelope.txt`'s attachment list only. Entry names are the attachments' own names and stay
so.

**Nested `.zfo`.** An attachment named `*.zfo` is listed with its exact bytes and kind, but it does NOT open as a folder
from inside the outer one: `cmdr-fs`'s `archive_boundary_candidate` routes `a.zfo/b.zfo` by the leftmost archive name
and treats `b.zfo` as a plain inner entry, for every format ("nested archives are out of scope",
`cmdr-archive/DETAILS.md` § "Routing and lifecycle"). Pinned by `a_zfo_inside_a_zfo_is_a_plain_inner_entry_too` and the
archive test `the_summary_entry_shows_the_gist_and_a_nested_zfo_stays_a_plain_file`. Opening one means F5 to a real
folder first. What is missing: a router that can mint an `ArchiveVolume` whose parent is another `ArchiveVolume`.

## The plan (slice 1)

1. This crate: `ber` (find `eContent`), `xml` (read the envelope, events, `dmFile`s), `names`, `render`, `read_folder`.
2. `cmdr-fs`: `ArchiveFormat::Zfo` and the `.zfo` suffix. `cmdr-archive`: the magic sniff, and a new reading arm
   (`EntryStore::Zfo`) that serves the entries from memory through the existing `ArchiveEntryReader`.
3. The pane: `.zfo` joins the supported archive suffixes, so Enter, F5, F3, and open-with-default-app ride the same code
   `.rar` uses; no new IPC command.

Out of scope: verifying the signature or time stamp, a pane-level notice (see "The summary entry" for what stands in),
writing a `.zfo`, `.zfo` inside an archive parent that is remote (it reads through the same byte-source seam as every
format).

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
  (`dmDm` can sit in a different namespace than its parent). If neither root nor `dmReturnedMessage` says "message", the
  first `dmFiles` does (only a message holds one).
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

**Newer shapes (tolerated, tested on synthetic fixtures built from the documented description, not from a real file):**
a sent message in the namespace `http://isds.czechpoint.cz/v20/SentMessage` with an `isds_send` attribute (ignored; no
namespace is compared), no XML declaration, a UTF-8 byte-order mark before the XML, most optional children carrying
`xsi:nil="true"` (missing, so no line is shown), and no `dmDeliveryTime`, `dmAcceptanceTime`, or `dmMessageStatus` (the
"Delivered" line and the summary's day are simply absent). A delivery receipt (`GetDeliveryInfoResponse`) is unchanged.
The container's `eContent` may be a constructed OCTET STRING of chunks (BER, indefinite length, 1000-byte chunks);
`ber.rs` joins the chunks BEFORE the XML parser sees a byte, so a tag or text cut at a chunk border is whole
(`a_tag_split_across_two_chunks_is_joined_before_parsing` tries every chunk size from 1 to 39 plus a border inside
`<p:dmID>`).

**Quirks:** the CMS `eContent` is an OCTET STRING often built from BER chunks with indefinite lengths (joined); no
`eContent` is `NoContent`. All whitespace is stripped from base64 before a standard padded decode; an empty
`dmEncodedContent` is an empty attachment; invalid base64 is `InvalidBase64`, never a silent drop. `xsi:nil="true"`, an
empty or blank text, and an empty attribute (`dmMimeType=""`) all mean missing. `dmPersonalDelivery` and
`dmAllowSubstDelivery` accept `true`/`false` and `1`/`0`; anything else is missing. A missing `dmID` is
`MissingMessageId` (the first `dmID` is the message ID); everything else is optional. Not read: `dmHash`,
`dmQTimestamp`.

## Public surface

Eight root items, no handle type, no public module beyond the `testing`-gated `test_fixtures`: `read_folder`,
`looks_like_zfo`, `Limits`, `ZfoEntry`, `ZfoError`, and three text helpers, `safe_names`, `one_line`, `plausible_day`.
**Decision/Why (2026-11-20):** the helpers exist so `cmdr-datovka-db` (the Datovka message database reader, which reuses
`read_folder` for each stored message) names its message folders and writes its texts by exactly the rules the `.zfo`
entries follow, one list of hidden characters, instead of copying them. The parsed model stays private: the host needs
entries, not a schema. The ceiling lives in `index-crate-isolation`; a wider surface is argued here first.
