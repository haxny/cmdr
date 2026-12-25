//! Unwritten tag edits kept on disk, so a write that fails, a closed window or a crash never loses the typing.
//!
//! What this guarantees:
//! - After every change, each file with unwritten edits has a draft in the app data folder, replaced atomically.
//! - A draft goes away when its file is written, when its edits are undone, or on "Discard". Closing the window
//!   keeps it.
//! - Opening files that have a draft OFFERS it ([`restore`] / [`discard`]); nothing is applied unasked. A new edit
//!   made meanwhile is saved together with the offered one.
//! - A draft finds its file by path, or, after a move or rename of the folder, by name, size, modification time and
//!   the tags the file had.
//! - ❌ No file is read or written under `SESSIONS`' lock. ❌ No path or tag value is logged.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use cmdr_tags::FileTags;
use serde::{Deserialize, Serialize};

use super::follow::rebase;
use super::history::{capture, record};
use super::session::{Entry, Fingerprint, LOG_TARGET, SESSIONS, TagEditorError, TagSession, view_of, with_session};
use super::session_layout::{Layout, layout_of};
use super::view::{TagEditorView, cover_key};
use crate::ignore_poison::IgnorePoison;
use crate::multi_rename::session::files_of;

/// Where drafts live; `None` (before the app set it) keeps nothing.
static DIR: Mutex<Option<PathBuf>> = Mutex::new(None);
/// One draft writer at a time, so an older state never lands over a newer one. Taken before `SESSIONS`, never inside.
static WRITER: Mutex<()> = Mutex::new(());

/// One file's unwritten edits.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Draft {
    volume_id: String,
    path: PathBuf,
    fingerprint: Option<Fingerprint>,
    disk: FileTags,
    edited: FileTags,
}

/// A draft found for a file of this session, not yet answered.
#[derive(Debug, Clone)]
pub(super) struct Offer {
    /// The draft's own file, removed once answered.
    from: PathBuf,
    disk: FileTags,
    edited: FileTags,
}

/// What a session keeps about its drafts.
#[derive(Debug, Default)]
pub(super) struct DraftState {
    /// The edited tags last saved, by track.
    saved: HashMap<PathBuf, FileTags>,
    pub(super) offered: HashMap<PathBuf, Offer>,
}

/// Sets the folder drafts are kept in.
pub(crate) fn set_dir(dir: PathBuf) {
    *DIR.lock_ignore_poison() = Some(dir);
}

fn dir() -> Option<PathBuf> {
    DIR.lock_ignore_poison().clone()
}

fn file_for(dir: &Path, volume_id: &str, path: &Path) -> PathBuf {
    let mut hasher = DefaultHasher::new();
    (volume_id, path).hash(&mut hasher);
    dir.join(format!("{:016x}.json", hasher.finish()))
}

/// Every readable draft, with the file it came from. A draft that doesn't parse stays on disk, unused.
fn load_all(dir: &Path) -> Vec<(PathBuf, Draft)> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let draft = serde_json::from_slice(&std::fs::read(entry.path()).ok()?).ok()?;
            Some((entry.path(), draft))
        })
        .collect()
}

fn store(dir: &Path, to: &Path, draft: &Draft) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    temp.write_all(&serde_json::to_vec(draft)?)?;
    temp.as_file().sync_all()?;
    temp.persist(to)?;
    Ok(())
}

fn remove(file: &Path) {
    if let Err(error) = std::fs::remove_file(file)
        && error.kind() != std::io::ErrorKind::NotFound
    {
        log::warn!(target: LOG_TARGET, "A tag draft couldn't be removed: {:?}", error.kind());
    }
}

