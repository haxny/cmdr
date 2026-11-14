//! "Open with" submenu builder.
//!
//! Builds a native submenu from a list of candidate apps. Each item uses a stable ID
//! of the form `open-with:<bundle-id>`; `lib.rs::on_menu_event` prefix-matches that
//! and routes the click to `file_system::open_with::open_paths_with`. App URLs are
//! cached in `MenuState.open_with_apps` keyed by bundle ID so we can resolve the
//! click target without encoding paths into menu IDs.
//!
//! Each candidate is a plain item. Its app icon (loaded inside
//! `file_system::open_with::compute_open_with_choices` as it builds the candidate list)
//! lands when the menu starts tracking, through `context_menu_icons.rs`, which finds this
//! submenu by `OPEN_WITH_SUBMENU_ID`.
//!
//! The candidates come from LaunchServices off the main thread (`context_menu_facts.rs`).
//! When they haven't answered by the time the menu goes up, the submenu opens with a
//! disabled "Finding apps…" line in their place ([`build_pending_open_with_submenu`]), and
//! [`fill_open_with_submenu`] swaps the real list in while the menu is open.
//!
//! The OS default for the right-clicked file reads "{app} (default)". [`candidate_label`] splits
//! a marked label into parts, and `context_menu_icons.rs` draws the words around the app's name
//! in `secondaryLabelColor` on the live item, matching Finder's "Open with" submenu. The Tauri
//! item itself carries the plain text.
//!
//! When every selected file shares one extension, an "Always open .{ext} files with" submenu
//! sits below the candidates, holding the same apps ([`OPEN_WITH_ALWAYS_ID_PREFIX`]) and, when a
//! rule exists, "Use the macOS default" ([`OPEN_WITH_ALWAYS_SYSTEM_ID`]). A click emits
//! `FileAssociationPicked` for the frontend to store in `behavior.fileAssociations`. The app
//! pinned for that extension ([`OpenRulePin`]) leads the candidate list and reads "{app} (always)".

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use tauri::{
    AppHandle, Runtime,
    menu::{CheckMenuItem, MenuItem, PredefinedMenuItem, Submenu},
};

use super::context_menu_slots::Placeheld;
use crate::file_system::open_with::{AppCandidate, extension_cache_key};
use crate::intl::{menu_t, menu_t_with};
#[cfg(target_os = "macos")]
use cmdr_fs::log_error::LogError;
use cmdr_fs::log_private::LogPrivate;

/// Menu item ID prefix for "Open with" candidate apps. Followed by the app's bundle ID.
pub const OPEN_WITH_ID_PREFIX: &str = "open-with:";

/// The "Open with" submenu's own ID, which `context_menu_icons.rs` finds it by to put the
/// app icons on its items. Outside the `open-with:` family, which `handle_menu_event`
/// prefix-routes as launch targets.
pub const OPEN_WITH_SUBMENU_ID: &str = "open-with-submenu";

/// Menu item ID for "Open with → Other…" (NSOpenPanel picker).
pub const OPEN_WITH_OTHER_ID: &str = "open-with-other";

/// Menu item ID prefix for "Open with → Always open .{ext} files with → {app}". Followed by
/// the app's bundle ID, resolved through the same `MenuState.context.open_with_apps` map.
/// ❗ Not a `open-with:` ID, so the launch route never takes it for a plain "Open with".
pub const OPEN_WITH_ALWAYS_ID_PREFIX: &str = "open-with-always:";

/// Menu item ID for "Always open .{ext} files with → Use the macOS default": drops the rule.
pub const OPEN_WITH_ALWAYS_SYSTEM_ID: &str = "open-with-always-system";

/// The "Always open .{ext} files with" submenu's own ID.
const OPEN_WITH_ALWAYS_SUBMENU_ID: &str = "open-with-always-submenu";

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

/// How a candidate's row in "Open with" is marked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CandidateMark {
    Plain,
    /// The OS default for the right-clicked file: "{app} (default)".
    Default,
    /// The app an open rule pins for this file type: "{app} (always)".
    Pinned,
}

