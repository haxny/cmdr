//! Multi-volume RAR sets: finding a set's parts by name, and the byte source
//! that carries them all to the RAR reader.
//!
//! A set is recognized from the entered file's NAME alone, the two ways WinRAR
//! names its volumes:
//!
//! - new style: `name.part1.rar`, `name.part2.rar`, … (the digit width the
//!   entered name uses, so `part01` pairs with `part02`);
//! - old style: `name.rar`, then `name.r00` … `name.r99`, `name.s00`, …
//!
//! The parts are gathered in order from the SAME volume (directory) as the
//! entered file, starting at part 1, until the first one that's missing. The
//! RAR reader then registers each part with libarchive as its own volume
//! (`archive_read_append_callback_data`), and libarchive moves from one to the
//! next as it reaches each part's end. Entering a later part (`name.part2.rar`)
//! browses the whole set from part 1, as WinRAR does; only when part 1 itself is
//! missing does the entered part open alone.
//!
//! A missing LATER part isn't an error here: the set lists from the parts that
//! exist, and reading an entry that runs into the gap fails `Corrupt` ("part 3
//! of the set is missing"), classified by the reader from its own record of
//! having reached the end of the last part.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::format::ArchiveFormat;
use super::source::{ArchiveByteSource, LocalFileSource};

/// The most parts a set may gather. WinRAR's old-style names run out at
/// `.z99` (900 parts); new-style ones don't, so this bounds a directory walk
/// over a hostile listing.
pub(crate) const MAX_VOLUME_PARTS: usize = 1000;

/// How a RAR multi-volume set names its parts, read off one member's file name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RarSetNaming {
    /// Everything before the volume suffix (`name` in `name.part1.rar`).
    stem: String,
    style: Style,
    /// 0-based index of the part the name itself denotes.
    entered: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Style {
    /// `stem.{word}{n:0width}{ext}`, `n` from 1.
    Part { word: String, width: usize, ext: String },
    /// `stem{ext}`, then `stem.r00`, `stem.r01`, … (upper case for `.RAR`).
    Old { ext: String, upper: bool },
}

impl RarSetNaming {
    /// The naming `path`'s file name implies, or `None` for a name that isn't
    /// a `.rar` file.
    pub(crate) fn from_path(path: &Path) -> Option<Self> {
        Self::from_file_name(path.file_name()?.to_str()?)
    }

    /// The naming `name` implies: new style for `*.partN.rar` (N ≥ 1), old style
    /// for any other `*.rar`, `None` otherwise.
    pub(crate) fn from_file_name(name: &str) -> Option<Self> {
        let dot = name.len().checked_sub(4)?;
        let (base, ext) = (name.get(..dot)?, name.get(dot..)?);
        if !ext.eq_ignore_ascii_case(".rar") || base.is_empty() {
            return None;
        }
        if let Some((stem, token)) = base.rsplit_once('.')
            && !stem.is_empty()
            && let Some(word) = token.get(..4)
            && word.eq_ignore_ascii_case("part")
            && let Some(digits) = token.get(4..)
            && !digits.is_empty()
            && digits.bytes().all(|b| b.is_ascii_digit())
            && let Ok(number) = digits.parse::<usize>()
            && number >= 1
        {
            return Some(Self {
                stem: stem.to_string(),
                style: Style::Part {
                    word: word.to_string(),
                    width: digits.len(),
                    ext: ext.to_string(),
                },
                entered: number - 1,
            });
        }
        Some(Self {
            stem: base.to_string(),
            style: Style::Old {
                ext: ext.to_string(),
                upper: ext == ".RAR",
            },
            entered: 0,
        })
    }

    /// The file name of part `index` (0-based), or `None` past what the style
    /// can name.
    pub(crate) fn part_name(&self, index: usize) -> Option<String> {
        if index >= MAX_VOLUME_PARTS {
            return None;
        }
        match &self.style {
            Style::Part { word, width, ext } => Some(format!("{}.{word}{:0width$}{ext}", self.stem, index + 1)),
            Style::Old { ext, upper } => {
                let Some(k) = index.checked_sub(1) else {
                    return Some(format!("{}{ext}", self.stem));
                };
                let letter = u8::try_from(k / 100).ok().and_then(|step| b'r'.checked_add(step))?;
                if letter > b'z' {
                    return None;
                }
                let letter = if *upper {
                    char::from(letter.to_ascii_uppercase())
                } else {
                    char::from(letter)
                };
                Some(format!("{}.{letter}{:02}", self.stem, k % 100))
            }
        }
    }

    /// 0-based index of the part the parsed name denotes.
    pub(crate) fn entered_index(&self) -> usize {
        self.entered
    }

    /// Whether a lone part 1 is just a plain archive: an old-style `name.rar`
    /// with no `name.r00` beside it is an ordinary single-file RAR, while a lone
    /// `name.part1.rar` names itself part of a set.
    fn lone_first_part_is_plain(&self) -> bool {
        matches!(self.style, Style::Old { .. })
    }
}

/// A multi-volume set's parts as ONE byte source: reads go to part 1 (so any
/// caller that isn't set-aware sees the first volume, as before), and the RAR
/// reader asks [`ArchiveByteSource::volume_parts`] for the rest.
pub(crate) struct VolumeSetSource {
    /// Never empty: `parts[0]` is part 1.
    parts: Vec<Arc<dyn ArchiveByteSource>>,
}

impl VolumeSetSource {
    /// A set whose part 1 is `first`, followed by `rest` in order.
    pub(crate) fn new(first: Arc<dyn ArchiveByteSource>, rest: Vec<Arc<dyn ArchiveByteSource>>) -> Self {
        let mut parts = Vec::with_capacity(rest.len() + 1);
        parts.push(first);
        parts.extend(rest);
        Self { parts }
    }

