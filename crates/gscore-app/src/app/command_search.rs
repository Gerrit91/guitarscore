//! The command palette's search: forgiving matching with the letters to highlight, and the
//! places of a song that `@` lists.

use gscore_model::{BeatPosition, MeasureIndex, Song, TrackIndex};

use super::icons::Icon;
use super::tiles::Face;

/// How a text matches a search.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Match {
    /// The better the match, the smaller.
    pub(super) score: u32,
    /// The matched characters of the label, to highlight.
    pub(super) marks: Vec<usize>,
}

/// Search words in one form: lower case, and `palm_mute` or `palm-mute` like "palm mute".
/// A shortcut ("ctrl+s") or a single sign stays as it is.
pub(super) fn normalize(text: &str) -> String {
    let text = text.trim().to_lowercase();
    if text.contains('+') || text.chars().count() == 1 {
        return text;
    }
    text.replace(['_', '-'], " ")
}

/// Matches every word of `query` (normalized) against `label`, or else `words`: other names,
/// ids and shortcuts, which are found but not highlighted. A word matches where it stands,
/// with letters left out ("plm" in "palm"), or as the first letters of several words.
pub(super) fn find(query: &str, label: &str, words: &str) -> Option<Match> {
    // One lower-case character for each of the label's, so the places stay the same.
    let shown: Vec<char> = label
        .chars()
        .map(|c| match c {
            '_' | '-' | '/' | '(' | ')' => ' ',
            c => c.to_lowercase().next().unwrap_or(c),
        })
        .collect();
    let words = words.to_lowercase();
    if words.split(", ").any(|key| key == query) {
        return Some(Match {
            score: 0,
            marks: Vec::new(),
        });
    }
    // The label's own signs, as they are left out of it above ("Dynamic ff (fortissimo)").
    let query = query.replace(['/', '(', ')'], " ");
    let query = query.trim();
    let words: Vec<char> = words.replace(['_', '-', ','], " ").chars().collect();
    let mut marks = Vec::new();
    let mut score = 0_u32;
    for word in query.split_whitespace() {
        let word: Vec<char> = word.chars().collect();
        let (cost, places) = place(&word, &shown).or_else(|| {
            let (cost, _) = plain(&word, &words)?;
            Some((cost.saturating_add(1), Vec::new()))
        })?;
        score = score.saturating_add(cost);
        marks.extend(places);
    }
    marks.sort_unstable();
    marks.dedup();
    let whole: String = shown.iter().collect();
    let whole = whole.trim_end_matches('\u{2026}').trim();
    let score = if whole == query {
        0
    } else if whole.starts_with(query) {
        1
    } else {
        score.saturating_mul(4).saturating_add(4)
    };
    Some(Match { score, marks })
}

/// Whether a word starts at `at`.
fn starts(text: &[char], at: usize) -> bool {
    text.get(at).is_some_and(|c| c.is_alphanumeric())
        && at
            .checked_sub(1)
            .and_then(|before| text.get(before))
            .is_none_or(|c| !c.is_alphanumeric())
}

/// `word` as it stands in `text`: at the start of a word, else inside one.
fn plain(word: &[char], text: &[char]) -> Option<(u32, Vec<usize>)> {
    let found = |at: &usize| text.get(*at..).is_some_and(|rest| rest.starts_with(word));
    let at_start = (0..text.len()).filter(|&at| starts(text, at)).find(found);
    let (cost, at) = match at_start {
        Some(at) => (0, at),
        // One letter inside a word says nothing.
        None if word.len() > 1 => (2, (0..text.len()).find(found)?),
        None => return None,
    };
    Some((cost, (at..at.saturating_add(word.len())).collect()))
}

/// `word` in a label: as it stands, as first letters, or with letters left out.
fn place(word: &[char], text: &[char]) -> Option<(u32, Vec<usize>)> {
    if let Some(found) = plain(word, text) {
        return Some(found);
    }
    if word.len() < 2 {
        return None;
    }
    let heads: Vec<usize> = (0..text.len()).filter(|&at| starts(text, at)).collect();
    // "pm": palm mute.
    let initials = heads.windows(word.len()).find(|heads| {
        heads
            .iter()
            .zip(word)
            .all(|(&at, letter)| text.get(at) == Some(letter))
    });
    if let Some(initials) = initials {
        return Some((3, initials.to_vec()));
    }
    // "vbrto": the first letter and then others of the same word, in order.
    heads.iter().find_map(|&head| {
        let mut places = Vec::with_capacity(word.len());
        let mut letters = word.iter().peekable();
        let run = text.iter().enumerate().skip(head);
        for (at, letter) in run.take_while(|(_, c)| c.is_alphanumeric()) {
            if letters.peek() == Some(&letter) {
                places.push(at);
                letters.next();
            } else if places.is_empty() {
                return None;
            }
        }
        letters.next().is_none().then_some((4, places))
    })
}

/// A place to go to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Goal {
    Track(usize),
    Bar(usize),
    Beat(BeatPosition),
}