/// Whether `candidate` is the app `rule_app` names, by `.app` path or by bundle ID (a rule
/// may hold either).
fn is_rule_app(candidate: &AppCandidate, rule_app: &str) -> bool {
    candidate.bundle_id == rule_app || candidate.app_path == Path::new(rule_app)
}

/// The candidates in menu order, each with its mark: the pinned app first, then the rest in
/// LaunchServices' order, its first (the OS default) marked unless it is the pinned one.
pub(super) fn candidate_rows<'a>(
    candidates: &'a [AppCandidate],
    rule_app: Option<&str>,
) -> Vec<(&'a AppCandidate, CandidateMark)> {
    let pinned = rule_app.and_then(|rule| candidates.iter().position(|candidate| is_rule_app(candidate, rule)));
    let mark = |index: usize| match (Some(index) == pinned, index == 0) {
        (true, _) => CandidateMark::Pinned,
        (false, true) => CandidateMark::Default,
        (false, false) => CandidateMark::Plain,
    };
    let first = pinned.map(|index| (&candidates[index], CandidateMark::Pinned));
    let rest = candidates
        .iter()
        .enumerate()
        .filter(|(index, _)| Some(*index) != pinned)
        .map(|(index, candidate)| (candidate, mark(index)));
    first.into_iter().chain(rest).collect()
}

/// A row's label in parts for `mark`, in the active language.
pub(super) fn candidate_label(mark: CandidateMark, app: &str) -> Vec<LabelPart> {
    label_parts_for(
        mark,
        &menu_t("menu.context.openWithDefault"),
        &menu_t("menu.context.openWithPinned"),
        app,
    )
}

/// [`candidate_label`] with its two templates given, so the choice is testable without the
/// process-wide locale.
fn label_parts_for(mark: CandidateMark, default_template: &str, pinned_template: &str, app: &str) -> Vec<LabelPart> {
    match mark {
        CandidateMark::Plain => vec![LabelPart {
            text: app.to_string(),
            dim: false,
        }],
        CandidateMark::Default => default_label_parts(default_template, app),
        CandidateMark::Pinned => default_label_parts(pinned_template, app),
    }
}

/// Builds the "Open with" submenu and returns it alongside a `bundle_id → app_path`
/// map that the caller stores in `MenuState` so click events can resolve the launch
/// target.
pub fn build_open_with_submenu<R: Runtime>(
    app: &AppHandle<R>,
    candidates: &[AppCandidate],
    pin: &OpenRulePin,
) -> tauri::Result<(Submenu<R>, HashMap<String, PathBuf>)> {
    let submenu = Submenu::with_id(app, OPEN_WITH_SUBMENU_ID, menu_t("menu.context.openWith"), true)?;
    // An empty intersection (a mixed selection, or no apps registered) still gets "Other…",
    // like Finder, so the user can pick an app by hand.
    let (items, bundle_to_path) = candidate_items(app, candidates, pin)?;
    for item in &items {
        submenu.append(item)?;
    }
    if !items.is_empty() {
        if let Some(always) = always_submenu(app, candidates, pin)? {
            submenu.append(&PredefinedMenuItem::separator(app)?)?;
            submenu.append(&always)?;
        }
        submenu.append(&PredefinedMenuItem::separator(app)?)?;
    }
    submenu.append(&other_item(app)?)?;
    Ok((submenu, bundle_to_path))
}

