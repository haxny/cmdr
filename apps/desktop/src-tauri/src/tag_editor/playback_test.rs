//! Playing a session's tracks in the app: a token is minted only for a loaded track of the session,
//! resolves to its canonical path with the format's audio type, and dies on release and on close.

use std::path::PathBuf;

use cmdr_tags::AudioFormat;

use super::playback::{
    AppChoice, DEFAULT_PLAYER, DefaultLaunch, LaunchPlan, audio_mime, audio_url, choices_of, defaults_agree,
    group_by_default_app, plan_launch, player_targets, release,
};
use super::session::{TagEditorError, close, open};
use super::session_test::{album, path_of};
use crate::file_viewer::content_kind::ViewerContentKind;
use crate::file_viewer::media::MediaEntry;

fn mint_token(entry: MediaEntry) -> String {
    crate::file_viewer::app_viewer().tokens().mint_token(entry)
}

fn resolve_token(token: &str) -> Option<crate::file_viewer::media::MediaSource> {
    crate::file_viewer::app_viewer().tokens().resolve_token(token)
}
use crate::multi_rename::session::close as close_rename;

fn token_of(url: &str) -> &str {
    url.strip_prefix("cmdr-media://localhost/").expect("a cmdr-media URL")
}

fn resolved(url: &str) -> Option<MediaEntry> {
    resolve_token(token_of(url)).and_then(|source| source.ready().cloned())
}

#[test]
fn url_only_for_session_tracks() {
    let (dir, _listing, id) = album("tag-play-only-tracks");
    open(&id, false).expect("opens");
    assert_eq!(audio_url(&id, "/etc/hosts"), Err(TagEditorError::UnknownTrack));
    // In the folder, but not a track of the session.
    assert_eq!(
        audio_url(&id, &path_of(&dir, "cover.jpg")),
        Err(TagEditorError::UnknownTrack)
    );
    assert_eq!(
        audio_url(&id, &path_of(&dir, "missing.mp3")),
        Err(TagEditorError::UnknownTrack)
    );
    assert_eq!(
        audio_url("no-such-session", &path_of(&dir, "a.mp3")),
        Err(TagEditorError::NoSession)
    );
    close(&id);
    close_rename(&id);
}

#[test]
fn url_for_loaded_track_resolves() {
    let (dir, _listing, id) = album("tag-play-resolves");
    open(&id, false).expect("opens");
    // A spelling of the path that isn't the session's own still names the same track.
    let spelled = dir.join(".").join("a.mp3").to_string_lossy().into_owned();
    let url = audio_url(&id, &spelled).expect("a track of the session gets a URL");
    assert!(url.starts_with("cmdr-media://localhost/"), "{url}");
    let entry = resolved(&url).expect("the token resolves");
    let canonical: PathBuf = std::fs::canonicalize(dir.join("a.mp3")).expect("the file exists");
    assert_eq!(entry.canonical_path, canonical);
    assert_eq!(entry.kind, ViewerContentKind::Audio);
    assert_eq!(entry.mime, "audio/mpeg");
    close(&id);
    close_rename(&id);
}

#[test]
fn release_drops_token() {
    let (dir, _listing, id) = album("tag-play-release");
    open(&id, false).expect("opens");
    let url = audio_url(&id, &path_of(&dir, "b.mp3")).expect("a URL");
    release(&url);
    assert!(resolved(&url).is_none(), "a released token is gone");
    release(&url); // idempotent
    close(&id);
    close_rename(&id);
}

#[test]
fn release_leaves_tokens_it_did_not_mint() {
    let token = mint_token(MediaEntry {
        canonical_path: PathBuf::from("/tmp/viewer.png"),
        kind: ViewerContentKind::Image,
        mime: "image/png".to_string(),
    });
    release(&format!("cmdr-media://localhost/{token}"));
    assert!(
        resolve_token(&token).is_some(),
        "a viewer's token is not the tag editor's to drop"
    );
    crate::file_viewer::app_viewer().tokens().drop_token(&token);
}

#[test]
fn audio_mime_by_format() {
    assert_eq!(audio_mime(AudioFormat::Mp3), "audio/mpeg");
    assert_eq!(audio_mime(AudioFormat::Mp4), "audio/mp4");
    assert_eq!(audio_mime(AudioFormat::Flac), "audio/flac");
    assert_eq!(audio_mime(AudioFormat::OggVorbis), "audio/ogg");
    assert_eq!(audio_mime(AudioFormat::Opus), "audio/ogg");
}

#[test]
fn closing_session_drops_its_tokens() {
    let (dir, _listing, id) = album("tag-play-close");
    open(&id, false).expect("opens");
    let a = audio_url(&id, &path_of(&dir, "a.mp3")).expect("a URL");
    let c = audio_url(&id, &path_of(&dir, "c.mp3")).expect("a URL");
    tauri::async_runtime::block_on(crate::commands::tag_editor::close_tag_editor(id.clone()));
    assert!(resolved(&a).is_none(), "closing the tag session drops its tokens");
    assert!(resolved(&c).is_none(), "closing the tag session drops its tokens");
    close_rename(&id);
}