/// The picture before a row.
#[derive(Debug, Clone, Copy)]
pub(super) enum Sign {
    Icon(Icon),
    Face(Face<'static>),
}

/// A place of the song as the palette lists it.
#[derive(Debug, Clone)]
pub(super) struct Landmark {
    pub(super) goal: Goal,
    pub(super) label: String,
    pub(super) detail: String,
    pub(super) sign: Sign,
    /// The heading it stands under.
    pub(super) heading: &'static str,
}

/// Everything in `song` one can go to by name: sections, tracks, tempo and time signature
/// changes, and the texts over beats.
pub(super) fn landmarks(song: &Song) -> Vec<Landmark> {
    let mut found = Vec::new();
    let bar_text = |bar: usize| format!("bar {}", bar.saturating_add(1));
    let bars = song.measure_count();
    let mut add = |goal, label: String, detail: String, sign, heading| {
        found.push(Landmark {
            goal,
            label,
            detail,
            sign,
            heading,
        });
    };
    for bar in 0..bars {
        if let Some(section) = song.section(MeasureIndex::new(bar)) {
            let sign = Sign::Face(Face::Section);
            add(
                Goal::Bar(bar),
                section.title,
                bar_text(bar),
                sign,
                "Sections",
            );
        }
    }
    for (index, track) in song.tracks().enumerate() {
        add(
            Goal::Track(index),
            track.name().to_owned(),
            format!("track {}", index.saturating_add(1)),
            Sign::Icon(Icon::Band),
            "Tracks",
        );
    }
    for bar in 1..bars {
        if let Some(tempo) = song.tempo_change(MeasureIndex::new(bar)) {
            let sign = Sign::Face(Face::Tempo);
            let label = format!("Tempo {tempo}");
            add(Goal::Bar(bar), label, bar_text(bar), sign, "Tempo changes");
        }
    }
    let mut before = None;
    for bar in 0..bars {
        let signature = song
            .track(TrackIndex::new(0))
            .and_then(|track| track.measure(MeasureIndex::new(bar)))
            .and_then(|measure| measure.time_signature().ok())
            .map(|signature| (signature.numerator(), signature.denominator()));
        if let Some((over, under)) = signature
            && before.is_some_and(|before| before != (over, under))
        {
            add(
                Goal::Bar(bar),
                format!("Time {over}/{under}"),
                bar_text(bar),
                Sign::Face(Face::TimeSig),
                "Time signatures",
            );
        }
        before = signature.or(before);
    }
    let every_bar = gscore_edit::Selection::Measures {
        anchor: MeasureIndex::new(0),
        focus: MeasureIndex::new(bars.saturating_sub(1)),
        track: None,
    };
    for at in every_bar.positions(song) {
        let text = song.beat(at).map(|beat| beat.text().trim().to_owned());
        if let Some(text) = text.filter(|text| !text.is_empty()) {
            let place = format!(
                "track {}, {}",
                at.track.get().saturating_add(1),
                bar_text(at.measure.get())
            );
            let sign = Sign::Face(Face::BeatText);
            add(Goal::Beat(at), text, place, sign, "Texts");
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn score(query: &str, label: &str, words: &str) -> Option<u32> {
        find(&normalize(query), label, words).map(|found| found.score)
    }

    #[test]
    fn a_search_forgives_and_marks_what_it_found() {
        let marked = |query: &str, label: &str| {
            let chars: Vec<char> = label.chars().collect();
            find(&normalize(query), label, "")
                .map(|found| found.marks.iter().map(|&at| chars[at]).collect::<String>())
        };
        assert_eq!(marked("plm mt", "Palm mute").as_deref(), Some("Plmmt"));
        assert_eq!(marked("pm", "Palm mute").as_deref(), Some("Pm"));
        assert_eq!(
            marked("palm_mute", "Palm mute").as_deref(),
            Some("Palmmute")
        );
        assert_eq!(marked("vbrto", "Wide vibrato").as_deref(), Some("vbrto"));
        assert_eq!(marked("übung", "Kleine Übung").as_deref(), Some("Übung"));
        assert_eq!(
            marked("mute palm", "Palm mute").as_deref(),
            Some("Palmmute")
        );
        assert!(score("Dynamic ff (fortissimo)", "Dynamic ff (fortissimo)", "") <= Some(1));
        assert!(score("play/pause", "Play/pause", "") <= Some(1));
        assert_eq!(marked("xyz", "Palm mute"), None);
        assert_eq!(marked("m", "Tempo"), None);
        assert_eq!(marked("tto", "Tremolo to"), None);
    }

    #[test]
    fn better_matches_come_first() {
        let exact = score("rest", "Rest", "").unwrap();
        let start = score("rest", "Rest of the bar", "").unwrap();
        let word = score("rest", "Enter rest", "").unwrap();
        let inside = score("rest", "Forest", "").unwrap();
        let other = score("rest", "Silence", "rest").unwrap();
        assert!(exact < start && start < word && word < inside);
        assert_eq!(other, 0, "another name in full");
        assert_eq!(score("ctrl+s", "Save", "ctrl+s, f2"), Some(0));
        assert!(score("hair", "Crescendo", "toggle_crescendo hairpin").is_some());
    }
}
