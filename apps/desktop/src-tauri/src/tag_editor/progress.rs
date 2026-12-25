//! What a tag read or write is doing right now, for the Tags window's status line: which file of how many, and on a
//! write, how many bytes of the run are through.
//!
//! The command layer sets where reports go ([`set_sink`]); without one they're dropped. Byte reports are throttled,
//! a new file and the end always go out.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::ignore_poison::IgnorePoison;

/// The shortest gap between two byte reports.
const THROTTLE: Duration = Duration::from_millis(200);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum TagPhase {
    Reading,
    Writing,
}

/// One report. `bytes_total` is 0 where bytes aren't counted (a read fetches only the tags), so the file count is
/// the measure.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type, tauri_specta::Event)]
#[serde(rename_all = "camelCase")]
pub struct TagProgress {
    pub session_id: String,
    pub phase: TagPhase,
    /// Files finished.
    pub done: u32,
    pub total: u32,
    /// The file being worked on; empty once finished.
    pub file_name: String,
    pub bytes_done: u64,
    pub bytes_total: u64,
    /// Files that didn't work out so far.
    pub failed: u32,
    pub finished: bool,
}

type Sink = Arc<dyn Fn(TagProgress) + Send + Sync>;

static SINK: Mutex<Option<Sink>> = Mutex::new(None);

pub(crate) fn set_sink(sink: impl Fn(TagProgress) + Send + Sync + 'static) {
    *SINK.lock_ignore_poison() = Some(Arc::new(sink));
}

/// Counts one run and reports it.
pub(crate) struct Tracker {
    session_id: String,
    phase: TagPhase,
    total: u32,
    bytes_total: u64,
    done: AtomicU32,
    failed: AtomicU32,
    bytes_done: AtomicU64,
    file_name: Mutex<String>,
    reported: Mutex<Option<Instant>>,
}

impl Tracker {
    pub(crate) fn new(session_id: &str, phase: TagPhase, total: usize, bytes_total: u64) -> Arc<Self> {
        Arc::new(Self {
            session_id: session_id.to_string(),
            phase,
            total: u32::try_from(total).unwrap_or(u32::MAX),
            bytes_total,
            done: AtomicU32::new(0),
            failed: AtomicU32::new(0),
            bytes_done: AtomicU64::new(0),
            file_name: Mutex::new(String::new()),
            reported: Mutex::new(None),
        })
    }

    pub(crate) fn start_file(&self, name: String) {
        *self.file_name.lock_ignore_poison() = name;
        self.report(false, true);
    }

    pub(crate) fn add_bytes(&self, bytes: u64) {
        self.bytes_done.fetch_add(bytes, Ordering::Relaxed);
        self.report(false, false);
    }

    /// A file is over; `bytes_so_far` is where the run's byte count stands then, however far the file got.
    pub(crate) fn end_file(&self, worked: bool, bytes_so_far: u64) {
        self.done.fetch_add(1, Ordering::Relaxed);
        if !worked {
            self.failed.fetch_add(1, Ordering::Relaxed);
        }
        self.bytes_done.store(bytes_so_far, Ordering::Relaxed);
    }

    pub(crate) fn finish(&self) {
        self.file_name.lock_ignore_poison().clear();
        self.report(true, true);
    }

    pub(crate) fn snapshot(&self, finished: bool) -> TagProgress {
        TagProgress {
            session_id: self.session_id.clone(),
            phase: self.phase,
            done: self.done.load(Ordering::Relaxed),
            total: self.total,
            file_name: self.file_name.lock_ignore_poison().clone(),
            bytes_done: self.bytes_done.load(Ordering::Relaxed).min(self.bytes_total),
            bytes_total: self.bytes_total,
            failed: self.failed.load(Ordering::Relaxed),
            finished,
        }
    }

    fn report(&self, finished: bool, always: bool) {
        {
            let mut reported = self.reported.lock_ignore_poison();
            if !always && reported.is_some_and(|at| at.elapsed() < THROTTLE) {
                return;
            }
            *reported = Some(Instant::now());
        }
        let sink = SINK.lock_ignore_poison().clone();
        if let Some(sink) = sink {
            sink(self.snapshot(finished));
        }
    }
}
