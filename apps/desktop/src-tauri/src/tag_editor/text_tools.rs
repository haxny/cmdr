//! Find/replace and "format a field from a Multi-Rename mask", run over the tag session by
//! Multi-Rename's own engine (`Transform`/`Replace` for the search, `Mask` for the mask), so the
//! wildcard, case and regex rules and the `[N3-]`-style ranges are the ones Multi-Rename has.
//!
//! Both validate (compile the search, parse the mask) before anything is touched. Neither strips
//! diacritics: a result that brings them in shows in `view.diacritics` like a typed edit does.

use std::path::{Path, PathBuf};

use cmdr_media_meta::MediaFacts;
use cmdr_tags::tools::PadNumbers;
use cmdr_tags::{FileTags, TagField};
use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

use super::czech_encoding::{EncodingFixPick, fix_czech};
use super::session::{TagEditorError, edit_scoped};
use super::view::TagEditorView;
use crate::multi_rename::mask::{Mask, NumberWidth, RowFacts, RowMedia};
use crate::multi_rename::transform::{CompiledTransform, Replace, Transform};

/// One find/replace of a saved list: `Replace`'s settings. `fields: None` is every field the
/// track has a value in, so a list saved that way keeps working when a field is added.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ReplaceStep {
    pub fields: Option<Vec<TagField>>,
    pub search: String,
    pub replace: String,
    pub case_sensitive: bool,
    pub first_only: bool,
    pub regex: bool,
    /// After the replacement, drops a closing full stop (not an ellipsis). Absent in a list saved before it existed.
    #[serde(default)]
    pub strip_trailing_dot: bool,
    /// After that, brings the numbers to N digits (`1` to `01`): a one-shot step on the value, never stored state.
    #[serde(default)]
    pub pad_numbers: Option<PadNumbers>,
}

/// A step ready to run: the search compiled (an empty search is no search, so a step may only strip or pad).
struct CompiledStep {
    fields: Option<Vec<TagField>>,
    search: Option<CompiledTransform>,
    strip_trailing_dot: bool,
    pad_numbers: Option<PadNumbers>,
}

impl ReplaceStep {
    fn compile(&self) -> Result<CompiledStep, TagEditorError> {
        let search = if self.search.is_empty() {
            None
        } else {
            Some(
                Transform {
                    replace: Some(Replace {
                        search: self.search.clone(),
                        replace: self.replace.clone(),
                        case_sensitive: self.case_sensitive,
                        first_only: self.first_only,
                        include_extension: false,
                        regex: self.regex,
                        substitute: false,
                    }),
                    ..Transform::default()
                }
                .compile()
                .map_err(|_| TagEditorError::BadRegex)?,
            )
        };
        Ok(CompiledStep {
            fields: self.fields.clone(),
            search,
            strip_trailing_dot: self.strip_trailing_dot,
            pad_numbers: self.pad_numbers,
        })
    }
}

impl CompiledStep {
    /// The value after the replacement, the closing dot's removal, and the padding, in that order.
    fn apply(&self, value: &str) -> String {
        let mut text = self
            .search
            .as_ref()
            .map_or_else(|| value.to_string(), |search| search.apply(value, "").0);
        if self.strip_trailing_dot {
            text = cmdr_tags::text::strip_trailing_dot(&text);
        }
        if let Some(pad) = self.pad_numbers {
            text = cmdr_tags::text::pad_numbers(&text, pad);
        }
        text
    }
}

