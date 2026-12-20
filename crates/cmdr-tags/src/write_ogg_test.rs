//! `write_tags` round trips for the Ogg family (Vorbis and Opus), and the refusal of a format the writer doesn't handle.

use std::fs::File;
use std::path::Path;

use lofty::file::AudioFile;
use lofty::ogg::tag::VorbisComments;
use lofty::ogg::{OggPictureStorage, OpusFile, VorbisFile};

use crate::model::{FileTags, TagError};
use crate::test_files::*;
use crate::write::write_tags;
use crate::write_test::{MUSIC, every_field, jpeg, parse_options, read, write};

fn ogg_family_round_trip(path: &Path) {
    let tags = FileTags {
        cover: Some(jpeg(80, 0x77)),
        ..every_field()
    };

    write(path, &tags, &MUSIC);

    assert_eq!(read(path), tags);
}

#[test]
fn ogg_vorbis_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let path = write_ogg_vorbis(dir.path(), "a.ogg", VorbisComments::new(), 30);
    ogg_family_round_trip(&path);
    let file = VorbisFile::read_from(&mut File::open(&path).unwrap(), parse_options()).unwrap();
    assert_eq!(file.vorbis_comments().get_all("ARTIST").collect::<Vec<_>>(), ["A", "B"]);
    assert_eq!(file.vorbis_comments().pictures().len(), 1);
}

#[test]
fn opus_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let path = write_opus(dir.path(), "a.opus", VorbisComments::new(), 30);
    ogg_family_round_trip(&path);
    let file = OpusFile::read_from(&mut File::open(&path).unwrap(), parse_options()).unwrap();
    assert_eq!(
        file.vorbis_comments().get_all("GENRE").collect::<Vec<_>>(),
        ["audiokniha", "thriller"]
    );
    assert_eq!(file.vorbis_comments().pictures().len(), 1);
}

#[test]
fn unsupported_format_is_not_supported() {
    let dir = tempfile::tempdir().unwrap();
    let path = write_bytes(dir.path(), "a.wav", vec![0; 10]);
    assert_eq!(write_tags(&path, &every_field(), &MUSIC), Err(TagError::NotSupported));
}
