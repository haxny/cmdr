//! What the Tags window did, in the log: one `info` line per user action (counts and durations),
//! `debug` for the detail, `warn` for every refusal and every file not written. A path, an error
//! message (a `TagError::Write` message can quote a tag value), and a file's name only go in
//! marked with `LogPrivate`, so an error report hashes them; never bare.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Instant;

use cmdr_fs::log_private::LogPrivate;
use cmdr_tags::{RestoreReport, TagError, format_of};

use super::apply::{FailedRow, TagApplyReport};
use super::session::{FileChangeView, TagEditorError};
use super::view::TagEditorView;

const LOG_TARGET: &str = "tag_editor";

/// After `open`: how many tracks, how many could be read, and how long it took.
pub(crate) fn opened(result: &Result<TagEditorView, TagEditorError>, started: Instant) {
    let ms = started.elapsed().as_millis();
    match result {
        Ok(view) => {
            let readable = view.tracks.iter().filter(|track| track.read_error.is_none()).count();
            log::info!(target: LOG_TARGET, "open: {} tracks, {readable} readable, in {ms} ms", view.tracks.len());
        }
        Err(error) => refused("open", error, ms),
    }
}

/// After an edit, a tool or a text tool (`action`): how many tracks the view holds, how many
/// differ from the disk, and how long it took.
pub(crate) fn edited(action: &str, result: &Result<TagEditorView, TagEditorError>, started: Instant) {
    let ms = started.elapsed().as_millis();
    match result {
        Ok(view) => {
            let changed = view.tracks.iter().filter(|track| track.changed).count();
            log::info!(
                target: LOG_TARGET,
                "{action}: {} files, {changed} changed, in {ms} ms",
                view.tracks.len()
            );
        }
        Err(error) => refused(action, error, ms),
    }
}

/// After the change list a write starts from.
pub(crate) fn listed(result: &Result<Vec<FileChangeView>, TagEditorError>, started: Instant) {
    let ms = started.elapsed().as_millis();
    match result {
        Ok(changes) => log::info!(target: LOG_TARGET, "changes: {} files, in {ms} ms", changes.len()),
        Err(error) => refused("changes", error, ms),
    }
}

/// After a write: what it did per outcome, and why files weren't written, by kind.
pub(crate) fn applied(result: &Result<TagApplyReport, TagEditorError>, started: Instant) {
    let ms = started.elapsed().as_millis();
    let report = match result {
        Ok(report) => report,
        Err(error) => return refused("apply", error, ms),
    };
    log::info!(
        target: LOG_TARGET,
        "apply: {} written, {} failed, {} would drop, {} would remove a field, {} changed on disk, in {ms} ms",
        report.written.len(),
        report.failed.len(),
        report.would_drop.len(),
        report.would_remove.len(),
        report.changed_on_disk.len()
    );
    if !report.failed.is_empty() {
        let by_kind = counts(report.failed.iter().map(|row| tag_error_kind(&row.error)));
        log::debug!(target: LOG_TARGET, "apply: not written, by kind: {by_kind:?}");
        log_failures(&report.failed);
    }
    if report.undo_unavailable {
        log::info!(target: LOG_TARGET, "apply: this write can't be undone");
    }
}

/// After an undo.
pub(crate) fn undone(result: &Result<RestoreReport, TagEditorError>, started: Instant) {
    let ms = started.elapsed().as_millis();
    match result {
        Ok(report) => log::info!(
            target: LOG_TARGET,
            "undo: {} restored, {} missing, {} changed since, {} failed, in {ms} ms",
            report.restored.len(),
            report.missing.len(),
            report.changed.len(),
            report.failed.len()
        ),
        Err(error) => refused("undo", error, ms),
    }
}

fn refused(action: &str, error: &TagEditorError, ms: u128) {
    log_refused(action, error, &format!(", in {ms} ms"));
}

/// A call that answered with an error and logs nothing else (the IPC commands without an activity line):
/// one `warn` with what it was and why.
pub(crate) fn refused_call(action: &str, error: &TagEditorError) {
    log_refused(action, error, "");
}

/// One `warn`: the action, the error's kind, its typed detail marked as private when it has one, then `tail`.
fn log_refused(action: &str, error: &TagEditorError, tail: &str) {
    let kind = error_kind(error);
    match detail_of(error) {
        Some(detail) => log::warn!(
            target: LOG_TARGET,
            "{action}: refused ({kind}): {:?}{tail}",
            LogPrivate::name(&detail)
        ),
        None => log::warn!(target: LOG_TARGET, "{action}: refused ({kind}){tail}"),
    }
}

/// The typed detail an error carries (it can quote a tag value or a path, so a log site must mark it); `None` when it has none.
fn detail_of(error: &TagEditorError) -> Option<String> {
    match error {
        TagEditorError::Undo { error } => Some(error.to_string()),
        TagEditorError::BadPattern { error } => Some(format!("{error:?}")),
        TagEditorError::BadMask { error } => Some(format!("{error:?}")),
        _ => None,
    }
}

