use super::*;
use std::hash::{BuildHasher, RandomState};

const HEX: &str = "0123456789abcdef00ff10a0b0c0d0e0";

#[test]
fn every_md5_text_reads_back_exactly() {
    let upper = HEX.to_uppercase();
    let long = format!("{HEX}0");
    for (text, kept_as_bytes) in [(HEX, true), (&upper, false), ("", false), ("md5-a", false), (&HEX[1..], false), (&long, false), ("0123456789abcdef00ff10a0b0c0d0eg", false), ("éééééééééééééééé", false)] {
        let m = Md5::from(text);
        assert_eq!(matches!(m.0, Kept::Hex(_)), kept_as_bytes, "{text}");
        assert_eq!(m.to_string(), text);
        assert_eq!(format!("{m:?}"), format!("{text:?}"));
        assert!(m == *text);
        assert_eq!(m.is_empty(), text.is_empty());
    }
}

#[test]
fn md5s_are_equal_as_their_texts_are_and_share_a_key_in_either_case() {
    let (low, up, other) = (Md5::from(HEX), Md5::from(HEX.to_uppercase()), Md5::from("md5-a"));
    let s = RandomState::new();
    assert_eq!((&low, s.hash_one(&low)), (&Md5::from(HEX.to_string()), s.hash_one(Md5::from(HEX))));
    assert!(low != up && low != other && low != *HEX.to_uppercase().as_str());
    assert_eq!(low.key().map(u128::from_be_bytes), u128::from_str_radix(HEX, 16).ok());
    assert_eq!(low.key(), up.key());
    assert_eq!(other.key(), None);
    assert_eq!(Md5::from("+123456789abcdef00ff10a0b0c0d0e0").key(), None);
}

/// The library lists tens of thousands of these.
#[test]
fn a_row_stays_small() {
    assert!(size_of::<Option<Md5>>() <= 24, "{}", size_of::<Option<Md5>>());
    assert!(size_of::<SongRow>() <= 184, "{}", size_of::<SongRow>());
}
