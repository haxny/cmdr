//! The Tags window on a volume `std::fs` doesn't reach: reads through block reads, writes through a
//! staged copy and one atomic replace, and the clear reasons for an empty list. Every volume here is
//! in memory; no share is ever touched.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use cmdr_fs::volume::{InMemoryVolume, Volume, VolumeError};
use cmdr_media_meta::test_fixtures::mp3_frames;
use cmdr_tags::{ContentKind, FileTags, TagError, TagField, WriteOptions, read_tags_from, write_tags};

use super::remote::{FETCH_CAP_BYTES, fingerprint_on, read_entry_on};
use super::remote_write::{RemoteWriteError, write_remote};
use super::session::Entry;
use super::session_test::tags;
use super::view::ReadErrorCode;
use crate::test_support::TestDir;

const ID: &str = "tag-remote-test";
const FILE: &str = "/share/book/01.mp3";

/// An mp3 carrying `title`, as bytes.
fn tagged_mp3(title: &str) -> Vec<u8> {
    let dir = TestDir::new("tag-remote-bytes");
    let path = dir.join("a.mp3");
    std::fs::write(&path, mp3_frames()).expect("scratch is writable");
    write_tags(&path, &tags(&[(TagField::Title, title)]), &WriteOptions::default()).expect("tags write");
    std::fs::read(&path).expect("reads back")
}

async fn volume_with(bytes: &[u8]) -> Arc<InMemoryVolume> {
    let volume = Arc::new(InMemoryVolume::new("Share"));
    volume
        .create_directory_all(Path::new("/share/book"))
        .await
        .expect("dirs");
    volume.create_file(Path::new(FILE), bytes).await.expect("file");
    volume
}

async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    tokio::task::spawn_blocking(work).await.expect("the work ran")
}

fn title_of(entry: &Entry) -> Option<String> {
    entry.loaded()?.disk.fields.get(&TagField::Title)?.first().cloned()
}