/// How many files of one reason get their own line; the rest are counted.
const FILES_LOGGED_PER_REASON: usize = 3;

/// Every file not written, at `warn`: its path, the error's kind and full message, the format, and the size.
/// Files failing for the same reason (kind and message) log the first few in full, then one
/// `[+N identical suppressed]` line, so a folder of 300 tracks doesn't write 300 lines.
fn log_failures(failed: &[FailedRow]) {
    let mut seen: BTreeMap<(&'static str, String), usize> = BTreeMap::new();
    for row in failed {
        let reason = (tag_error_kind(&row.error), row.error.to_string());
        let count = seen.entry(reason.clone()).or_default();
        *count += 1;
        if *count > FILES_LOGGED_PER_REASON {
            continue;
        }
        // allowed-native-text: a failed row's path is the native path the writer opened, never app text
        let path = Path::new(&row.path);
        let format = path
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(format_of)
            .map_or_else(|| "unknown".to_owned(), |format| format!("{format:?}"));
        let size = std::fs::metadata(path).map_or_else(|e| format!("unknown ({})", e.kind()), |m| m.len().to_string());
        log::warn!(
            target: LOG_TARGET,
            "apply: not written: path={:?} kind={} format={format} size={size} message={:?}",
            LogPrivate::file_path(path),
            reason.0,
            LogPrivate::name(&reason.1)
        );
    }
    for ((kind, message), count) in &seen {
        if *count > FILES_LOGGED_PER_REASON {
            log::warn!(
                target: LOG_TARGET,
                "apply: not written: kind={kind} message={:?} [+{} identical suppressed]",
                LogPrivate::name(message),
                count - FILES_LOGGED_PER_REASON
            );
        }
    }
}

/// After repairing damaged cover markers.
pub(crate) fn repaired(result: &Result<super::repair::RepairReport, TagEditorError>, started: Instant) {
    let ms = started.elapsed().as_millis();
    match result {
        Ok(report) => {
            log::info!(
                target: LOG_TARGET,
                "repair cover marker: {} repaired, {} failed, in {ms} ms",
                report.repaired.len(),
                report.failed.len()
            );
            log_failures(&report.failed);
        }
        Err(error) => refused("repair cover marker", error, ms),
    }
}

fn counts<'a>(kinds: impl Iterator<Item = &'a str>) -> BTreeMap<&'a str, usize> {
    kinds.fold(BTreeMap::new(), |mut counted, kind| {
        *counted.entry(kind).or_default() += 1;
        counted
    })
}

/// The error's kind, never its data (which can hold a path or a tag value).
fn error_kind(error: &TagEditorError) -> &'static str {
    match error {
        TagEditorError::NoSession => "noSession",
        TagEditorError::NotOpen => "notOpen",
        TagEditorError::ReadOnly => "readOnly",
        TagEditorError::UnknownTrack => "unknownTrack",
        TagEditorError::Undo { .. } => "undo",
        TagEditorError::NoAppDataDir => "noAppDataDir",
        TagEditorError::BadCoverName => "badCoverName",
        TagEditorError::CoverTooLarge => "coverTooLarge",
        TagEditorError::CoverUnreadable => "coverUnreadable",
        TagEditorError::CoverNotAnImage => "coverNotAnImage",
        TagEditorError::PastedNotAnImage => "pastedNotAnImage",
        TagEditorError::CoverTimedOut => "coverTimedOut",
        TagEditorError::CoverBusy => "coverBusy",
        TagEditorError::PasteTimedOut => "pasteTimedOut",
        TagEditorError::CoverNotAFile => "coverNotAFile",
        TagEditorError::UnknownCover => "unknownCover",
        TagEditorError::ReadTimedOut => "readTimedOut",
        TagEditorError::TaskFailed => "taskFailed",
        TagEditorError::BadPattern { .. } => "badPattern",
        TagEditorError::BadRegex => "badRegex",
        TagEditorError::BadMask { .. } => "badMask",
        TagEditorError::PlayerUnavailable => "playerUnavailable",
    }
}

fn tag_error_kind(error: &TagError) -> &'static str {
    match error {
        TagError::NotSupported => "notSupported",
        TagError::Io(..) => "io",
        TagError::Parse(_) => "parse",
        TagError::Write(_) => "write",
        TagError::BadDate(_) => "badDate",
        TagError::WouldDrop(_) => "wouldDrop",
        TagError::UnwritableExtra(_) => "unwritableExtra",
        TagError::DamagedCoverMarker { .. } => "damagedCoverMarker",
        TagError::UnsupportedCoverType { .. } => "unsupportedCoverType",
    }
}
