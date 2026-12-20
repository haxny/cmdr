//! Tests for the diacritics and case helpers.

use super::text::{pad_numbers, remove_diacritics, sentence_case, strip_trailing_dot, title_case};
use super::tools::{PadNumbers, PadScope};

fn pad(digits: u8, scope: PadScope) -> PadNumbers {
    PadNumbers { digits, scope }
}

#[test]
fn remove_diacritics_strips_latin_marks_and_maps_undecomposed_letters() {
    assert_eq!(remove_diacritics("Zahálka"), "Zahalka");
    assert_eq!(remove_diacritics("Łódź"), "Lodz");
}

#[test]
fn remove_diacritics_leaves_other_scripts_alone() {
    assert_eq!(remove_diacritics("й"), "й");
}

#[test]
fn sentence_case_lowercases_and_uppercases_the_first_letter() {
    assert_eq!(sentence_case("Laik Na Kolobezce"), "Laik na kolobezce");
    assert_eq!(sentence_case("JEFFREY ARCHER"), "Jeffrey archer");
    assert_eq!(sentence_case("ŽLUŤOUČKÝ KŮŇ"), "Žluťoučký kůň");
}

#[test]
fn sentence_case_edge_cases() {
    assert_eq!(sentence_case(""), "");
    assert_eq!(sentence_case("12 opic"), "12 opic");
    assert_eq!(sentence_case("„Ahoj"), "„Ahoj", "first letter, not first char");
}

#[test]
fn title_case_capitalizes_each_space_separated_word() {
    assert_eq!(title_case("jeffrey archer"), "Jeffrey Archer");
    assert_eq!(title_case("JEFFREY  ARCHER"), "Jeffrey  Archer");
}

#[test]
fn pad_numbers_brings_every_number_to_the_same_width_and_leaves_longer_ones() {
    let all = pad(2, PadScope::Field);
    assert_eq!(pad_numbers("Kapitola 1 Sydney - 1", all), "Kapitola 01 Sydney - 01");
    assert_eq!(
        pad_numbers("Kapitola 10 Poprava", all),
        "Kapitola 10 Poprava",
        "10 stays 10"
    );
    assert_eq!(pad_numbers("Kapitola 100", all), "Kapitola 100");
    assert_eq!(pad_numbers("3", pad(3, PadScope::Field)), "003");
    assert_eq!(
        pad_numbers("Kapitola 007", all),
        "Kapitola 007",
        "zeros already there are kept"
    );
}

#[test]
fn pad_numbers_first_touches_only_the_first_number() {
    let first = pad(2, PadScope::First);
    assert_eq!(
        pad_numbers("Kapitola 2 Tasmanie - 1", first),
        "Kapitola 02 Tasmanie - 1"
    );
    assert_eq!(pad_numbers("Bez cisla", first), "Bez cisla");
}

#[test]
fn pad_numbers_leaves_numbers_that_are_part_of_something_else() {
    let all = pad(2, PadScope::Field);
    // Attached to letters, or joined to another number: a model name, a decimal, a time, a date, a fraction.
    assert_eq!(pad_numbers("H2O a mp3 a 5x", all), "H2O a mp3 a 5x");
    assert_eq!(pad_numbers("Verze 3.14", all), "Verze 3.14");
    assert_eq!(pad_numbers("V 9:5, 1/2, 1.5.2026", all), "V 9:5, 1/2, 1.5.2026");
    assert_eq!(
        pad_numbers("Cast 1.", all),
        "Cast 01.",
        "a full stop after a number is not a decimal point"
    );
    assert_eq!(pad_numbers("Cast 1, dil 2", all), "Cast 01, dil 02");
}

#[test]
fn pad_numbers_first_does_not_skip_a_number_it_leaves_alone() {
    // The first number is the model name `H2O`'s 2, which stays: so nothing is padded.
    assert_eq!(pad_numbers("H2O 5", pad(2, PadScope::First)), "H2O 5");
}

#[test]
fn pad_numbers_zero_digits_or_empty_text_is_a_no_op() {
    assert_eq!(pad_numbers("Kapitola 1", pad(0, PadScope::Field)), "Kapitola 1");
    assert_eq!(pad_numbers("", pad(2, PadScope::Field)), "");
}

#[test]
fn strip_trailing_dot_removes_one_closing_full_stop_only() {
    assert_eq!(strip_trailing_dot("Poprava a Birgitta."), "Poprava a Birgitta");
    assert_eq!(strip_trailing_dot("Poprava a Birgitta. "), "Poprava a Birgitta");
    assert_eq!(strip_trailing_dot("Poprava a Birgitta"), "Poprava a Birgitta");
    assert_eq!(
        strip_trailing_dot("A tak dále..."),
        "A tak dále...",
        "an ellipsis is not a full stop"
    );
    assert_eq!(strip_trailing_dot("A tak dále…"), "A tak dále…");
    assert_eq!(strip_trailing_dot("."), ".", "stripping would empty the field");
    assert_eq!(strip_trailing_dot(""), "");
}