/// A text tool over tag fields.
#[derive(Debug, Clone, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum TagTextTool {
    /// Replaces `search` with `replace` in every value of each listed field. Case-insensitive
    /// unless `case_sensitive`; plain search takes Multi-Rename's wildcards, `regex` a regular
    /// expression with `$1` groups. A value that becomes empty is dropped, and a field with no
    /// value left is removed.
    Replace {
        fields: Vec<TagField>,
        search: String,
        replace: String,
        case_sensitive: bool,
        first_only: bool,
        regex: bool,
        /// After the replacement, drops a closing full stop. An empty `search` then replaces nothing.
        #[serde(default)]
        strip_trailing_dot: bool,
        /// After that, pads the numbers to N digits (one-shot, not stored).
        #[serde(default)]
        pad_numbers: Option<PadNumbers>,
    },
    /// Runs `steps` one after another over every track, as ONE edit (one undo step). Each step is
    /// `Replace` (with its optional closing-dot strip and number padding); all of them compile first, and one that doesn't is `BadRegex` with nothing changed.
    Steps { steps: Vec<ReplaceStep> },
    /// Rebuilds `field` from a Multi-Rename `mask`. `[N]` is the field's current FIRST value,
    /// `[=tag.album]` and the like read the file's other fields. A multi-value `field` fed by a mask
    /// that is exactly one multi-value tag (`[=tag.composer]`) takes that tag's values as they are;
    /// any other mask renders one text, which a multi-value `field` splits on `;` (a single-value
    /// field keeps it whole). A file whose mask has no value for it (a `FieldGap`) is left
    /// unchanged; the result is trimmed, and an empty one removes the field.
    Format { field: TagField, mask: String },
    /// Runs the ticked Multi-Rename text options over every value of each listed field, after the Czech repair
    /// (`mojibake_fields`), in Multi-Rename's order: Greek to Latin, Remove diacritics, Normalize Unicode (NFC), so the
    /// results match file renames. Fields not listed (Comment and Description by default in the
    /// UI) are untouched.
    Text {
        fields: Vec<TagField>,
        /// Fields to repair Czech text in that was read from Windows-1250 bytes as Latin-1 (`èert` to `čert`);
        /// empty for no repair. Runs first, so the other options see the repaired text.
        mojibake_fields: Vec<TagField>,
        /// Drops a closing full stop (not an ellipsis) from each value, before the padding.
        #[serde(default)]
        strip_trailing_dot: bool,
        /// Pads the numbers to N digits (one-shot, not stored), before Greek, diacritics and NFC.
        #[serde(default)]
        pad_numbers: Option<PadNumbers>,
        greek_to_latin: bool,
        remove_diacritics: bool,
        normalize_unicode: bool,
    },
    /// Repairs Czech text saved as Windows-1250 and read as Windows-1252 (`czech_encoding::fix_czech`) in each listed
    /// field. `only` names the previewed rows to apply (what the user left ticked); `None` applies every row the
    /// preview lists. Everything else, and every value the repair doesn't accept, is untouched.
    FixCzechEncoding {
        fields: Vec<TagField>,
        only: Option<Vec<EncodingFixPick>>,
    },
}

/// Runs `tool` over the readable tracks at `scope` (every one for `None`).
pub fn run(session_id: &str, tool: TagTextTool, scope: Option<Vec<String>>) -> Result<TagEditorView, TagEditorError> {
    match tool {
        TagTextTool::Replace {
            fields,
            search,
            replace,
            case_sensitive,
            first_only,
            regex,
            strip_trailing_dot,
            pad_numbers,
        } => {
            let step = ReplaceStep {
                fields: Some(fields),
                search,
                replace,
                case_sensitive,
                first_only,
                regex,
                strip_trailing_dot,
                pad_numbers,
            };
            let compiled = step.compile()?;
            edit_scoped(session_id, scope, move |_, before, _| Ok(replace_in(before, &compiled)))
        }
        TagTextTool::Steps { steps } => {
            let compiled = compile_steps(&steps)?;
            edit_scoped(session_id, scope, move |_, before, _| {
                Ok(apply_compiled(before, &compiled))
            })
        }
        TagTextTool::Format { field, mask } => {
            let parsed = Mask::parse(&mask).map_err(|error| TagEditorError::BadMask { error })?;
            let lone = lone_tag_source(&mask).filter(|_| field.is_multi());
            edit_scoped(session_id, scope, move |paths, before, _| {
                Ok(format_field(paths, before, field, &parsed, lone))
            })
        }
        TagTextTool::Text {
            fields,
            mojibake_fields,
            strip_trailing_dot,
            pad_numbers,
            greek_to_latin,
            remove_diacritics,
            normalize_unicode,
        } => edit_scoped(session_id, scope, move |_, before, _| {
            let clean = |value: &str| {
                let mut text = value.to_string();
                if strip_trailing_dot {
                    text = cmdr_tags::text::strip_trailing_dot(&text);
                }
                if let Some(pad) = pad_numbers {
                    text = cmdr_tags::text::pad_numbers(&text, pad);
                }
                if greek_to_latin {
                    text = crate::multi_rename::transliterate::greek_to_latin(&text);
                }
                if remove_diacritics {
                    text = cmdr_tags::text::remove_diacritics(&text);
                }
                if normalize_unicode {
                    text = text.nfc().collect();
                }
                text
            };
            let repaired = cmdr_tags::tools::fix_mojibake(before, &mojibake_fields);
            Ok(map_values(&repaired, &fields, clean))
        }),
        TagTextTool::FixCzechEncoding { fields, only } => edit_scoped(session_id, scope, move |paths, before, _| {
            Ok(fix_czech_values(paths, before, &fields, only.as_deref()))
        }),
    }
}

