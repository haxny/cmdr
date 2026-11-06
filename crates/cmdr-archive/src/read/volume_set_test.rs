//! Naming and part-gathering rules for multi-volume RAR sets.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use super::*;

fn names(naming: &RarSetNaming, count: usize) -> Vec<String> {
    (0..count).filter_map(|i| naming.part_name(i)).collect()
}

#[test]
fn new_style_names_keep_the_entered_width_and_spelling() {
    let naming = RarSetNaming::from_file_name("movie.part02.rar").expect("a set name");
    assert_eq!(naming.entered_index(), 1);
    assert_eq!(
        names(&naming, 3),
        ["movie.part01.rar", "movie.part02.rar", "movie.part03.rar"]
    );

    let upper = RarSetNaming::from_file_name("Movie.Part1.RAR").expect("a set name");
    assert_eq!(names(&upper, 2), ["Movie.Part1.RAR", "Movie.Part2.RAR"]);
}

#[test]
fn old_style_names_run_r00_to_r99_then_s00() {
    let naming = RarSetNaming::from_file_name("backup.rar").expect("a rar name");
    assert_eq!(naming.entered_index(), 0);
    assert_eq!(names(&naming, 3), ["backup.rar", "backup.r00", "backup.r01"]);
    assert_eq!(naming.part_name(100).as_deref(), Some("backup.r99"));
    assert_eq!(naming.part_name(101).as_deref(), Some("backup.s00"));
    // `.z99` is the last name the style has.
    assert_eq!(naming.part_name(900).as_deref(), Some("backup.z99"));
    assert_eq!(naming.part_name(901), None);

    let upper = RarSetNaming::from_file_name("BACKUP.RAR").expect("a rar name");
    assert_eq!(upper.part_name(1).as_deref(), Some("BACKUP.R00"));
}

#[test]
fn non_rar_and_degenerate_names_are_not_sets() {
    for name in ["a.zip", "rar", ".rar", "x.part0.rar"] {
        let naming = RarSetNaming::from_file_name(name);
        assert!(
            naming.is_none() || naming.as_ref().is_some_and(|n| n.entered_index() == 0),
            "{name}: {naming:?}"
        );
    }
    assert!(RarSetNaming::from_file_name(".rar").is_none());
    // `part0` isn't a part number, so the name is an old-style plain archive.
    let zero = RarSetNaming::from_file_name("x.part0.rar").expect("a rar name");
    assert_eq!(zero.part_name(1).as_deref(), Some("x.part0.r00"));
    // A multibyte name never panics on the suffix slice.
    assert!(RarSetNaming::from_file_name("žluťoučký.part1.rar").is_some());
    assert!(RarSetNaming::from_file_name("ž").is_none());
}

fn plan(path: &str, format: ArchiveFormat, existing: &[&str]) -> Option<Vec<PathBuf>> {
    let existing: HashSet<PathBuf> = existing.iter().map(PathBuf::from).collect();
    match plan_parts(Path::new(path), format, |p| Ok(existing.contains(p))) {
        SetPlan::Single => None,
        SetPlan::Set(parts) => Some(parts),
    }
}

#[test]
fn a_set_gathers_from_part_one_until_the_first_gap() {
    let all = ["/d/s.part1.rar", "/d/s.part2.rar", "/d/s.part3.rar", "/d/s.part5.rar"];
    let expected: Vec<PathBuf> = all[..3].iter().map(PathBuf::from).collect();
    assert_eq!(plan("/d/s.part1.rar", ArchiveFormat::Rar, &all), Some(expected.clone()));
    // Entering a later part browses the whole set from part 1.
    assert_eq!(plan("/d/s.part3.rar", ArchiveFormat::Rar, &all), Some(expected));
}

#[test]
fn a_lone_part_one_is_still_a_set_but_a_lone_plain_rar_is_not() {
    assert_eq!(
        plan("/d/s.part1.rar", ArchiveFormat::Rar, &["/d/s.part1.rar"]),
        Some(vec![PathBuf::from("/d/s.part1.rar")])
    );
    assert_eq!(plan("/d/plain.rar", ArchiveFormat::Rar, &["/d/plain.rar"]), None);
    assert_eq!(
        plan(
            "/d/old.rar",
            ArchiveFormat::Rar,
            &["/d/old.rar", "/d/old.r00", "/d/old.r01"]
        ),
        Some(vec![
            PathBuf::from("/d/old.rar"),
            PathBuf::from("/d/old.r00"),
            PathBuf::from("/d/old.r01")
        ])
    );
}

#[test]
fn a_later_part_without_part_one_opens_alone_and_other_formats_never_gather() {
    assert_eq!(plan("/d/s.part2.rar", ArchiveFormat::Rar, &["/d/s.part2.rar"]), None);
    assert_eq!(
        plan(
            "/d/s.part1.rar",
            ArchiveFormat::Zip,
            &["/d/s.part1.rar", "/d/s.part2.rar"]
        ),
        None
    );
}

#[test]
fn a_probe_that_errors_means_the_part_is_absent_not_a_failed_open() {
    for kind in [io::ErrorKind::PermissionDenied, io::ErrorKind::TimedOut] {
        let plan = plan_parts(Path::new("/d/x.rar"), ArchiveFormat::Rar, |_| {
            Err(io::Error::from(kind))
        });
        assert!(matches!(plan, SetPlan::Single), "{kind:?}");
    }
}

#[test]
fn a_probe_error_after_some_parts_ends_the_walk_with_the_parts_found() {
    let plan = plan_parts(Path::new("/d/x.part1.rar"), ArchiveFormat::Rar, |p| {
        if p == Path::new("/d/x.part1.rar") {
            Ok(true)
        } else {
            Err(io::Error::from(io::ErrorKind::TimedOut))
        }
    });
    // A lone first part is still a (one-part) set, and only the found part is in it.
    assert!(matches!(plan, SetPlan::Set(ref parts) if parts.len() == 1));
}
