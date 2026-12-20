use super::*;
use crate::test_fixtures::{Lengths, cms_wrapping, definite, indefinite};

const ALL_STYLES: [Lengths; 3] = [Lengths::Definite, Lengths::Indefinite, Lengths::ChunkedIndefinite];
const OID_SIGNED_DATA: [u8; 9] = [0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x07, 0x02];
const OID_DATA: [u8; 9] = [0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x07, 0x01];

/// A ContentInfo(signedData) around the given encapContentInfo body and extra SignedData fields.
fn container(signed_data_body: &[u8]) -> Vec<u8> {
    let signed_data = definite(0x30, signed_data_body);
    definite(
        0x30,
        &[definite(0x06, &OID_SIGNED_DATA), definite(0xa0, &signed_data)].concat(),
    )
}

#[test]
fn extracts_the_content_whatever_the_length_encoding() {
    for style in ALL_STYLES {
        let wrapped = cms_wrapping(b"<x>hello</x>", style);
        assert_eq!(extract_econtent(&wrapped).unwrap(), b"<x>hello</x>", "{style:?}");
    }
}

#[test]
fn a_long_form_length_and_many_chunks_round_trip() {
    let payload: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
    for style in ALL_STYLES {
        let wrapped = cms_wrapping(&payload, style);
        assert_eq!(extract_econtent(&wrapped).unwrap(), payload, "{style:?}");
    }
}

#[test]
fn every_truncation_is_a_typed_error_never_a_panic() {
    for style in ALL_STYLES {
        let wrapped = cms_wrapping(b"<x>hello</x>", style);
        for cut in 0..wrapped.len() {
            assert!(
                extract_econtent(&wrapped[..cut]).is_err(),
                "{style:?} cut at {cut} of {}",
                wrapped.len()
            );
        }
    }
}

#[test]
fn an_empty_input_is_truncated() {
    assert_eq!(extract_econtent(&[]), Err(ZfoError::Truncated));
}

#[test]
fn a_huge_claimed_length_is_refused_before_anything_is_allocated() {
    assert_eq!(
        extract_econtent(&[0x30, 0x84, 0xff, 0xff, 0xff, 0xff]),
        Err(ZfoError::Truncated)
    );
    let mut eight = vec![0x30, 0x88];
    eight.extend([0xff; 8]);
    assert_eq!(extract_econtent(&eight), Err(ZfoError::Truncated));
    let mut nine = vec![0x30, 0x89];
    nine.extend([1; 9]);
    assert!(matches!(extract_econtent(&nine), Err(ZfoError::Malformed(_))));
}

#[test]
fn a_nesting_bomb_in_a_skipped_field_is_too_deep_not_a_stack_overflow() {
    let mut bomb = Vec::new();
    for _ in 0..200_000 {
        bomb.extend([0x30, 0x80]);
    }
    let digest = [vec![0x31, 0x80], bomb].concat();
    let input = container(&[definite(0x02, &[1]), digest].concat());
    assert_eq!(extract_econtent(&input), Err(ZfoError::TooDeep));
}

#[test]
fn a_nesting_bomb_in_the_content_is_too_deep() {
    let mut nested = Vec::new();
    for _ in 0..100_000 {
        nested.extend([0x24, 0x80]);
    }
    let encap = definite(0x30, &[definite(0x06, &OID_DATA), indefinite(0xa0, &nested)].concat());
    let input = container(&[definite(0x02, &[1]), definite(0x31, &[]), encap].concat());
    assert_eq!(extract_econtent(&input), Err(ZfoError::TooDeep));
}

#[test]
fn another_content_type_is_not_signed_data() {
    let input = definite(
        0x30,
        &[definite(0x06, &OID_DATA), definite(0xa0, &definite(0x04, b"x"))].concat(),
    );
    assert_eq!(extract_econtent(&input), Err(ZfoError::NotSignedData));
    assert!(extract_econtent(b"<?xml version=\"1.0\"?><a/>").is_err());
}

#[test]
fn a_container_without_embedded_content_has_no_content() {
    let encap = definite(0x30, &definite(0x06, &OID_DATA));
    let input = container(&[definite(0x02, &[1]), definite(0x31, &[]), encap].concat());
    assert_eq!(extract_econtent(&input), Err(ZfoError::NoContent));
}

#[test]
fn an_indefinite_primitive_is_malformed() {
    let content = indefinite(0xa0, &[0x04, 0x80, b'x', 0, 0]);
    let encap = definite(0x30, &[definite(0x06, &OID_DATA), content].concat());
    let input = container(&[definite(0x02, &[1]), definite(0x31, &[]), encap].concat());
    assert!(matches!(extract_econtent(&input), Err(ZfoError::Malformed(_))));
}

#[test]
fn the_sniffer_accepts_every_style_and_nothing_else() {
    for style in ALL_STYLES {
        let wrapped = cms_wrapping(b"<x/>", style);
        assert!(looks_like_cms(&wrapped[..wrapped.len().min(512)]), "{style:?}");
    }
    assert!(!looks_like_cms(b""));
    assert!(!looks_like_cms(b"PK\x03\x04 a zip"));
    assert!(!looks_like_cms(b"%PDF-1.7"));
    assert!(!looks_like_cms(b"<?xml version=\"1.0\"?>"));
    assert!(!looks_like_cms(&[0x30]));
}
