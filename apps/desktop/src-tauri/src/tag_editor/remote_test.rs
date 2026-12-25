//! The Tags window on a volume `std::fs` doesn't reach: reads through block reads, writes through a
//! staged copy and one atomic replace, and the clear reasons for an empty list. Every volume here is
//! in memory; no share is ever touched.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use cmdr_fs::testing::{app_path_of_native, app_path_of_wire};
use cmdr_fs::volume::{InMemoryVolume, Volume, VolumeError};
use cmdr_media_meta::test_fixtures::mp3_frames;
use cmdr_tags::{ContentKind, FileTags, TagError, TagField, WriteOptions, read_tags_from, write_tags};

use super::remote::{FETCH_CAP_BYTES, fingerprint_on, read_entry_on};
use super::remote_write::{Control, Job, Limits, RemoteWriteError, scratch_has_room, write_remote};
use super::session::Entry;
use super::session_test::tags;
use super::view::ReadErrorCode;
use crate::test_support::TestDir;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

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
        .create_directory_all(&app_path_of_wire("/share/book"))
        .await
        .expect("dirs");
    volume.create_file(&app_path_of_wire(FILE), bytes).await.expect("file");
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
    let volume = Arc::new(InMemoryVolume::new("Share").with_read_range_failing(VolumeError::NotSupported));
    volume
        .create_file(&app_path_of_wire(FILE), &tagged_mp3("x"))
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

static NEVER: AtomicBool = AtomicBool::new(false);

fn ctl() -> Control<'static> {
    Control {
        cancel: &NEVER,
        limits: Limits::standard(),
        tracker: None,
    }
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
            &Job {
                path: Path::new(FILE),
                recorded: recorded.as_ref(),
                tags: &new_title("New"),
                opts: &WriteOptions {
                    kind: ContentKind::Music,
                    ..WriteOptions::default()
                },
            },
            &ctl(),
            &|_| Ok(()),
        )
    })
    .await
    .expect("the write lands");
    assert!(landed.fingerprint.is_some(), "the landed file is stat'ed");
    let bytes = volume
        .read_range(&app_path_of_wire(FILE), 0, 10 * 1024 * 1024)
        .await
        .expect("reads");
    let on_server = read_tags_from(&mut std::io::Cursor::new(bytes), "01.mp3").expect("parses");
    assert_eq!(on_server.fields.get(&TagField::Title), Some(&vec!["New".to_string()]));
    let listing = volume
        .list_directory(&app_path_of_wire("/share/book"), None)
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
    volume.delete(&app_path_of_wire(FILE)).await.expect("deleted");
    volume
        .create_file(&app_path_of_wire(FILE), &tagged_mp3("Someone else's longer title"))
        .await
        .expect("rewritten");
    let result = blocking(move || {
        write_remote(
            &dynamic,
            ID,
            &Job {
                path: Path::new(FILE),
                recorded: recorded.as_ref(),
                tags: &new_title("New"),
                opts: &WriteOptions::default(),
            },
            &ctl(),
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
        .create_directory_all(&app_path_of_wire("/share/book"))
        .await
        .expect("dirs");
    volume
        .create_file(&app_path_of_wire(FILE), &original)
        .await
        .expect("file");
    let dynamic: Arc<dyn Volume> = volume.clone();
    let recorded = {
        let dynamic = dynamic.clone();
        blocking(move || fingerprint_on(&dynamic, ID, Path::new(FILE))).await
    };
    let result = blocking(move || {
        write_remote(
            &dynamic,
            ID,
            &Job {
                path: Path::new(FILE),
                recorded: recorded.as_ref(),
                tags: &new_title("New"),
                opts: &WriteOptions::default(),
            },
            &ctl(),
            &|_| Ok(()),
        )
    })
    .await;
    assert!(matches!(result, Err(RemoteWriteError::Unreachable)), "{result:?}");
    let bytes = volume
        .read_range(&app_path_of_wire(FILE), 0, 10 * 1024 * 1024)
        .await
        .expect("reads");
    assert_eq!(bytes, original, "the original is untouched");
    let listing = volume
        .list_directory(&app_path_of_wire("/share/book"), None)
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
            &Job {
                path: Path::new(FILE),
                recorded: recorded.as_ref(),
                tags: &bad,
                opts: &WriteOptions::default(),
            },
            &ctl(),
            &|_| Ok(()),
        )
    })
    .await;
    assert!(
        matches!(result, Err(RemoteWriteError::Tags(TagError::BadDate(_)))),
        "{result:?}"
    );
    let bytes = volume
        .read_range(&app_path_of_wire(FILE), 0, 10 * 1024 * 1024)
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
use crate::multi_rename::session::{close as close_rename, open as open_rename};
use crate::volume_registry::get_volume_manager;

