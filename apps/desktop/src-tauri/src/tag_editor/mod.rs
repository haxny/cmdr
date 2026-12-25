//! The Tags window: a tag session per Multi-Rename session, edited in memory.
//! See `CLAUDE.md`.

#![allow(
    clippy::disallowed_methods,
    reason = "the Tags window edits local audio files and its own scratch folders on disk by design; paths there are native OS paths"
)]
pub(crate) mod activity;
pub(crate) mod apply;
pub(crate) mod at_quit;
pub(crate) mod cover;
pub(crate) mod cover_choices;
pub(crate) mod cover_image;
pub(crate) mod cover_likeness;
pub(crate) mod drafts;
pub(crate) mod error;
pub(crate) mod field_values;
pub(crate) mod file_changes;
pub(crate) mod follow;
pub(crate) mod history;
pub(crate) mod last_apply;
pub(crate) mod menu_route;
pub(crate) mod playback;
pub(crate) mod progress;
mod remote;
mod remote_write;
mod removals;
pub(crate) mod repair;
pub(crate) mod replace_presets;
pub(crate) mod session;
pub(crate) mod session_layout;
pub(crate) mod side_files;
pub(crate) mod sort;
pub(crate) mod text_tools;
pub(crate) mod undo;
pub(crate) mod view;
pub(crate) mod window;

#[cfg(test)]
mod apply_bad_date_test;
#[cfg(test)]
mod apply_test;
#[cfg(test)]
mod at_quit_test;
#[cfg(test)]
mod big_book_test;
#[cfg(test)]
mod cover_choices_test;
#[cfg(test)]
mod cover_near_test;
#[cfg(test)]
mod cover_test;
#[cfg(test)]
mod drafts_test;
#[cfg(test)]
mod field_values_test;
#[cfg(test)]
mod history_test;
#[cfg(test)]
mod kind_test;
#[cfg(test)]
mod last_apply_test;
#[cfg(test)]
mod playback_test;
#[cfg(test)]
mod remote_test;
#[cfg(test)]
mod repair_test;
#[cfg(test)]
mod replace_presets_test;
#[cfg(test)]
mod session_disc_test;
#[cfg(test)]
mod session_test;
#[cfg(test)]
mod side_files_book_test;
#[cfg(test)]
mod side_files_test;
#[cfg(test)]
mod sort_test;
#[cfg(test)]
mod text_chapter_test;
#[cfg(test)]
mod text_mojibake_test;
#[cfg(test)]
mod text_tools_test;
#[cfg(test)]
mod view_test;
#[cfg(test)]
mod window_test;