#[test]
fn player_targets_only_session_tracks() {
    let (dir, _listing, id) = album("tag-play-player");
    open(&id, false).expect("opens");
    let targets = player_targets(&id, &[path_of(&dir, "a.mp3"), path_of(&dir, "c.mp3")]).expect("tracks");
    let canonical = |name: &str| std::fs::canonicalize(dir.join(name)).expect("the file exists");
    assert_eq!(targets, vec![canonical("a.mp3"), canonical("c.mp3")]);
    assert_eq!(
        player_targets(&id, &[path_of(&dir, "a.mp3"), path_of(&dir, "notes.txt")]),
        Err(TagEditorError::UnknownTrack)
    );
    close(&id);
    close_rename(&id);
}

fn candidate(bundle_id: &str, name: &str) -> crate::file_system::open_with::AppCandidate {
    crate::file_system::open_with::AppCandidate {
        bundle_id: bundle_id.to_string(),
        display_name: name.to_string(),
        app_path: PathBuf::from(format!("/Applications/{name}.app")),
        icon: None,
        is_default: false,
    }
}

fn choice(bundle_id: &str, name: &str, is_default: bool) -> AppChoice {
    AppChoice {
        bundle_id: bundle_id.to_string(),
        name: name.to_string(),
        is_default,
    }
}

#[test]
fn default_player_opens_each_file_in_its_default_app_without_a_lookup() {
    let plan = plan_launch(DEFAULT_PLAYER, |_| panic!("the default needs no app lookup"));
    assert_eq!(plan, LaunchPlan::Default { fell_back: false });
}

#[test]
fn chosen_player_opens_all_files_with_that_app() {
    let plan = plan_launch("org.videolan.vlc", |id| {
        assert_eq!(id, "org.videolan.vlc");
        Some(PathBuf::from("/Applications/VLC.app"))
    });
    assert_eq!(plan, LaunchPlan::With(PathBuf::from("/Applications/VLC.app")));
}

#[test]
fn missing_chosen_player_falls_back_to_the_default_and_says_so() {
    let plan = plan_launch("org.videolan.vlc", |_| None);
    assert_eq!(plan, LaunchPlan::Default { fell_back: true });
}

#[test]
fn choices_lead_with_the_default_app() {
    let found = [
        candidate("com.apple.Music", "Music"),
        candidate("org.videolan.vlc", "VLC"),
    ];
    assert_eq!(
        choices_of(&found, None, true),
        vec![
            choice("com.apple.Music", "Music", true),
            choice("org.videolan.vlc", "VLC", false)
        ]
    );
}

#[test]
fn a_chosen_app_outside_the_candidates_is_listed_last_once() {
    let found = [candidate("com.apple.Music", "Music")];
    let extra = choice("com.foobar2000.mac", "foobar2000", false);
    assert_eq!(
        choices_of(&found, Some(extra.clone()), true),
        vec![choice("com.apple.Music", "Music", true), extra.clone()]
    );
    // Already a candidate: not listed twice.
    let known = choice("com.apple.Music", "Music", false);
    assert_eq!(choices_of(&found, Some(known), true).len(), 1);
}

#[test]
fn no_candidates_means_no_default() {
    assert!(choices_of(&[], None, true).is_empty());
}

#[test]
fn types_with_different_default_apps_name_no_default() {
    let found = [
        candidate("com.apple.Music", "Music"),
        candidate("org.videolan.vlc", "VLC"),
    ];
    let choices = choices_of(&found, None, false);
    assert_eq!(choices.len(), 2);
    assert!(choices.iter().all(|c| !c.is_default), "no app is everyone's default");
}

#[test]
fn defaults_agree_only_when_every_type_has_the_same_one() {
    let some = |id: &str| Some(id.to_string());
    assert!(defaults_agree(&[some("a"), some("a")]));
    assert!(defaults_agree(&[some("a")]));
    assert!(!defaults_agree(&[some("a"), some("b")]));
    assert!(!defaults_agree(&[some("a"), None]));
    assert!(!defaults_agree(&[None]));
    assert!(!defaults_agree(&[]));
}

#[test]
fn one_default_app_gets_every_file_in_one_launch_in_track_order() {
    let paths: Vec<PathBuf> = ["/m/03.mp3", "/m/01.mp3", "/m/02.mp3"]
        .iter()
        // allowed-native-text: test fixture paths, native text
        .map(PathBuf::from)
        .collect();
    let launches = group_by_default_app(&paths, |_| Some(PathBuf::from("/Applications/foobar2000.app")));
    assert_eq!(
        launches,
        vec![DefaultLaunch::Together {
            app_path: PathBuf::from("/Applications/foobar2000.app"),
            paths,
        }]
    );
}

#[test]
fn different_default_apps_and_unknown_ones_are_grouped_apart() {
    let paths: Vec<PathBuf> = ["/m/1.mp3", "/m/2.m4b", "/m/3.mp3", "/m/4.xyz"]
        .iter()
        // allowed-native-text: test fixture paths, native text
        .map(PathBuf::from)
        .collect();
    let launches = group_by_default_app(&paths, |p| match p.extension()?.to_str()? {
        "mp3" => Some(PathBuf::from("/A.app")),
        "m4b" => Some(PathBuf::from("/B.app")),
        _ => None,
    });
    assert_eq!(
        launches,
        vec![
            DefaultLaunch::Together {
                app_path: PathBuf::from("/A.app"),
                paths: vec![PathBuf::from("/m/1.mp3"), PathBuf::from("/m/3.mp3")],
            },
            DefaultLaunch::Together {
                app_path: PathBuf::from("/B.app"),
                paths: vec![PathBuf::from("/m/2.m4b")],
            },
            DefaultLaunch::Alone(PathBuf::from("/m/4.xyz")),
        ]
    );
}
