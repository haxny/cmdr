//! macOS: "Open with" is a native submenu (muda), filled from LaunchServices' candidates, with
//! "Other…" an `NSOpenPanel` pick of an app. The first candidate, the OS default, reads
//! "{app} (default)", its words around the name dimmed by `context_menu_icons.rs`.
//!
//! Fork: when every selected file shares one extension, an "Always open .{ext} files with" submenu
//! sits below the candidates, holding the same apps ([`OPEN_WITH_ALWAYS_ID_PREFIX`]) and, when a
//! rule exists, "Use the macOS default" ([`OPEN_WITH_ALWAYS_SYSTEM_ID`]). The app pinned for that
//! extension ([`OpenRulePin`]) leads the candidate list and reads "{app} (always)". What a click
//! on it does is `open_rule.rs`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use tauri::menu::{CheckMenuItem, MenuItem, PredefinedMenuItem, Submenu};
use tauri::{AppHandle, Runtime};

use super::super::open_rule::{OPEN_WITH_ALWAYS_ID_PREFIX, OPEN_WITH_ALWAYS_SYSTEM_ID, OpenRulePin};
use super::super::{OPEN_WITH_ID_PREFIX, OPEN_WITH_OTHER_ID, OPEN_WITH_SUBMENU_ID};
use crate::file_system::open_with::{AppCandidate, OpenWithLaunchError};
use crate::intl::{menu_t, menu_t_with};
use crate::menu::context_menu_slots::Placeheld;

/// An app to open the files in: macOS has no open-with dialog of its own, so "Other…" picks one
/// in a panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OpenWithTarget {
    app_path: PathBuf,
}

impl OpenWithTarget {
    pub(crate) fn app(app_path: PathBuf) -> Self {
        Self { app_path }
    }

    pub(crate) fn app_path(&self) -> Option<&Path> {
        Some(&self.app_path)
    }

    pub(crate) fn app_name(&self) -> Option<String> {
        Some(crate::file_system::open_with::app_display_name(&self.app_path))
    }

    pub(crate) fn launch(&self, paths: &[PathBuf]) -> Result<(), OpenWithLaunchError> {
        crate::file_system::open_with::open_paths_with(paths, &self.app_path)
    }
}

/// "Other…" on macOS: an `NSOpenPanel` pick, `None` when cancelled. Runs on the main thread,
/// where muda delivers the click.
pub(crate) fn other_target(_app: &AppHandle<tauri::Wry>) -> Option<OpenWithTarget> {
    crate::file_system::open_with::pick_app_via_open_panel().map(OpenWithTarget::app)
}

/// Builds the "Open with" submenu and returns it alongside a `bundle_id → app_path`
/// map that the caller stores in `MenuState` so click events can resolve the launch
/// target.
pub(crate) fn build_open_with_submenu<R: Runtime>(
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
pub(crate) fn build_pending_open_with_submenu<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Placeheld<R>> {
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
pub(crate) fn fill_open_with_submenu<R: Runtime>(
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

/// How a candidate's row in "Open with" is marked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CandidateMark {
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
/// LaunchServices' order, the OS default (`is_default`) marked unless it is the pinned one.
pub(crate) fn candidate_rows<'a>(
    candidates: &'a [AppCandidate],
    rule_app: Option<&str>,
) -> Vec<(&'a AppCandidate, CandidateMark)> {
    let pinned = rule_app.and_then(|rule| candidates.iter().position(|candidate| is_rule_app(candidate, rule)));
    let mark = |index: usize| match (Some(index) == pinned, candidates[index].is_default) {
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
pub(crate) fn candidate_label(mark: CandidateMark, app: &str) -> Vec<LabelPart> {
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

/// The "Always open .{ext} files with" submenu's own ID.
const OPEN_WITH_ALWAYS_SUBMENU_ID: &str = "open-with-always-submenu";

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
pub(crate) struct LabelPart {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn part(text: &str, dim: bool) -> LabelPart {
        LabelPart {
            text: text.to_string(),
            dim,
        }
    }

    fn app(bundle_id: &str, name: &str, is_default: bool) -> AppCandidate {
        AppCandidate {
            bundle_id: bundle_id.to_string(),
            display_name: name.to_string(),
            app_path: PathBuf::from(format!("/Applications/{name}.app")),
            icon: None,
            is_default,
        }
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
            app("com.apple.Preview", "Preview", true),
            app("com.adobe.Acrobat", "Acrobat", false),
            app("net.sourceforge.skim", "Skim", false),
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
