//! The unit tests of `session.rs`: eviction and the preview counts, over its private types.

use super::*;

fn session(last_used: Instant) -> Session {
    Session {
        listing_id: cmdr_listing::testing::test_listing_id("no-listing"),
        volume_id: "root".to_string(),
        folder: cmdr_fs::app_path!("/").to_owned(),
        name_rules: NameRules::POSIX,
        namer: cmdr_fs::app_path::Namer::HOST,
        names: Vec::new().into(),
        edits: Arc::default(),
        written: None,
        next_preview: 1,
        latest: None,
        last_used,
        media: Arc::new(SessionMedia::seed("", cmdr_fs::app_path!("/").to_owned(), &[], &[])),
        held: false,
    }
}

fn row(status: RowStatus) -> PreviewRow {
    PreviewRow {
        row: 0,
        old_name: "a.jpg".to_string(),
        new_name: "a.jpg".to_string(),
        status,
        icon_id: None,
        is_directory: false,
        edited: false,
        warning: None,
    }
}

#[test]
fn rows_still_reading_count_as_reading_and_never_as_problems() {
    let field = cmdr_media_meta::MediaField::ExifTaken;
    let rows = [
        row(RowStatus::Ready),
        row(RowStatus::Unchanged),
        row(RowStatus::Reading),
        row(RowStatus::Reading),
        row(RowStatus::NoValue { field }),
        row(RowStatus::Unreadable { field }),
        row(RowStatus::Missing),
    ];

    assert_eq!(
        PreviewCounts::of(&rows, NameRules::POSIX),
        PreviewCounts {
            ready: 1,
            unchanged: 1,
            problems: 3,
            reading: 2,
            not_portable: 0,
            not_portable_on_linux: 0,
            with_extension: 1,
            losing_extension: 0,
        }
    );
}

#[test]
fn an_evicted_session_stops_its_media_read() {
    let now = rt::now();
    let evicted = session(now - Duration::from_secs(60));
    let kept = session(now);
    let (evicted_media, kept_media) = (Arc::clone(&evicted.media), Arc::clone(&kept.media));
    let mut sessions = HashMap::from([("evicted".to_string(), evicted), ("kept".to_string(), kept)]);

    evict_to(&mut sessions, now, 2);

    assert!(evicted_media.is_cancelled());
    assert!(!kept_media.is_cancelled());
}

#[test]
fn a_forgotten_sheet_goes_and_the_cap_drops_the_least_recently_used() {
    let now = rt::now();
    let mut sessions = HashMap::from([
        ("idle".to_string(), session(now - IDLE_LIMIT - Duration::from_secs(1))),
        ("old".to_string(), session(now - Duration::from_secs(60))),
        ("recent".to_string(), session(now - Duration::from_secs(5))),
        ("newest".to_string(), session(now)),
    ]);

    evict_to(&mut sessions, now, 3);

    let mut left: Vec<&str> = sessions.keys().map(String::as_str).collect();
    left.sort_unstable();
    assert_eq!(left, vec!["newest", "recent"]);
}
