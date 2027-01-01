#![allow(clippy::unwrap_used)]

use super::*;

fn prints(bars: &str) -> Vec<Option<u32>> {
    bars.chars().map(|bar| Some(u32::from(bar))).collect()
}

fn aligned(old: &str, new: &str) -> String {
    same_bars(&prints(old), &prints(new))
        .into_iter()
        .map(|bar| {
            bar.map_or('-', |bar| {
                char::from_digit(u32::try_from(bar).unwrap(), 36).unwrap()
            })
        })
        .collect()
}

#[test]
fn bars_are_found_again_after_changes_in_another_program() {
    // Nothing changed; one bar changed among equal ones.
    assert_eq!(aligned("aabca", "aabca"), "01234");
    assert_eq!(aligned("aaaaa", "aaxaa"), "01-34");
    // Bars put in at the start, in the middle, at the end; taken out.
    assert_eq!(aligned("abc", "xyabc"), "234");
    assert_eq!(aligned("abcd", "abxcd"), "0134");
    assert_eq!(aligned("abc", "abcxx"), "012");
    assert_eq!(aligned("abcd", "acd"), "0-12");
    // Two changes around a riff: found by the one bar that is there once.
    assert_eq!(aligned("arrbrrc", "xarrbrryz"), "123456-");
    // Only equal bars left between two changes: nobody can say which is which.
    assert_eq!(aligned("arrb", "xrrry"), "----");
    assert_eq!(aligned("abc", ""), "---");
    assert_eq!(aligned("", "abc"), "");
}

#[test]
fn the_message_names_bars_and_tracks() {
    let back = PutBack {
        bars: vec![11, 13],
        tracks: vec!["Lead".to_owned()],
        highlights: Vec::new(),
    };
    assert_eq!(
        back.message().unwrap(),
        "Moved marks in bars 12 and 14 were put back, because the notes there have changed. \
         Moved marks of “Lead” were put back, because the track was not found."
    );
    let many = PutBack {
        bars: (0..10).collect(),
        tracks: Vec::new(),
        highlights: vec![4],
    };
    assert!(
        many.message()
            .unwrap()
            .ends_with("Highlights in bar 5 were removed, because the notes there have changed.")
    );
    assert!(many.message().unwrap().contains("7, 8 and 2 more were"));
}