/// The "Open with" submenu for a menu that went up before LaunchServices answered: a
/// disabled "Finding apps…" line, a separator, and "Other…", which works without the list.
pub fn build_pending_open_with_submenu<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Placeheld<R>> {
    let submenu = Submenu::with_id(app, OPEN_WITH_SUBMENU_ID, menu_t("menu.context.openWith"), true)?;
    let placeholder = MenuItem::new(app, menu_t("menu.context.openWithLoading"), false, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;
    submenu.append(&placeholder)?;
    submenu.append(&separator)?;
    submenu.append(&other_item(app)?)?;
    Ok(Placeheld {
        submenu,
        placeholder,
        separator,
    })
}

/// Swaps the late candidate list into a pending submenu, which may be open on screen, leaving
/// the shape [`build_open_with_submenu`] would have built. Answers the `bundle_id → app_path`
/// map for `MenuState`.
///
/// ❗ Runs while the menu tracks, so it touches only the submenu and its items, never the
/// context menu itself: muda holds that one borrowed for the whole popup.
pub fn fill_open_with_submenu<R: Runtime>(
    app: &AppHandle<R>,
    pending: &Placeheld<R>,
    candidates: &[AppCandidate],
    pin: &OpenRulePin,
) -> tauri::Result<HashMap<String, PathBuf>> {
    let (items, bundle_to_path) = candidate_items(app, candidates, pin)?;
    pending.submenu.remove(&pending.placeholder)?;
    if items.is_empty() {
        pending.submenu.remove(&pending.separator)?;
    }
    for (position, item) in items.iter().enumerate() {
        pending.submenu.insert(item, position)?;
    }
    if !items.is_empty()
        && let Some(always) = always_submenu(app, candidates, pin)?
    {
        pending
            .submenu
            .insert(&PredefinedMenuItem::separator(app)?, items.len())?;
        pending.submenu.insert(&always, items.len() + 1)?;
    }
    Ok(bundle_to_path)
}

/// The candidates' items, and the `bundle_id → app_path` map a click resolves its app through.
type CandidateItems<R> = (Vec<MenuItem<R>>, HashMap<String, PathBuf>);

/// One item per candidate, in [`candidate_rows`] order: the pinned app first, then the OS
/// default, each marked.
fn candidate_items<R: Runtime>(
    app: &AppHandle<R>,
    candidates: &[AppCandidate],
    pin: &OpenRulePin,
) -> tauri::Result<CandidateItems<R>> {
    let mut items = Vec::with_capacity(candidates.len());
    let mut bundle_to_path: HashMap<String, PathBuf> = HashMap::new();
    for (candidate, mark) in candidate_rows(candidates, pin.rule_app.as_deref()) {
        let label: String = candidate_label(mark, &candidate.display_name)
            .into_iter()
            .map(|part| part.text)
            .collect();
        let id = format!("{OPEN_WITH_ID_PREFIX}{}", candidate.bundle_id);
        items.push(MenuItem::with_id(app, &id, &label, true, None::<&str>)?);
        bundle_to_path.insert(candidate.bundle_id.clone(), candidate.app_path.clone());
    }
    Ok((items, bundle_to_path))
}

/// "Always open .{ext} files with ▸": every candidate, the pinned one checked, then "Use the
/// macOS default" when a rule exists. `None` when the rows share no extension.
///
/// Its apps resolve through the same `bundle_id → app_path` map as the plain items, so it
/// asks LaunchServices nothing of its own.
fn always_submenu<R: Runtime>(
    app: &AppHandle<R>,
    candidates: &[AppCandidate],
    pin: &OpenRulePin,
) -> tauri::Result<Option<Submenu<R>>> {
    let Some(extension) = pin.extension.as_deref() else {
        return Ok(None);
    };
    let title = menu_t_with("menu.context.openWithAlways", &[("ext", extension)]);
    let submenu = Submenu::with_id(app, OPEN_WITH_ALWAYS_SUBMENU_ID, title, true)?;
    for (candidate, mark) in candidate_rows(candidates, pin.rule_app.as_deref()) {
        let id = format!("{OPEN_WITH_ALWAYS_ID_PREFIX}{}", candidate.bundle_id);
        let checked = mark == CandidateMark::Pinned;
        submenu.append(&CheckMenuItem::with_id(
            app,
            &id,
            &candidate.display_name,
            true,
            checked,
            None::<&str>,
        )?)?;
    }
    if pin.rule_app.is_some() {
        submenu.append(&PredefinedMenuItem::separator(app)?)?;
        submenu.append(&MenuItem::with_id(
            app,
            OPEN_WITH_ALWAYS_SYSTEM_ID,
            menu_t("menu.context.openWithAlwaysSystem"),
            true,
            None::<&str>,
        )?)?;
    }
    Ok(Some(submenu))
}

/// One stretch of the OS default's label: the app's name, or the words around it that say it's
/// the default, which draw dimmed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct LabelPart {
    pub text: String,
    pub dim: bool,
}

