//! What each file of a scope holds in ONE field, read-only. The Album pane's «multiple values» row knows only the
//! distinct value sets of the files (`SharedRow::choices`), not which file holds which; copying such a row file by
//! file (one line per file, as Mp3tag does) asks here. Changes nothing, so a read-only session answers too.

use cmdr_tags::TagField;
use serde::Serialize;

use super::error::TagEditorError;
use super::session::scoped_tags;

/// One readable file's values of the asked field: `values` is empty when the file has none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
pub struct PathValues {
    pub path: String,
    pub values: Vec<String>,
}

/// The values of `field` in each readable track at `scope` (every readable track for `None`), in session order.
/// An unknown path in the scope is `UnknownTrack`.
pub fn field_values(
    session_id: &str,
    field: TagField,
    scope: Option<Vec<String>>,
) -> Result<Vec<PathValues>, TagEditorError> {
    let (paths, tags) = scoped_tags(session_id, scope.as_deref())?;
    Ok(paths
        .iter()
        .zip(&tags)
        .map(|(path, tags)| PathValues {
            path: path.to_string_lossy().into_owned(),
            values: tags.fields.get(&field).cloned().unwrap_or_default(),
        })
        .collect())
}
