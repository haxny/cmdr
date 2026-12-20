# cmdr-zfo

Reads a Czech ISDS data-box message file (`.zfo`) into the entries of a read-only folder: bytes in, `(name, bytes)`
entries out. Volume-free; `cmdr-archive` (`ArchiveFormat::Zfo`) turns the entries into a browsable tree. Depends on
`quick-xml` and `base64` only (no SQLite: `cmdr-datovka-db` reads Datovka databases and reuses `read_folder`).

## Module map

- `src/lib.rs`: the whole public surface (`read_folder`, `looks_like_zfo`, `Limits`, `ZfoEntry`, `ZfoError`, and the
  name and text helpers `safe_names`, `one_line`, `plausible_day` that `cmdr-datovka-db` shares).
- `src/ber.rs`: the minimal BER reader that finds the CMS `eContent`. `src/xml.rs`: the ISDS XML reader.
- `src/names.rs`: safe, unique attachment names. `src/render.rs`: summary, `envelope.txt` / `receipt.txt` text.
- `src/test_fixtures.rs`: synthetic `.zfo` builders, `pub` under the `testing` feature so the archive tests use them.

## Must-knows

- **Never claim verification.** The signature and the time stamp are NOT checked, and `envelope.txt` / `receipt.txt`
  open by saying so (and point to the official portal for a real check). ❌ No wording that reads as verified, valid, or
  authentic; `the_envelope_says_the_signature_...` pins it.
- **The first entry is a summary named after the message** (sender, subject, day), so the folder shows the gist
  unopened. Its name is hostile text: it goes through `names::assign_names` like an attachment.
- **Hostile input is the normal case.** Every BER length is checked against the bytes left before anything is sliced,
  nesting is capped, and a truncated file is a typed `ZfoError`, never a panic. ❌ Don't `unwrap`, index, or recurse
  without a depth cap in `ber.rs`.
- **Attachment names are never trusted.** They pass `names::assign_names` (last component, no separators or bidi marks,
  unique case-insensitively, reserved generated names protected), then `cmdr-archive`'s `sanitize_entry_name` again.
- **Size caps leave an attachment OUT with a stated reason; they don't fail the folder.** Input size, attachment count,
  invalid base64, and a missing `dmID` are typed errors. The base64 text is size-checked before it's decoded.
- **Element names are matched by LOCAL name, anywhere; namespaces are never compared.** Names are verified by a report
  on a 2011 archive (`DETAILS.md` § "Element names"); newer shapes are tolerated, tested on fakes only.
- **Fixtures are synthetic and obviously fake.** ❌ Never read, copy, or imitate a real `.zfo` in tests or docs.

Design, limits, and the element-name evidence: `DETAILS.md`. Read it before any non-trivial work here.
