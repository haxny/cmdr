//! The Tags window's side of a session: a host window HOLDS a session so eviction passes it by,
//! finds the window that already shows the same files (its twin), reads the files in their current
//! order, puts them in another, and reopens a sheet's session as the sheet's files without its
//! folders. The sheet itself never calls any of this.

use std::collections::HashMap;
use std::sync::Arc;

use cmdr_fs::app_path::AppPathBuf;
use cmdr_fs::ignore_poison::IgnorePoison;
use cmdr_fs::rt;
use cmdr_listing::ListingId;

use super::{MultiRename, MultiRenameOpened, Session};
use crate::error::MultiRenameError;

impl MultiRename {
    /// A host window owns the session: eviction passes it by until [`release`](Self::release).
    pub fn hold(&self, session_id: &str) -> Result<(), MultiRenameError> {
        self.with_session(session_id, |s| s.held = true)
    }

    /// The host window let go: the session is an ordinary one again.
    pub fn release(&self, session_id: &str) {
        if let Some(session) = self.inner.sessions.lock_ignore_poison().get_mut(session_id) {
            session.held = false;
        }
    }

    /// Whether a host window holds the session.
    pub fn is_held(&self, session_id: &str) -> bool {
        self.inner
            .sessions
            .lock_ignore_poison()
            .get(session_id)
            .is_some_and(|s| s.held)
    }

    /// Another HELD session over the same files in the same folder, if any, whatever their order.
    pub fn held_twin(&self, session_id: &str) -> Option<String> {
        twin_among(&self.inner.sessions.lock_ignore_poison(), session_id)
    }

    /// [`hold`](Self::hold), and the held twin it found, as ONE step under the lock. Two windows
    /// over the same files that hold at the same moment can't each find the other: whichever holds
    /// second is the one told a twin already shows them.
    pub fn hold_with_twin(&self, session_id: &str) -> Result<Option<String>, MultiRenameError> {
        let mut sessions = self.inner.sessions.lock_ignore_poison();
        let twin = twin_among(&sessions, session_id);
        let session = sessions.get_mut(session_id).ok_or(MultiRenameError::SessionClosed)?;
        session.last_used = rt::now();
        session.held = true;
        Ok(twin)
    }

    /// Where a session's files are: the volume, the folder, and the files in the CURRENT rename
    /// order. The tag editor keys its edits by path and walks this order for its view.
    pub fn files_of(&self, session_id: &str) -> Result<SessionFiles, MultiRenameError> {
        self.with_session(session_id, |s| SessionFiles {
            volume_id: s.volume_id.clone(),
            dir: s.folder.clone(),
            names: Arc::clone(&s.names),
        })
    }

    /// Puts the session's files in `names`' order. `names` must be exactly the session's files.
    pub fn set_order(&self, session_id: &str, names: Vec<String>) -> Result<(), MultiRenameError> {
        self.with_session(session_id, |s| {
            let mut wanted: Vec<&String> = names.iter().collect();
            let mut current: Vec<&String> = s.names.iter().collect();
            wanted.sort_unstable();
            current.sort_unstable();
            if wanted != current {
                return Err(MultiRenameError::NotAPermutation);
            }
            s.names = names.into();
            s.latest = None;
            Ok(())
        })?
    }

    /// A new session over the same files minus the folders (a Tags window opened over a book
    /// folder's rows reopens as the sheet's tracks), its media cache empty.
    pub fn reopen_files_only(&self, session_id: &str) -> Result<MultiRenameOpened, MultiRenameError> {
        let (listing_id, volume_id, dir, names) = self.with_session(session_id, |s| {
            (
                s.listing_id.clone(),
                s.volume_id.clone(),
                s.folder.clone(),
                Arc::clone(&s.names),
            )
        })?;
        // A listing that's gone can't say which rows are folders: refuse, never keep them.
        let folders: std::collections::HashSet<String> = self
            .inner
            .listings
            .entries(&ListingId::new(&listing_id))
            .map(|entries| {
                entries
                    .into_iter()
                    .filter(|e| e.is_directory)
                    .map(|e| e.name.wire().into_owned())
                    .collect()
            })
            .map_err(|_| MultiRenameError::Gone {
                listing_id: listing_id.clone(),
            })?;
        let names: Arc<[String]> = names.iter().filter(|name| !folders.contains(*name)).cloned().collect();
        Ok(self.insert_new(listing_id, volume_id, dir, names, &[]))
    }
}

/// The held session other than `session_id` over the same files in the same folder, whatever
/// their order.
fn twin_among(sessions: &HashMap<String, Session>, session_id: &str) -> Option<String> {
    let this = sessions.get(session_id)?;
    let sorted = |names: &[String]| {
        let mut names = names.to_vec();
        names.sort_unstable();
        names
    };
    let files = sorted(&this.names);
    sessions
        .iter()
        .find(|(id, other)| {
            id.as_str() != session_id
                && other.held
                && other.volume_id == this.volume_id
                && other.folder == this.folder
                && sorted(&other.names) == files
        })
        .map(|(id, _)| id.clone())
}

/// Where a session's files are ([`MultiRename::files_of`]).
pub struct SessionFiles {
    pub volume_id: String,
    pub dir: AppPathBuf,
    pub names: Arc<[String]>,
}
