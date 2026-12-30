//! The file names of a stem export: one per track, each distinct, none taken by a bus.

/// The names the bus stems take ("<song> - Reverb.wav", ...).
pub const BUS_STEM_NAMES: [&str; 3] = ["Reverb", "Compressor", "Chorus"];

/// A file name for each of `tracks` (their names, in song order; an empty one becomes
/// "Track N"), which a file system can hold. Two tracks never share a name, and no track
/// takes a bus stem's: a later duplicate gets its track number ("Guitar (track 3)").
/// Names are compared without case, as some file systems do.
pub fn stem_names(tracks: &[String]) -> Vec<String> {
    let mut used: Vec<String> = BUS_STEM_NAMES
        .iter()
        .map(|name| name.to_lowercase())
        .collect();
    let mut names = Vec::with_capacity(tracks.len());
    for (index, name) in tracks.iter().enumerate() {
        let number = index.saturating_add(1);
        let trimmed = name.trim();
        let base = if trimmed.is_empty() {
            format!("Track {number}")
        } else {
            file_name(trimmed)
        };
        let mut chosen = base.clone();
        let mut attempt = 1_usize;
        while used.contains(&chosen.to_lowercase()) {
            chosen = if attempt == 1 {
                format!("{base} (track {number})")
            } else {
                format!("{base} (track {number}, {attempt})")
            };
            attempt = attempt.saturating_add(1);
        }
        used.push(chosen.to_lowercase());
        names.push(chosen);
    }
    names
}

/// A name a file system can hold (no path separators or control characters), or "Track".
fn file_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_control() || "/\\:*?\"<>|".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let cleaned = cleaned.trim().trim_matches('.').to_owned();
    if cleaned.is_empty() {
        "Track".to_owned()
    } else {
        cleaned
    }
}

/// The pattern stems are named after unless the user writes another.
pub const STEM_PATTERN: &str = "{song} - {track}";
/// The words a pattern may have, and what stands in their place.
pub const STEM_PATTERN_WORDS: [(&str, &str); 3] = [
    ("{song}", "the song's file name"),
    ("{track}", "the track's name"),
    ("{number}", "its number, with two digits"),
];

/// What a stem's name is made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StemName<'a> {
    /// The song's file name, without its ending.
    pub song: &'a str,
    /// The track's or bus's name.
    pub track: &'a str,
    /// Its number, counted from 1.
    pub number: usize,
}

impl StemName<'_> {
    /// The name `pattern` gives it, without the file's ending. Anything in the pattern that
    /// is none of [`STEM_PATTERN_WORDS`] stays as it is.
    pub fn with(self, pattern: &str) -> String {
        let number = format!("{:02}", self.number);
        let words = [
            ("{song}", self.song),
            ("{track}", self.track),
            ("{number}", &number),
        ];
        let mut name = String::new();
        let mut rest = pattern;
        // Word by word, so that a track called "{song}" is not filled in again.
        while let Some(at) = rest.find('{') {
            let (before, from) = rest.split_at(at);
            name.push_str(before);
            let word = words.iter().find(|(word, _)| from.starts_with(word));
            let (text, length) = word.map_or(("{", 1), |(word, text)| (*text, word.len()));
            name.push_str(text);
            rest = from.get(length..).unwrap_or_default();
        }
        name.push_str(rest);
        name
    }
}

/// `names` as names a file system can hold, no two alike (compared without case): a later
/// duplicate gets a number, "Guitar (2)".
pub fn distinct_file_names(names: &[String]) -> Vec<String> {
    let mut used: Vec<String> = Vec::with_capacity(names.len());
    names
        .iter()
        .map(|name| {
            let base = file_name(name);
            let mut chosen = base.clone();
            let mut attempt = 2_usize;
            while used.contains(&chosen.to_lowercase()) {
                chosen = format!("{base} ({attempt})");
                attempt = attempt.saturating_add(1);
            }
            used.push(chosen.to_lowercase());
            chosen
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(tracks: &[&str]) -> Vec<String> {
        stem_names(
            &tracks
                .iter()
                .map(|&name| name.to_owned())
                .collect::<Vec<_>>(),
        )
    }

    #[test]
    fn two_tracks_with_one_name_get_two_files() {
        assert_eq!(
            names(&["Guitar", "Bass", "guitar"]),
            ["Guitar", "Bass", "guitar (track 3)"]
        );
    }

    #[test]
    fn a_track_named_like_a_bus_does_not_take_its_file() {
        assert_eq!(
            names(&["Reverb", "Chorus"]),
            ["Reverb (track 1)", "Chorus (track 2)"]
        );
    }

    #[test]
    fn an_empty_or_odd_name_still_gives_a_file() {
        assert_eq!(names(&["", "a/b", "..."]), ["Track 1", "a_b", "Track"]);
    }

    #[test]
    fn a_name_that_happens_to_be_a_suffixed_one_is_still_distinct() {
        assert_eq!(
            names(&["Gtr", "Gtr (track 3)", "Gtr"]),
            ["Gtr", "Gtr (track 3)", "Gtr (track 3, 2)"]
        );
    }

    #[test]
    fn a_pattern_fills_in_its_words_once_and_keeps_the_rest() {
        let name = StemName {
            song: "Night Train",
            track: "{song}",
            number: 3,
        };
        assert_eq!(name.with(STEM_PATTERN), "Night Train - {song}");
        assert_eq!(name.with("{number}_{x}_{"), "03_{x}_{");
        assert_eq!(name.with(""), "");
    }

    #[test]
    fn names_that_come_out_alike_are_told_apart() {
        let names = ["Song", "song", "Song (2)", "a/b", ""].map(str::to_owned);
        assert_eq!(
            distinct_file_names(&names),
            ["Song", "song (2)", "Song (2) (2)", "a_b", "Track"]
        );
    }
}