    fn first(&self) -> &Arc<dyn ArchiveByteSource> {
        // `new` always stores `first`; index 0 exists.
        &self.parts[0]
    }
}

impl ArchiveByteSource for VolumeSetSource {
    fn size(&self) -> u64 {
        self.first().size()
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<usize> {
        self.first().read_at(offset, buf)
    }
    fn volume_parts(&self) -> Option<&[Arc<dyn ArchiveByteSource>]> {
        Some(&self.parts)
    }
}

/// What to open for `path` once its parts are known: the single entered file,
/// or a set from part 1.
pub(crate) enum SetPlan {
    /// Not a set (or part 1 is missing): open `path` alone.
    Single,
    /// Open these paths, part 1 first, as one [`VolumeSetSource`].
    Set(Vec<PathBuf>),
}

/// The walk that finds a set's parts, one existence probe at a time, so the
/// local walk (`std::fs`, blocking) and the remote one (the parent volume's
/// metadata, async) share the order and the stopping rules: ask
/// [`probe`](Self::probe) which path to check, report with
/// [`answer`](Self::answer), and [`finish`](Self::finish) once `probe` is `None`.
pub(crate) struct PartWalk {
    naming: Option<RarSetNaming>,
    dir: PathBuf,
    /// Found so far, part 1 first.
    parts: Vec<PathBuf>,
    /// The path the next probe checks, `None` once the walk is over.
    pending: Option<PathBuf>,
    /// Part 1 itself was missing: open the entered file alone.
    no_first_part: bool,
}

impl PartWalk {
    /// Starts the walk for `path`. Only a RAR name walks at all; part 1 is
    /// probed first when `path` names a later part, else the walk starts at part 2.
    pub(crate) fn new(path: &Path, format: ArchiveFormat) -> Self {
        let naming = (format == ArchiveFormat::Rar)
            .then(|| RarSetNaming::from_path(path))
            .flatten();
        let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
        let first = naming.as_ref().and_then(|n| n.part_name(0)).map(|name| dir.join(name));
        let mut walk = Self {
            naming,
            dir,
            parts: Vec::new(),
            pending: None,
            no_first_part: false,
        };
        match (&walk.naming, first) {
            (Some(naming), Some(first)) if naming.entered_index() != 0 => walk.pending = Some(first),
            (Some(_), Some(first)) => {
                walk.parts.push(first);
                walk.pending = walk.part_path(1);
            }
            _ => {}
        }
        walk
    }

    fn part_path(&self, index: usize) -> Option<PathBuf> {
        let name = self.naming.as_ref()?.part_name(index)?;
        Some(self.dir.join(name))
    }

    /// The path to check next, or `None` when the walk is over.
    pub(crate) fn probe(&self) -> Option<&Path> {
        self.pending.as_deref()
    }

    /// Reports whether the probed path exists as a regular file.
    pub(crate) fn answer(&mut self, is_file: bool) {
        let Some(probed) = self.pending.take() else { return };
        if !is_file {
            self.no_first_part = self.parts.is_empty();
            return;
        }
        self.parts.push(probed);
        self.pending = self.part_path(self.parts.len());
    }

    /// What to open: the set's parts, or the entered file alone.
    pub(crate) fn finish(self) -> SetPlan {
        let plain_single =
            self.parts.len() == 1 && self.naming.as_ref().is_some_and(RarSetNaming::lone_first_part_is_plain);
        if self.no_first_part || self.parts.is_empty() || plain_single {
            SetPlan::Single
        } else {
            SetPlan::Set(self.parts)
        }
    }
}

/// Plans the parts of `path`'s set with a blocking `is_file` probe.
///
/// A probe that errors counts as "no such part": the probes are speculative (a
/// plain `x.rar` asks for `x.r00`), so a denied or timed-out stat must not stop
/// the entered file from opening alone. The entered file's own errors surface
/// when it is opened.
pub(crate) fn plan_parts(
    path: &Path,
    format: ArchiveFormat,
    mut is_file: impl FnMut(&Path) -> io::Result<bool>,
) -> SetPlan {
    let mut walk = PartWalk::new(path, format);
    while let Some(candidate) = walk.probe() {
        let exists = is_file(candidate).unwrap_or_else(|err| {
            log::debug!(target: "archive", "Couldn't probe a RAR part, treating it as absent: {kind:?}", kind = err.kind());
            false
        });
        walk.answer(exists);
    }
    walk.finish()
}

/// Opens a LOCAL archive's byte source: a [`LocalFileSource`] over `path`, or,
/// for a RAR set, a [`VolumeSetSource`] over its parts. Blocking (stats and
/// opens files): call from `spawn_blocking`.
pub(crate) fn open_local_source(path: &Path, format: ArchiveFormat) -> io::Result<Arc<dyn ArchiveByteSource>> {
    let plan = plan_parts(path, format, |candidate| {
        std::fs::metadata(candidate).map(|meta| meta.is_file())
    });
    let paths = match plan {
        SetPlan::Single => return Ok(Arc::new(LocalFileSource::open(path)?)),
        SetPlan::Set(paths) => paths,
    };
    let mut sources = paths
        .iter()
        .map(|part| LocalFileSource::open(part).map(|s| Arc::new(s) as Arc<dyn ArchiveByteSource>))
        .collect::<io::Result<Vec<_>>>()?
        .into_iter();
    let Some(first) = sources.next() else {
        return Ok(Arc::new(LocalFileSource::open(path)?));
    };
    Ok(Arc::new(VolumeSetSource::new(first, sources.collect())))
}

#[cfg(test)]
#[path = "volume_set_test.rs"]
mod tests;
