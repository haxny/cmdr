//! Open rules (fork), macOS: "Open with → Always open .{ext} files with". The rule is the app a
//! person pinned to a file type (`behavior.fileAssociations`, owned by the frontend); this holds
//! what the right-click knows of it ([`OpenRulePin`]) and what a click in the "Always" submenu does.
//! The submenu itself is drawn by `platform/macos.rs`.
//!
//! An app pick tells the main window to store the rule (`FileAssociationPicked`) and opens the rows
//! in that app now, like Finder's "Always Open With". "Use the macOS default" only drops the rule.

use std::path::PathBuf;

use tauri::{AppHandle, Runtime};

use crate::file_system::open_with::extension_cache_key;

/// Menu item ID prefix for "Open with → Always open .{ext} files with → {app}". Followed by
/// the app's bundle ID, resolved through the same `MenuState.context.open_with_apps` map.
/// ❗ Not a `open-with:` ID, so the launch route never takes it for a plain "Open with".
pub const OPEN_WITH_ALWAYS_ID_PREFIX: &str = "open-with-always:";

/// Menu item ID for "Always open .{ext} files with → Use the macOS default": drops the rule.
pub const OPEN_WITH_ALWAYS_SYSTEM_ID: &str = "open-with-always-system";

/// The open rule that bears on one right-click: the extension every selected file shares (the
/// last one, as LaunchServices types a file), and the app choice stored for it, if any. Both
/// `None` for a mixed selection, which gets no "Always" submenu and no pinned mark.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OpenRulePin {
    pub extension: Option<String>,
    /// The stored choice, an absolute `.app` path or a bundle ID.
    pub rule_app: Option<String>,
}

impl OpenRulePin {
    /// The pin for a right-click on `paths`, given the choice the frontend found for the
    /// right-clicked file's extension. The choice is dropped when the rows don't share it.
    pub fn for_paths(paths: &[PathBuf], rule_app: Option<String>) -> Self {
        match shared_extension(paths) {
            Some(extension) => Self {
                extension: Some(extension),
                rule_app: rule_app.filter(|choice| !choice.is_empty()),
            },
            None => Self::default(),
        }
    }
}

/// The one extension every path in `paths` carries (lowercased, last extension only), or
/// `None` when they differ, one has none, or there are no paths.
pub fn shared_extension(paths: &[PathBuf]) -> Option<String> {
    let (first, rest) = paths.split_first()?;
    let extension = extension_cache_key(first).filter(|extension| !extension.is_empty())?;
    rest.iter()
        .all(|path| extension_cache_key(path).as_deref() == Some(extension.as_str()))
        .then_some(extension)
}

/// Handles a click in "Always open .{ext} files with", and answers whether `id` was one.
///
/// An app pick tells the main window to store the rule (`FileAssociationPicked`, with the
/// app's `.app` path so Settings can name it) and opens the rows in that app now, through the
/// shared launch (`open_with::launch_with`). "Use the macOS default" only drops the rule.
pub(crate) fn handle_always_click<R: Runtime>(app: &AppHandle<R>, id: &str) -> bool {
    use crate::ignore_poison::IgnorePoison as _;
    use crate::window_events::FileAssociationPicked;
    use tauri::Manager as _;
    use tauri_specta::Event as _;

    let picked_bundle = id.strip_prefix(OPEN_WITH_ALWAYS_ID_PREFIX);
    if picked_bundle.is_none() && id != OPEN_WITH_ALWAYS_SYSTEM_ID {
        return false;
    }
    let menu_state = app.state::<crate::menu::MenuState<R>>();
    let ctx = menu_state.context.lock_ignore_poison();
    let extension = ctx.open_rule_extension.clone();
    let app_path = picked_bundle.and_then(|bundle_id| ctx.open_with_apps.get(bundle_id).cloned());
    let rows = ctx.paths.clone();
    let listing_id = ctx.listing_id.clone();
    drop(ctx);

    let Some(extension) = extension else {
        log::warn!(target: "menu", "Always open with: no file type for this menu, ignoring {id}");
        return true;
    };
    if picked_bundle.is_some() && app_path.is_none() {
        log::warn!(target: "menu", "Always open with: no app known for {id}, ignoring");
        return true;
    }
    let picked = FileAssociationPicked {
        extension,
        app_choice: app_path.as_ref().map(|path| path.to_string_lossy().into_owned()),
    };
    if let Err(e) = picked.emit_to(app, "main") {
        log::warn!(target: "menu", "Always open with: couldn't tell the main window to store the rule: {e}");
    }
    if let Some(app_path) = app_path
        && !rows.is_empty()
    {
        super::launch_with(app, &rows, super::OpenWithTarget::app(app_path), &listing_id);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(names: &[&str]) -> Vec<PathBuf> {
        names
            .iter()
            .map(|name| PathBuf::from(format!("/docs/{name}")))
            .collect()
    }

    #[test]
    fn always_submenu_shown_only_when_all_selected_files_share_one_extension() {
        assert_eq!(shared_extension(&paths(&["a.pdf", "B.PDF"])).as_deref(), Some("pdf"));
        // The last extension only, the one LaunchServices types the file by.
        assert_eq!(shared_extension(&paths(&["a.tar.gz", "b.gz"])).as_deref(), Some("gz"));
        assert_eq!(shared_extension(&paths(&["a.pdf", "b.txt"])), None);
        assert_eq!(shared_extension(&paths(&["a.pdf", "Makefile"])), None);
        assert_eq!(shared_extension(&paths(&["Makefile"])), None);
        assert_eq!(shared_extension(&paths(&[".zshrc"])), None);
        assert_eq!(shared_extension(&[]), None);
    }

    /// A rule for a mixed selection would pin an app for a type the menu can't name.
    #[test]
    fn a_rule_counts_only_for_a_selection_of_one_type() {
        let pin = OpenRulePin::for_paths(&paths(&["a.pdf", "b.pdf"]), Some("com.skim".to_string()));
        assert_eq!(pin.extension.as_deref(), Some("pdf"));
        assert_eq!(pin.rule_app.as_deref(), Some("com.skim"));
        let mixed = OpenRulePin::for_paths(&paths(&["a.pdf", "b.txt"]), Some("com.skim".to_string()));
        assert_eq!(mixed, OpenRulePin::default());
    }
}