/// `template` with each `{app}` as an undimmed part holding `app`, and the words between them
/// dimmed. The parts join into exactly what `menu_t_with` would make of it. A template with no
/// `{app}` (a translation that dropped it) comes back whole and undimmed.
fn default_label_parts(template: &str, app: &str) -> Vec<LabelPart> {
    const TOKEN: &str = "{app}";
    if !template.contains(TOKEN) {
        return vec![LabelPart {
            text: template.to_string(),
            dim: false,
        }];
    }
    let mut parts = Vec::new();
    for (index, words) in template.split(TOKEN).enumerate() {
        if index > 0 && !app.is_empty() {
            parts.push(LabelPart {
                text: app.to_string(),
                dim: false,
            });
        }
        if !words.is_empty() {
            parts.push(LabelPart {
                text: words.to_string(),
                dim: true,
            });
        }
    }
    parts
}

fn other_item<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<MenuItem<R>> {
    MenuItem::with_id(
        app,
        OPEN_WITH_OTHER_ID,
        menu_t("menu.context.openWithOther"),
        true,
        None::<&str>,
    )
}

/// Handles a click in "Always open .{ext} files with", and answers whether `id` was one.
///
/// An app pick tells the main window to store the rule (`FileAssociationPicked`, with the
/// app's `.app` path so Settings can name it) and opens the rows in that app now, like
/// Finder's "Always Open With". "Use the macOS default" only drops the rule.
#[cfg(target_os = "macos")]
pub(super) fn handle_always_click<R: Runtime>(app: &AppHandle<R>, id: &str) -> bool {
    use crate::ignore_poison::IgnorePoison as _;
    use crate::window_events::FileAssociationPicked;
    use tauri::Manager as _;
    use tauri_specta::Event as _;

    let picked_bundle = id.strip_prefix(OPEN_WITH_ALWAYS_ID_PREFIX);
    if picked_bundle.is_none() && id != OPEN_WITH_ALWAYS_SYSTEM_ID {
        return false;
    }
    let menu_state = app.state::<super::MenuState<R>>();
    let ctx = menu_state.context.lock_ignore_poison();
    let extension = ctx.open_rule_extension.clone();
    let app_path = picked_bundle.and_then(|bundle_id| ctx.open_with_apps.get(bundle_id).cloned());
    let paths: Vec<PathBuf> = ctx.paths.iter().map(PathBuf::from).collect();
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
        && !paths.is_empty()
    {
        launch_with(app, paths, app_path, &listing_id);
    }
    true
}

/// Launches `app_path` on the rows an "Open with" click acts on, for both the listed apps
/// and "Other…".
///
/// A row only a route serves (a file inside an archive) has no file an app can open, so
/// it's pulled into a fresh read-only copy first (`file_viewer/open_with_extract.rs`). That
/// pull streams the file, so it runs off the main thread, and the launch hops back on.
/// Every other launch stays on the main thread, synchronous, as it always was.
///
/// A pull that can't finish (too big, a locked or damaged archive) launches nothing and
/// tells the main window why (`OpenWithCopyRefused`), which shows it as a toast. So does
/// a row on a volume whose paths no other app can open right now, like a direct SMB
/// share whose macOS mount is gone (`OpenWithNotOnThisMac`): `listing_id` is the pane's
/// listing the menu went up over, which names that volume.
#[cfg(target_os = "macos")]
pub(super) fn launch_with<R: Runtime>(app: &AppHandle<R>, paths: Vec<PathBuf>, app_path: PathBuf, listing_id: &str) {
    use crate::file_system::default_app::listing_paths_reach_other_apps;
    use crate::file_system::open_with::open_paths_with;
    use crate::file_viewer::open_with_extract;

    if !open_with_extract::any_needs_extraction(&paths) {
        if !listing_paths_reach_other_apps(listing_id) {
            log::info!(
                "Open with {}: not launching, the pane's volume has no macOS mount behind its paths",
                LogPrivate::path(&app_path)
            );
            announce_not_on_this_mac(app, &app_path);
            return;
        }
        if let Err(e) = open_paths_with(&paths, &app_path) {
            log::warn!("Open with failed for {}: {e}", LogPrivate::path(&app_path));
        }
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let copies = match open_with_extract::launch_paths(&paths) {
            Ok(copies) => copies,
            Err(refused) => {
                log::warn!(
                    "Open with: couldn't copy {} out for {}: {}",
                    LogPrivate::path(&refused.path),
                    LogPrivate::path(&app_path),
                    LogError(&refused.error)
                );
                announce_refused_copy(&app, &refused, &app_path);
                return;
            }
        };
        let notice = open_with_extract::OpenWithCopyLaunched::new(&paths, &copies, &app_path);
        let launcher = app.clone();
        let hopped = app.run_on_main_thread(move || match open_paths_with(&copies, &app_path) {
            Ok(()) => announce_launched_copy(&launcher, notice),
            Err(e) => log::warn!("Open with failed for {}: {e}", LogPrivate::path(&app_path)),
        });
        if let Err(e) = hopped {
            log::warn!("Open with: couldn't reach the main thread to launch: {e}");
        }
    });
}