#[tokio::test(flavor = "multi_thread")]
async fn a_session_over_a_remote_volume_lists_and_reads_its_tracks_read_only() {
    let (dir, listing) = folder("tag-remote-session", "tag-remote-share", &[("01.mp3", vec![1])]);
    let volume = Arc::new(InMemoryVolume::new("Share"));
    volume
        .create_directory_all(&app_path_of_native(&dir))
        .await
        .expect("dirs");
    volume
        .create_file(&app_path_of_native(&dir.join("01.mp3")), &tagged_mp3("Alpha"))
        .await
        .expect("file");
    get_volume_manager().register_if_absent(&cmdr_fs::volume::VolumeId::from_wire("tag-remote-share"), volume);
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

// ── What the volume layer can do to a write ─────────────────────────────────

/// Runs one remote write of the title "New" against `volume` with `limits`; `check` sees the downloaded copy.
async fn write_new(
    volume: &Arc<InMemoryVolume>,
    limits: Limits,
    cancel: &'static AtomicBool,
    check: impl Fn(&Path) -> Result<(), RemoteWriteError> + Send + 'static,
) -> Result<super::remote_write::Landed, RemoteWriteError> {
    let dynamic: Arc<dyn Volume> = volume.clone();
    let recorded = {
        let dynamic = dynamic.clone();
        blocking(move || fingerprint_on(&dynamic, ID, Path::new(FILE))).await
    };
    blocking(move || {
        let control = Control {
            cancel,
            limits,
            tracker: None,
        };
        write_remote(
            &dynamic,
            ID,
            &Job {
                path: Path::new(FILE),
                recorded: recorded.as_ref(),
                tags: &new_title("New"),
                opts: &WriteOptions::default(),
            },
            &control,
            &check,
        )
    })
    .await
}

async fn server_bytes(volume: &Arc<InMemoryVolume>) -> Vec<u8> {
    volume
        .read_range(&app_path_of_wire(FILE), 0, 10 * 1024 * 1024)
        .await
        .expect("reads")
}

async fn entries_beside(volume: &Arc<InMemoryVolume>) -> usize {
    volume
        .list_directory(&app_path_of_wire("/share/book"), None)
        .await
        .expect("lists")
        .len()
}

/// A modified time on the file, so it can be fingerprinted at all.
fn dated(volume: &Arc<InMemoryVolume>) {
    volume.set_modified_at(Path::new(FILE), Some(1_700_000_000));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_replace_whose_reply_was_lost_but_landed_is_reported_unsure_not_unreachable() {
    let volume = Arc::new(
        InMemoryVolume::new("Share")
            .with_rename_landing_then_failing(VolumeError::DeviceDisconnected("reply lost".to_string().into())),
    );
    volume
        .create_directory_all(&app_path_of_wire("/share/book"))
        .await
        .expect("dirs");
    volume
        .create_file(&app_path_of_wire(FILE), &tagged_mp3("Old"))
        .await
        .expect("file");
    dated(&volume);
    let result = write_new(&volume, Limits::standard(), &NEVER, |_| Ok(())).await;
    assert!(matches!(result, Err(RemoteWriteError::Unsure)), "{result:?}");
    // The swap did land, and nothing was deleted on the strength of the lost reply.
    let on_server = read_tags_from(&mut std::io::Cursor::new(server_bytes(&volume).await), "01.mp3").expect("parses");
    assert_eq!(on_server.fields.get(&TagField::Title), Some(&vec!["New".to_string()]));
    assert_eq!(entries_beside(&volume).await, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_gives_no_modified_time_is_never_written() {
    let original = tagged_mp3("Old");
    let volume = volume_with(&original).await;
    volume.set_modified_at(Path::new(FILE), None);
    let result = write_new(&volume, Limits::standard(), &NEVER, |_| Ok(())).await;
    assert!(matches!(result, Err(RemoteWriteError::CantTell)), "{result:?}");
    assert_eq!(server_bytes(&volume).await, original);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_over_the_stage_cap_is_refused_before_any_download() {
    let volume = volume_with(&tagged_mp3("Old")).await;
    dated(&volume);
    let limits = Limits {
        stage_cap: 10,
        ..Limits::standard()
    };
    let result = write_new(&volume, limits, &NEVER, |_| Ok(())).await;
    assert!(matches!(result, Err(RemoteWriteError::TooBig)), "{result:?}");
    assert!(volume.read_range_log().is_empty(), "nothing was downloaded");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stalled_download_is_unreachable_and_leaves_the_file_alone() {
    let original = tagged_mp3("Old");
    let volume = Arc::new(InMemoryVolume::new("Share").with_range_read_delay(Duration::from_millis(600)));
    volume
        .create_directory_all(&app_path_of_wire("/share/book"))
        .await
        .expect("dirs");
    volume
        .create_file(&app_path_of_wire(FILE), &original)
        .await
        .expect("file");
    dated(&volume);
    let limits = Limits {
        window_budget: Duration::from_millis(50),
        ..Limits::standard()
    };
    let result = write_new(&volume, limits, &NEVER, |_| Ok(())).await;
    assert!(matches!(result, Err(RemoteWriteError::Unreachable)), "{result:?}");
    assert_eq!(entries_beside(&volume).await, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_changed_during_the_download_is_never_overwritten() {
    let volume = volume_with(&tagged_mp3("Old")).await;
    dated(&volume);
    let rewritten = tagged_mp3("Someone else's longer title");
    let during = volume.clone();
    let expected = rewritten.clone();
    let result = write_new(&volume, Limits::standard(), &NEVER, move |_| {
        // Runs after the download, on the blocking thread: someone rewrites the file right now.
        let during = during.clone();
        let rewritten = rewritten.clone();
        tokio::runtime::Handle::current().block_on(async move {
            during.delete(&app_path_of_wire(FILE)).await.expect("deleted");
            during
                .create_file(&app_path_of_wire(FILE), &rewritten)
                .await
                .expect("rewritten");
        });
        Ok(())
    })
    .await;
    assert!(matches!(result, Err(RemoteWriteError::ChangedOnDisk)), "{result:?}");
    assert_eq!(server_bytes(&volume).await, expected, "the other writer's file stands");
    assert_eq!(entries_beside(&volume).await, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failing_upload_leaves_the_original_and_no_temp_name() {
    let original = tagged_mp3("Old");
    // Room for the file as it is, none for a second copy beside it.
    let volume = Arc::new(InMemoryVolume::new("Share").with_capacity(original.len() as u64 + 100));
    volume
        .create_directory_all(&app_path_of_wire("/share/book"))
        .await
        .expect("dirs");
    volume
        .create_file(&app_path_of_wire(FILE), &original)
        .await
        .expect("file");
    dated(&volume);
    let result = write_new(&volume, Limits::standard(), &NEVER, |_| Ok(())).await;
    assert!(result.is_err(), "{result:?}");
    assert_eq!(server_bytes(&volume).await, original);
    assert_eq!(entries_beside(&volume).await, 1, "no temp name is left");
}

static CANCELLED: AtomicBool = AtomicBool::new(true);

#[tokio::test(flavor = "multi_thread")]
async fn a_cancelled_write_touches_nothing() {
    let original = tagged_mp3("Old");
    let volume = volume_with(&original).await;
    dated(&volume);
    let result = write_new(&volume, Limits::standard(), &CANCELLED, |_| Ok(())).await;
    assert!(matches!(result, Err(RemoteWriteError::Cancelled)), "{result:?}");
    assert_eq!(server_bytes(&volume).await, original);
    assert_eq!(entries_beside(&volume).await, 1);
}

#[test]
fn a_scratch_disk_needs_the_file_twice_plus_headroom() {
    let mib = 1024 * 1024;
    assert!(!scratch_has_room(100 * mib, 100 * mib));
    assert!(scratch_has_room(300 * mib, 100 * mib));
}

#[test]
fn the_upload_budget_scales_with_size_and_never_passes_its_ceiling() {
    let limits = Limits::standard();
    let small = limits.upload_budget(1_000_000);
    let big = limits.upload_budget(250 * 1024 * 1024);
    assert!(small < big && big <= limits.upload_ceiling);
    assert!(limits.upload_budget(u64::MAX) <= limits.upload_ceiling);
    // A 4 MiB window at the 50 KB/s floor fits its budget.
    assert!(limits.window_budget >= Duration::from_secs(4 * 1024 * 1024 / limits.upload_floor));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_with_a_damaged_cover_marker_is_repaired_in_the_staged_copy_and_lands_whole() {
    const M4A: &str = "/share/book/01.m4a";
    let volume = Arc::new(InMemoryVolume::new("Share"));
    volume
        .create_directory_all(&app_path_of_wire("/share/book"))
        .await
        .expect("dirs");
    volume
        .create_file(&app_path_of_wire(M4A), &super::repair_test::damaged_m4a("Old"))
        .await
        .expect("file");
    let dynamic: Arc<dyn Volume> = volume.clone();
    let recorded = {
        let dynamic = dynamic.clone();
        blocking(move || fingerprint_on(&dynamic, ID, Path::new(M4A))).await
    };
    let landed = blocking(move || {
        write_remote(
            &dynamic,
            ID,
            &Job {
                path: Path::new(M4A),
                recorded: recorded.as_ref(),
                tags: &new_title("New"),
                opts: &WriteOptions::default(),
            },
            &ctl(),
            &|_| Ok(()),
        )
    })
    .await
    .expect("the write lands");
    assert!(landed.repaired_cover, "the repair is reported");
    let bytes = volume
        .read_range(&app_path_of_wire(M4A), 0, 10 * 1024 * 1024)
        .await
        .expect("reads");
    let on_server = read_tags_from(&mut std::io::Cursor::new(bytes), "01.m4a").expect("parses");
    assert_eq!(on_server.fields.get(&TagField::Title), Some(&vec!["New".to_string()]));
    assert_eq!(on_server.cover.expect("the picture shows now").data.len(), 44);
}