/// `files` with the Czech encoding repair applied to each value of `fields` that `only` allows (`None`: all).
fn fix_czech_values(
    paths: &[PathBuf],
    files: &[FileTags],
    fields: &[TagField],
    only: Option<&[EncodingFixPick]>,
) -> Vec<FileTags> {
    paths
        .iter()
        .zip(files)
        .map(|(path, file)| {
            let path_text = path.to_string_lossy();
            let mut out = file.clone();
            for field in fields {
                let Some(values) = out.fields.get_mut(field) else {
                    continue;
                };
                for value in values.iter_mut() {
                    let picked = only.is_none_or(|picks| {
                        picks
                            .iter()
                            .any(|pick| pick.path == path_text && pick.field == *field && pick.before == *value)
                    });
                    if let Some(fixed) = fix_czech(value).filter(|_| picked) {
                        *value = fixed;
                    }
                }
            }
            out
        })
        .collect()
}

/// `files` with `clean` applied to each value of `fields`.
fn map_values(files: &[FileTags], fields: &[TagField], clean: impl Fn(&str) -> String) -> Vec<FileTags> {
    files
        .iter()
        .map(|file| {
            let mut out = file.clone();
            for field in fields {
                if let Some(values) = out.fields.get_mut(field) {
                    *values = values.iter().map(|value| clean(value)).collect();
                }
            }
            out
        })
        .collect()
}

/// Every step compiled, or `BadRegex` for the first that won't.
fn compile_steps(steps: &[ReplaceStep]) -> Result<Vec<CompiledStep>, TagEditorError> {
    steps.iter().map(ReplaceStep::compile).collect()
}

/// `files` after each compiled step in turn, the next seeing the last's result.
fn apply_compiled(files: &[FileTags], steps: &[CompiledStep]) -> Vec<FileTags> {
    steps
        .iter()
        .fold(files.to_vec(), |files, step| replace_in(&files, step))
}

/// `files` after `steps`, in memory: what a saved list does to a session's tags.
#[cfg(test)]
pub(super) fn apply_steps(files: &[FileTags], steps: &[ReplaceStep]) -> Result<Vec<FileTags>, TagEditorError> {
    Ok(apply_compiled(files, &compile_steps(steps)?))
}

/// `files` with the search run over each value of `fields`, dropping values that end up empty.
fn replace_in(files: &[FileTags], step: &CompiledStep) -> Vec<FileTags> {
    files
        .iter()
        .map(|file| {
            let mut out = file.clone();
            let listed: Vec<TagField> = step
                .fields
                .as_deref()
                .map_or_else(|| file.fields.keys().copied().collect(), <[_]>::to_vec);
            for field in &listed {
                if let Some(values) = out.fields.get_mut(field) {
                    *values = values
                        .iter()
                        .map(|value| step.apply(value))
                        .filter(|value| !value.is_empty())
                        .collect();
                    if values.is_empty() {
                        out.fields.remove(field);
                    }
                }
            }
            out
        })
        .collect()
}

/// The multi-value field a mask names and nothing else (`[=tag.composer]`, case-insensitive), or `None`.
pub(super) fn lone_tag_source(mask: &str) -> Option<TagField> {
    let name = mask.trim().strip_prefix("[=")?.strip_suffix(']')?.to_ascii_lowercase();
    let field = match name.strip_prefix("tag.")? {
        "artist" => TagField::Artist,
        "albumartist" => TagField::AlbumArtist,
        "performer" => TagField::Performer,
        "composer" => TagField::Composer,
        "genre" => TagField::Genre,
        "translator" => TagField::Translator,
        "www" => TagField::Www,
        _ => return None,
    };
    Some(field)
}