/// Tells the main window the app got read-only copies, whose changes stay in the copy.
#[cfg(target_os = "macos")]
fn announce_launched_copy<R: Runtime>(
    app: &AppHandle<R>,
    notice: Option<crate::file_viewer::open_with_extract::OpenWithCopyLaunched>,
) {
    use tauri_specta::Event;

    if let Some(notice) = notice
        && let Err(e) = notice.emit(app)
    {
        log::warn!("Open with: couldn't tell the main window the app got a copy: {e}");
    }
}

/// Tells the main window an "Open with" launch didn't happen because the file has no
/// path another app can open.
#[cfg(target_os = "macos")]
fn announce_not_on_this_mac<R: Runtime>(app: &AppHandle<R>, app_path: &Path) {
    use crate::file_system::default_app::OpenWithNotOnThisMac;
    use tauri_specta::Event;

    let app_name = app_path.file_stem().map_or_else(
        || app_path.display().to_string(),
        |stem| stem.to_string_lossy().into_owned(),
    );
    if let Err(e) = (OpenWithNotOnThisMac { app_name }).emit(app) {
        log::warn!("Open with: couldn't tell the main window the file isn't on this Mac: {e}");
    }
}

/// Tells the main window an "Open with" launch didn't happen, and why.
#[cfg(target_os = "macos")]
fn announce_refused_copy<R: Runtime>(
    app: &AppHandle<R>,
    refused: &crate::file_viewer::open_with_extract::RefusedCopy,
    app_path: &Path,
) {
    use crate::file_viewer::open_with_extract::OpenWithCopyRefused;
    use tauri_specta::Event;

    if let Err(e) = OpenWithCopyRefused::new(refused, app_path).emit(app) {
        log::warn!("Open with: couldn't tell the main window the copy was refused: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(text: &str, dim: bool) -> LabelPart {
        LabelPart {
            text: text.to_string(),
            dim,
        }
    }

    fn app(bundle_id: &str, name: &str) -> AppCandidate {
        AppCandidate {
            bundle_id: bundle_id.to_string(),
            display_name: name.to_string(),
            app_path: PathBuf::from(format!("/Applications/{name}.app")),
            icon: None,
        }
    }

    fn paths(names: &[&str]) -> Vec<PathBuf> {
        names
            .iter()
            .map(|name| PathBuf::from(format!("/docs/{name}")))
            .collect()
    }

    /// "Open with" on a folder row sends the folder itself, as it is, to `open_paths_with` (no copy-out, no stand-in file).
    #[cfg(target_os = "macos")]
    #[test]
    fn a_local_folder_is_sent_to_the_app_as_itself() {
        let dir = crate::test_support::TestDir::new("open-with-folder");
        let folder = dir.join("Harry Potter 1.2");
        std::fs::create_dir(&folder).expect("makes the folder");
        let sent = vec![folder.clone()];
        assert!(!crate::file_viewer::open_with_extract::any_needs_extraction(&sent));
        assert_eq!(crate::file_viewer::open_with_extract::listing_path(&folder), folder);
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

    fn marks(candidates: &[AppCandidate], rule_app: Option<&str>) -> Vec<(String, CandidateMark)> {
        candidate_rows(candidates, rule_app)
            .into_iter()
            .map(|(candidate, mark)| (candidate.display_name.clone(), mark))
            .collect()
    }

    #[test]
    fn pinned_candidate_is_listed_first_and_labelled() {
        let candidates = [
            app("com.apple.Preview", "Preview"),
            app("com.adobe.Acrobat", "Acrobat"),
            app("net.sourceforge.skim", "Skim"),
        ];
        let owned = |rows: &[(&str, CandidateMark)]| -> Vec<(String, CandidateMark)> {
            rows.iter().map(|(name, mark)| ((*name).to_string(), *mark)).collect()
        };
        // Nothing pinned: the OS default first and marked, as before.
        let unpinned = owned(&[
            ("Preview", CandidateMark::Default),
            ("Acrobat", CandidateMark::Plain),
            ("Skim", CandidateMark::Plain),
        ]);
        assert_eq!(marks(&candidates, None), unpinned);
        assert_eq!(marks(&candidates, Some("/Applications/Gone.app")), unpinned);
        // Pinned by path (what the menu stores) or by bundle id (what a hand edit may hold).
        assert_eq!(
            marks(&candidates, Some("/Applications/Skim.app")),
            owned(&[
                ("Skim", CandidateMark::Pinned),
                ("Preview", CandidateMark::Default),
                ("Acrobat", CandidateMark::Plain),
            ])
        );
        assert_eq!(
            marks(&candidates, Some("com.adobe.Acrobat")),
            owned(&[
                ("Acrobat", CandidateMark::Pinned),
                ("Preview", CandidateMark::Default),
                ("Skim", CandidateMark::Plain),
            ])
        );
        // The OS default pinned: one mark, the pin's.
        assert_eq!(
            marks(&candidates, Some("/Applications/Preview.app")),
            owned(&[
                ("Preview", CandidateMark::Pinned),
                ("Acrobat", CandidateMark::Plain),
                ("Skim", CandidateMark::Plain),
            ])
        );
        assert!(marks(&[], Some("com.skim")).is_empty());
    }

    #[test]
    fn each_mark_has_its_own_label_and_a_plain_row_none() {
        assert_eq!(
            label_parts_for(CandidateMark::Pinned, "{app} (default)", "{app} (always)", "Skim"),
            vec![part("Skim", false), part(" (always)", true)]
        );
        assert_eq!(
            label_parts_for(CandidateMark::Default, "{app} (default)", "{app} (always)", "Preview"),
            vec![part("Preview", false), part(" (default)", true)]
        );
        assert_eq!(
            label_parts_for(CandidateMark::Plain, "{app} (default)", "{app} (always)", "Acrobat"),
            vec![part("Acrobat", false)]
        );
    }

    #[test]
    fn the_words_around_the_app_name_dim_and_the_name_does_not() {
        assert_eq!(
            default_label_parts("{app} (default)", "Preview"),
            vec![part("Preview", false), part(" (default)", true)]
        );
    }

    /// A language may put its words before the name, or on both sides.
    #[test]
    fn words_on_either_side_of_the_name_dim() {
        assert_eq!(
            default_label_parts("Standard: {app} ✓", "Vorschau"),
            vec![part("Standard: ", true), part("Vorschau", false), part(" ✓", true)]
        );
    }

    /// A translation that dropped `{app}` is a bug, but its label still shows as it's written,
    /// undimmed, rather than as one gray line.
    #[test]
    fn a_template_without_the_name_shows_plain() {
        assert_eq!(default_label_parts("Default", "Preview"), vec![part("Default", false)]);
    }

    /// The parts always join into exactly the label `menu_t_with` makes (a plain `{app}`
    /// replace), which is the title the icon pass matches the item by.
    #[test]
    fn the_parts_join_into_the_plain_label() {
        for template in ["{app} (default)", "{app}（默认）", "Default", "{app} and {app}"] {
            let joined: String = default_label_parts(template, "Preview")
                .into_iter()
                .map(|part| part.text)
                .collect();
            assert_eq!(joined, template.replace("{app}", "Preview"));
        }
    }
}