/// Brings the drafts on disk in line with the session's unwritten edits.
pub(super) fn sync(session_id: &str) {
    let Some(dir) = dir() else {
        return;
    };
    let Ok(files) = files_of(session_id) else {
        return;
    };
    let volume_id = layout_of(&files).volume_id;
    let _writing = WRITER.lock_ignore_poison();
    let mut save = Vec::new();
    let mut gone = Vec::new();
    {
        let mut sessions = SESSIONS.lock_ignore_poison();
        let Some(session) = sessions.get_mut(session_id) else {
            return;
        };
        let TagSession { by_path, drafts, .. } = session;
        for (path, entry) in by_path.iter() {
            let Some(loaded) = entry.loaded() else {
                continue;
            };
            if !loaded.is_changed() {
                if drafts.saved.remove(path).is_some() && !drafts.offered.contains_key(path) {
                    gone.push(file_for(&dir, &volume_id, path));
                }
                continue;
            }
            if drafts.saved.get(path) == Some(&loaded.edited) {
                continue;
            }
            drafts.saved.insert(path.clone(), loaded.edited.clone());
            // An unanswered offer travels with the new edits, so saving them doesn't overwrite it.
            let edited = match drafts.offered.get(path) {
                Some(offer) => rebase(
                    &loaded.disk,
                    &loaded.edited,
                    &rebase(&offer.disk, &offer.edited, &loaded.disk),
                ),
                None => loaded.edited.clone(),
            };
            save.push(Draft {
                volume_id: volume_id.clone(),
                path: path.clone(),
                fingerprint: loaded.fingerprint.clone(),
                disk: loaded.disk.clone(),
                edited,
            });
        }
    }
    for draft in save {
        if let Err(error) = store(&dir, &file_for(&dir, &draft.volume_id, &draft.path), &draft) {
            log::warn!(target: LOG_TARGET, "A tag draft couldn't be saved: {:?}", error.kind());
        }
    }
    gone.iter().for_each(|file| remove(file));
}

/// Looks for drafts of the files just read into the session.
pub(super) fn offer(session_id: &str, layout: &Layout) {
    let Some(dir) = dir() else {
        return;
    };
    let found = load_all(&dir);
    let mut sessions = SESSIONS.lock_ignore_poison();
    let Some(session) = sessions.get_mut(session_id) else {
        return;
    };
    session.drafts = DraftState::default();
    if !layout.access.editable || found.is_empty() {
        return;
    }
    for (path, entry) in &session.by_path {
        let Some(loaded) = entry.loaded() else {
            continue;
        };
        let exact = found
            .iter()
            .find(|(_, d)| d.volume_id == layout.volume_id && d.path == *path);
        let moved = || {
            found.iter().find(|(_, d)| {
                d.path.file_name() == path.file_name()
                    && d.disk == loaded.disk
                    && matches!((&d.fingerprint, &loaded.fingerprint), (Some(a), Some(b)) if a.same_size_and_time(b))
            })
        };
        let Some((from, draft)) = exact.or_else(moved) else {
            continue;
        };
        if rebase(&draft.disk, &draft.edited, &loaded.disk) == loaded.disk {
            continue;
        }
        session.drafts.offered.insert(
            path.clone(),
            Offer {
                from: from.clone(),
                disk: draft.disk.clone(),
                edited: draft.edited.clone(),
            },
        );
    }
}

/// Applies the offered drafts as one undoable edit. What the file changed since, and the draft didn't, stays.
pub fn restore(session_id: &str) -> Result<TagEditorView, TagEditorError> {
    let (view, used) = with_session(session_id, |layout, session| {
        super::session::require_editable(layout)?;
        let snapshot = capture(session);
        let mut used = Vec::new();
        for (path, offer) in std::mem::take(&mut session.drafts.offered) {
            if let Some(Entry::Loaded(loaded)) = session.by_path.get_mut(&path) {
                let restored = rebase(&offer.disk, &offer.edited, &loaded.disk);
                // Edits made since the offer stay on top.
                loaded.edited = rebase(&loaded.disk, &loaded.edited, &restored);
                loaded.cover_key = loaded.edited.cover.as_ref().map(cover_key);
                session.drafts.saved.remove(&path);
                used.push((path, offer.from));
            }
        }
        record(session, snapshot);
        Ok((view_of(layout, session), used))
    })?;
    sync(session_id);
    if let Some(dir) = dir() {
        let volume_id = files_of(session_id)
            .map(|files| layout_of(&files).volume_id)
            .unwrap_or_default();
        for (path, from) in used {
            if from != file_for(&dir, &volume_id, &path) {
                remove(&from);
            }
        }
    }
    Ok(view)
}

/// Drops the offered drafts.
pub fn discard(session_id: &str) -> Result<TagEditorView, TagEditorError> {
    let (view, files) = with_session(session_id, |layout, session| {
        let files: Vec<PathBuf> = std::mem::take(&mut session.drafts.offered)
            .into_values()
            .map(|offer| offer.from)
            .collect();
        Ok((view_of(layout, session), files))
    })?;
    files.iter().for_each(|file| remove(file));
    Ok(view)
}