#[tokio::test(flavor = "multi_thread")]
async fn reads_tags_and_a_fingerprint_through_range_reads() {
    let volume = volume_with(&tagged_mp3("Alpha")).await;
    let dynamic: Arc<dyn Volume> = volume.clone();
    let entry = blocking(move || read_entry_on(&dynamic, ID, Path::new(FILE))).await;
    assert_eq!(title_of(&entry).as_deref(), Some("Alpha"));
    assert!(entry.loaded().is_some_and(|loaded| loaded.fingerprint.is_some()));
    assert!(
        !volume.read_range_log().is_empty(),
        "the bytes came through range reads"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_big_file_is_not_fetched_whole() {
    // The tag sits at the front; 20 MiB of audio behind it must not be downloaded to read it.
    let mut bytes = tagged_mp3("Big");
    let audio = mp3_frames();
    while bytes.len() < 20 * 1024 * 1024 {
        bytes.extend_from_slice(&audio);
    }
    let volume = volume_with(&bytes).await;
    let dynamic: Arc<dyn Volume> = volume.clone();
    let entry = blocking(move || read_entry_on(&dynamic, ID, Path::new(FILE))).await;
    assert_eq!(title_of(&entry).as_deref(), Some("Big"));
    let fetched: usize = volume.read_range_log().iter().map(|(_, len)| *len).sum();
    assert!(
        (fetched as u64) < FETCH_CAP_BYTES && fetched < bytes.len() / 4,
        "fetched {fetched} of {} bytes",
        bytes.len()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_volume_that_cant_read_ranges_says_so() {
    let volume = Arc::new(InMemoryVolume::new("Share").with_read_range_unsupported());
    volume
        .create_file(Path::new(FILE), &tagged_mp3("x"))
        .await
        .expect("file");
    let dynamic: Arc<dyn Volume> = volume;
    let entry = blocking(move || read_entry_on(&dynamic, ID, Path::new(FILE))).await;
    assert!(matches!(entry, Entry::Unreadable(ReadErrorCode::VolumeCantRead)));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_missing_file_is_an_unreadable_row_not_a_panic() {
    let dynamic: Arc<dyn Volume> = Arc::new(InMemoryVolume::new("Share"));
    let entry = blocking(move || read_entry_on(&dynamic, ID, Path::new("/nope.mp3"))).await;
    assert!(matches!(entry, Entry::Unreadable(_)));
}

fn new_title(title: &str) -> FileTags {
    tags(&[(TagField::Title, title)])
}

#[tokio::test(flavor = "multi_thread")]
async fn writes_through_a_staged_copy_and_replaces_atomically() {
    let volume = volume_with(&tagged_mp3("Old")).await;
    let dynamic: Arc<dyn Volume> = volume.clone();
    let recorded = {
        let dynamic = dynamic.clone();
        blocking(move || fingerprint_on(&dynamic, ID, Path::new(FILE))).await
    };
    let landed = blocking(move || {
        write_remote(
            &dynamic,
            ID,
            Path::new(FILE),
            recorded.as_ref(),
            &new_title("New"),
            &WriteOptions {
                kind: ContentKind::Music,
                ..WriteOptions::default()
            },
            &|_| Ok(()),
        )
    })
    .await
    .expect("the write lands");
    assert!(landed.is_some(), "the landed file is stat'ed");
    let bytes = volume
        .read_range(Path::new(FILE), 0, 10 * 1024 * 1024)
        .await
        .expect("reads");
    let on_server = read_tags_from(&mut std::io::Cursor::new(bytes), "01.mp3").expect("parses");
    assert_eq!(on_server.fields.get(&TagField::Title), Some(&vec!["New".to_string()]));
    let listing = volume
        .list_directory(Path::new("/share/book"), None)
        .await
        .expect("lists");
    let names: Vec<_> = listing.iter().map(|entry| entry.name.clone()).collect();
    assert_eq!(
        names,
        vec!["01.mp3".to_string()],
        "no temp name is left beside the file"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_changed_since_the_read_is_never_written() {
    let volume = volume_with(&tagged_mp3("Old")).await;
    let dynamic: Arc<dyn Volume> = volume.clone();
    let recorded = {
        let dynamic = dynamic.clone();
        blocking(move || fingerprint_on(&dynamic, ID, Path::new(FILE))).await
    };
    // Someone else rewrites it (a different size).
    volume.delete(Path::new(FILE)).await.expect("deleted");
    volume
        .create_file(Path::new(FILE), &tagged_mp3("Someone else's longer title"))
        .await
        .expect("rewritten");
    let result = blocking(move || {
        write_remote(
            &dynamic,
            ID,
            Path::new(FILE),
            recorded.as_ref(),
            &new_title("New"),
            &WriteOptions::default(),
            &|_| Ok(()),
        )
    })
    .await;
    assert!(matches!(result, Err(RemoteWriteError::ChangedOnDisk)));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_replace_leaves_the_original_and_no_temp_name() {
    let original = tagged_mp3("Old");
    let volume = Arc::new(
        InMemoryVolume::new("Share").with_rename_failing(VolumeError::DeviceDisconnected("gone".to_string().into())),
    );
    volume
        .create_directory_all(Path::new("/share/book"))
        .await
        .expect("dirs");
    volume.create_file(Path::new(FILE), &original).await.expect("file");
    let dynamic: Arc<dyn Volume> = volume.clone();
    let recorded = {
        let dynamic = dynamic.clone();
        blocking(move || fingerprint_on(&dynamic, ID, Path::new(FILE))).await
    };
    let result = blocking(move || {
        write_remote(
            &dynamic,
            ID,
            Path::new(FILE),
            recorded.as_ref(),
            &new_title("New"),
            &WriteOptions::default(),
            &|_| Ok(()),
        )
    })
    .await;
    assert!(matches!(result, Err(RemoteWriteError::Unreachable)), "{result:?}");
    let bytes = volume
        .read_range(Path::new(FILE), 0, 10 * 1024 * 1024)
        .await
        .expect("reads");
    assert_eq!(bytes, original, "the original is untouched");
    let listing = volume
        .list_directory(Path::new("/share/book"), None)
        .await
        .expect("lists");
    assert_eq!(listing.len(), 1, "the temp upload was removed");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_engines_refusal_is_a_typed_error_and_changes_nothing() {
    let original = tagged_mp3("Old");
    let volume = volume_with(&original).await;
    let dynamic: Arc<dyn Volume> = volume.clone();
    let recorded = {
        let dynamic = dynamic.clone();
        blocking(move || fingerprint_on(&dynamic, ID, Path::new(FILE))).await
    };
    let result = blocking(move || {
        let bad = tags(&[(TagField::Date, "not a date")]);
        write_remote(
            &dynamic,
            ID,
            Path::new(FILE),
            recorded.as_ref(),
            &bad,
            &WriteOptions::default(),
            &|_| Ok(()),
        )
    })
    .await;
    assert!(
        matches!(result, Err(RemoteWriteError::Tags(TagError::BadDate(_)))),
        "{result:?}"
    );
    let bytes = volume
        .read_range(Path::new(FILE), 0, 10 * 1024 * 1024)
        .await
        .expect("reads");
    assert_eq!(bytes, original);
}

#[test]
fn only_a_volume_with_atomic_replace_is_writable() {
    // The in-memory volume streams and replaces, but doesn't promise an atomic replace: read-only.
    let volume = InMemoryVolume::new("Share");
    assert!(!super::remote::remote_writable(&volume));
    let _: PathBuf = PathBuf::new();
}

// ── The session over a registered remote volume ─────────────────────────────

use super::session::{close, open};
use super::session_test::folder;
use super::view::{EmptyReason, ReadOnlyReason};
use crate::file_system::volume::manager::get_volume_manager;
use crate::multi_rename::session::{close as close_rename, open as open_rename};

#[tokio::test(flavor = "multi_thread")]
async fn a_session_over_a_remote_volume_lists_and_reads_its_tracks_read_only() {
    let (dir, listing) = folder("tag-remote-session", "tag-remote-share", &[("01.mp3", vec![1])]);
    let volume = Arc::new(InMemoryVolume::new("Share"));
    volume.create_directory_all(&dir).await.expect("dirs");
    volume
        .create_file(&dir.join("01.mp3"), &tagged_mp3("Alpha"))
        .await
        .expect("file");
    get_volume_manager().register_if_absent("tag-remote-share", volume);
    let id = open_rename(listing.id(), true, None, 0).expect("opens").session_id;
    let view = {
        let id = id.clone();
        blocking(move || open(&id, false)).await.expect("the tag session opens")
    };
    assert_eq!(view.tracks.len(), 1, "the share's track is listed, not an empty window");
    assert_eq!(view.tracks[0].title.as_deref(), Some("Alpha"));
    assert_eq!(view.empty_reason, None);
    assert!(!view.editable, "a volume without an atomic replace stays read-only");
    assert_eq!(view.read_only_reason, Some(ReadOnlyReason::RemoteVolume));
    close(&id);
    close_rename(&id);
}

#[test]
fn a_volume_nothing_answers_for_says_so_instead_of_listing_nothing() {
    let (_dir, listing) = folder("tag-remote-gone", "tag-remote-gone-share", &[("01.mp3", vec![1])]);
    let id = open_rename(listing.id(), true, None, 0).expect("opens").session_id;
    let view = open(&id, false).expect("opens");
    assert!(view.tracks.is_empty());
    assert_eq!(view.empty_reason, Some(EmptyReason::VolumeUnavailable));
    close(&id);
    close_rename(&id);
}

#[test]
fn a_selection_without_audio_says_so() {
    let (_dir, listing) = folder("tag-remote-noaudio", "root", &[("notes.txt", vec![1])]);
    let id = open_rename(listing.id(), true, None, 0).expect("opens").session_id;
    let view = open(&id, false).expect("opens");
    assert!(view.tracks.is_empty());
    assert_eq!(view.empty_reason, Some(EmptyReason::NoAudioFiles));
    close(&id);
    close_rename(&id);
}