/// The values a rendered `text` stands for in `field`: split on `;` (trimmed, empties and repeats dropped)
/// for a multi-value field, the whole text for any other.
fn rendered_values(field: TagField, text: &str) -> Vec<String> {
    if !field.is_multi() {
        return vec![text.to_string()];
    }
    let mut values: Vec<String> = Vec::new();
    for part in text.split(';').map(str::trim).filter(|part| !part.is_empty()) {
        if !values.iter().any(|seen| seen == part) {
            values.push(part.to_string());
        }
    }
    values
}

/// `files` with `field` rebuilt from `mask`, each file's position in the scope as its counter. `lone` is the
/// multi-value field the whole mask copies (`lone_tag_source`), whose values then pass over untouched.
fn format_field(
    paths: &[PathBuf],
    files: &[FileTags],
    field: TagField,
    mask: &Mask,
    lone: Option<TagField>,
) -> Vec<FileTags> {
    let all_facts: Vec<MediaFacts> = files.iter().map(media_facts_of).collect();
    let number_width = NumberWidth::of(&all_facts);
    paths
        .iter()
        .zip(files)
        .zip(&all_facts)
        .enumerate()
        .map(|(position, ((path, tags), facts))| {
            let current = tags
                .fields
                .get(&field)
                .and_then(|values| values.first())
                .cloned()
                .unwrap_or_default();
            let row = RowFacts {
                file_name: &current,
                is_directory: true,
                parent: &folder_name(path.parent()),
                grandparent: &folder_name(path.parent().and_then(Path::parent)),
                modified: None,
                position,
                media: RowMedia::Read(facts),
                number_width,
            };
            let mut out = tags.clone();
            if let Some(source) = lone {
                match tags.fields.get(&source).filter(|values| !values.is_empty()) {
                    Some(values) => out.fields.insert(field, values.clone()),
                    None => out.fields.remove(&field),
                };
            } else if let Ok(text) = mask.render(&row) {
                let values = rendered_values(field, text.trim());
                if values.is_empty() {
                    out.fields.remove(&field);
                } else {
                    out.fields.insert(field, values);
                }
            }
            out
        })
        .collect()
}

fn folder_name(folder: Option<&Path>) -> String {
    folder
        .and_then(Path::file_name)
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// What the `[=tag.*]` placeholders read from `tags`: the text fields' first value (the
/// multi-value fields, performer, composer, translator and web address, all of them), the track
/// and disc and their totals as integers, the year from the first four digits of Date, and Date
/// as stored.
pub(super) fn media_facts_of(tags: &FileTags) -> MediaFacts {
    let first = |field: TagField| tags.fields.get(&field).and_then(|values| values.first()).cloned();
    let all = |field: TagField| tags.fields.get(&field).cloned().unwrap_or_default();
    // `3/12` is track 3 of 12: the N, as the mask side reads it.
    let number = |field: TagField| {
        first(field).and_then(|text| text.split('/').next().and_then(|n| n.trim().parse::<i64>().ok()))
    };
    MediaFacts {
        title: first(TagField::Title),
        artist: all(TagField::Artist),
        album_artist: all(TagField::AlbumArtist),
        album: first(TagField::Album),
        genre: all(TagField::Genre),
        comment: first(TagField::Comment),
        track: number(TagField::Track),
        disc: number(TagField::Disc),
        year: first(TagField::Date).and_then(|date| {
            let digits: String = date.chars().take(4).collect();
            digits.parse::<i64>().ok().filter(|_| digits.len() == 4)
        }),
        performer: all(TagField::Performer),
        composer: all(TagField::Composer),
        publisher: first(TagField::Publisher),
        date: first(TagField::Date),
        total_tracks: number(TagField::TrackTotal),
        total_discs: number(TagField::DiscTotal),
        description: first(TagField::Description),
        translator: all(TagField::Translator),
        www: all(TagField::Www),
        ..MediaFacts::default()
    }
}
