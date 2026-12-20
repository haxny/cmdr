//! Per-file values of one field over a real tag session.

use cmdr_tags::TagField;

use super::field_values::{PathValues, field_values};
use super::session::{TagEdit, TagEditorError, close, edit, open};
use super::session_test::{album, path_of};
use crate::multi_rename::session::close as close_rename;

fn set(dir: &std::path::Path, name: &str, values: &[&str]) -> TagEdit {
    TagEdit::SetOne {
        path: path_of(dir, name),
        field: TagField::Composer,
        values: values.iter().map(ToString::to_string).collect(),
    }
}

#[test]
fn lists_each_scoped_tracks_values_in_session_order() {
    let (dir, _listing, id) = album("tag-field-values");
    open(&id, false).expect("opens");
    edit(
        &id,
        vec![
            set(&dir, "a.mp3", &["A"]),
            set(&dir, "b.mp3", &["B"]),
            set(&dir, "c.mp3", &["A", "B"]),
        ],
    )
    .expect("edits");
    let scope = Some(vec![path_of(&dir, "c.mp3"), path_of(&dir, "a.mp3")]);
    assert_eq!(
        field_values(&id, TagField::Composer, scope),
        Ok(vec![
            PathValues {
                path: path_of(&dir, "a.mp3"),
                values: vec!["A".to_string()]
            },
            PathValues {
                path: path_of(&dir, "c.mp3"),
                values: vec!["A".to_string(), "B".to_string()]
            },
        ])
    );
    close(&id);
    close_rename(&id);
}

#[test]
fn an_unknown_path_is_unknown_track() {
    let (_dir, _listing, id) = album("tag-field-values-unknown");
    open(&id, false).expect("opens");
    assert_eq!(
        field_values(&id, TagField::Composer, Some(vec!["/nope.mp3".to_string()])),
        Err(TagEditorError::UnknownTrack)
    );
    close(&id);
    close_rename(&id);
}

#[test]
fn a_track_without_the_field_lists_no_values() {
    let (dir, _listing, id) = album("tag-field-values-none");
    open(&id, false).expect("opens");
    let rows = field_values(&id, TagField::Composer, None).expect("lists");
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].path, path_of(&dir, "a.mp3"));
    assert!(rows.iter().all(|row| row.values.is_empty()));
    close(&id);
    close_rename(&id);
}
