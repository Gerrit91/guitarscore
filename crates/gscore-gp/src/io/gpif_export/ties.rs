//! Which notes a tie starts from and a hammer-on or pull-off lands on. The model marks only
//! the tied (second) note and the hammered-from (first) one; Guitar Pro marks both ends
//! (`<Tie origin="true">`, `HopoDestination`), and strikes a tied note anew without its
//! origin.

use std::collections::HashSet;

use super::*;
use crate::model::UnmarkedEnd;

/// A note's place on a staff: its measure, voice, beat (counted in the voice's own beats,
/// placeholders included) and index in the beat.
type Place = (usize, usize, usize, usize);

/// A tie or a hammer-on/pull-off, from one note to the next.
struct Link {
    tie: bool,
    from: Place,
    to: Place,
}

/// Goes over one staff's links, with the notes at both ends.
///
/// GuitarScore fix: a link goes to the voice's next beat only, also across a bar line, as
/// in every file Guitar Pro saved (a note held longer is tied beat by beat); a beat without
/// the string, a rest or a bar without the voice ends it. The writer used to look further
/// back and marked notes that no tie or hammer-on reached.
///
/// A grace beat is a beat of its own for a note it has: a hammer-on goes to it and on from
/// it, and a tie starts from it when it has the tied note's fret too. Else it is passed over.
fn for_each_link(measures: &[Measure], mut found: impl FnMut(Link, &Note, &Note)) {
    let voices = measures.iter().map(|m| m.voices.len()).max().unwrap_or(0);
    for v_idx in 0..voices {
        // The notes of the last beat, and of the grace beats after it.
        let mut before: Vec<(Place, &Note)> = Vec::new();
        let mut graces: Vec<(Place, &Note)> = Vec::new();
        for (m_idx, measure) in measures.iter().enumerate() {
            let beats = measure
                .voices
                .get(v_idx)
                .map_or(&[][..], |voice| voice.beats.as_slice());
            if beats.iter().all(|beat| beat.status == BeatStatus::Empty) {
                before.clear();
                graces.clear();
                continue;
            }
            for (b_idx, beat) in beats.iter().enumerate() {
                match beat.status {
                    BeatStatus::Empty => continue,
                    BeatStatus::Rest => {
                        before.clear();
                        graces.clear();
                        continue;
                    }
                    BeatStatus::Normal => {}
                }
                let here: Vec<(Place, &Note)> = beat
                    .notes
                    .iter()
                    .enumerate()
                    .map(|(index, note)| ((m_idx, v_idx, b_idx, index), note))
                    .collect();
                for &(to, note) in &here {
                    let on_string = |(_, other): &&(Place, &Note)| other.string == note.string;
                    let held = |(_, other): &&(Place, &Note)| {
                        other.string == note.string && other.value == note.value
                    };
                    if note.kind == NoteType::Tie
                        && let Some(&(from, origin)) = graces
                            .iter()
                            .rev()
                            .find(held)
                            .or_else(|| before.iter().find(held))
                            .or_else(|| before.iter().find(on_string))
                    {
                        let tie = true;
                        found(Link { tie, from, to }, origin, note);
                    }
                    if let Some(&(from, origin)) = graces
                        .iter()
                        .rev()
                        .find(on_string)
                        .or_else(|| before.iter().find(on_string))
                        && origin.effect.hammer
                    {
                        let tie = false;
                        found(Link { tie, from, to }, origin, note);
                    }
                }
                if beat.grace {
                    graces.extend(here);
                } else {
                    before = here;
                    graces.clear();
                }
            }
        }
    }
}

/// The far ends of one staff's links that a save marks.
pub(super) struct LinkMarks {
    /// The notes a tie starts from.
    ties: HashSet<Place>,
    /// The notes a hammer-on or pull-off lands on.
    hopos: HashSet<Place>,
}

impl LinkMarks {
    /// Finds them; an end the file left unmarked stays so (see [`UnmarkedEnd`]).
    pub(super) fn of(measures: &[Measure]) -> Self {
        let mut marks = LinkMarks {
            ties: HashSet::new(),
            hopos: HashSet::new(),
        };
        for_each_link(measures, |link, origin, next| {
            if link.tie {
                if !origin.leaves_tie_unmarked(next) {
                    marks.ties.insert(link.from);
                }
            } else if !origin.leaves_hammer_unmarked(next) {
                marks.hopos.insert(link.to);
            }
        });
        marks
    }

    /// Whether a tie starts from the note at `place`.
    pub(super) fn tie_starts(&self, place: Place) -> bool {
        self.ties.contains(&place)
    }

    /// Whether a hammer-on or pull-off lands on the note at `place`.
    pub(super) fn hopo_lands(&self, place: Place) -> bool {
        self.hopos.contains(&place)
    }
}

/// GuitarScore fix: remembers on the notes just read which ends of their ties and hammer-ons
/// the file does not mark, so a save does not add marks the file never had.
///
/// A file that marks no such end at all is not Guitar Pro's but an early GuitarScore's,
/// which wrote only the ends the model has: its marks are completed by the next save.
pub(crate) fn keep_unmarked_ends(tracks: &mut [Track]) {
    let marks_any = |has: fn(&Note) -> bool| {
        tracks
            .iter()
            .flat_map(Track::all_measures)
            .flat_map(|measure| &measure.voices)
            .flat_map(|voice| &voice.beats)
            .flat_map(|beat| &beat.notes)
            .any(has)
    };
    let ties = marks_any(|note| note.tie_origin);
    let hopos = marks_any(|note| note.hopo_destination);
    for staff in tracks.iter_mut().flat_map(Track::staves_mut) {
        let mut unmarked: Vec<(Link, UnmarkedEnd)> = Vec::new();
        for_each_link(staff.measures, |link, origin, next| {
            let left_out = if link.tie {
                ties && !origin.tie_origin
            } else {
                hopos && !next.hopo_destination
            };
            if left_out {
                unmarked.push((link, UnmarkedEnd::between(origin, next)));
            }
        });
        for (link, end) in unmarked {
            let (measure, voice, beat, index) = link.from;
            let Some(note) = staff
                .measures
                .get_mut(measure)
                .and_then(|measure| measure.voices.get_mut(voice))
                .and_then(|voice| voice.beats.get_mut(beat))
                .and_then(|beat| beat.notes.get_mut(index))
            else {
                continue;
            };
            if link.tie {
                note.tie_unmarked = Some(end);
            } else {
                note.effect.hammer_unmarked = Some(end);
            }
        }
        let read = staff.measures.iter_mut().flat_map(|m| &mut m.voices);
        for note in read
            .flat_map(|voice| &mut voice.beats)
            .flat_map(|beat| &mut beat.notes)
        {
            note.hopo_destination = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(string: i8, kind: NoteType) -> Note {
        Note {
            string,
            kind,
            ..Note::default()
        }
    }

    fn beat(notes: Vec<Note>) -> Beat {
        Beat {
            status: BeatStatus::Normal,
            notes,
            ..Beat::default()
        }
    }

    fn measure(beats: Vec<Beat>) -> Measure {
        Measure {
            voices: vec![Voice {
                beats,
                ..Voice::default()
            }],
            ..Measure::default()
        }
    }

    #[test]
    fn a_tie_across_two_bar_lines_starts_once_and_runs_through_the_middle() {
        let measures = vec![
            measure(vec![beat(vec![note(6, NoteType::Normal)])]),
            measure(vec![beat(vec![note(6, NoteType::Tie)])]),
            measure(vec![beat(vec![note(6, NoteType::Tie)])]),
        ];
        let marks = LinkMarks::of(&measures);
        assert!(marks.tie_starts((0, 0, 0, 0)));
        assert!(marks.tie_starts((1, 0, 0, 0)));
        assert!(!marks.tie_starts((2, 0, 0, 0)));
    }

    #[test]
    fn only_the_tied_string_of_a_chord_starts_a_tie() {
        let measures = vec![measure(vec![
            beat(vec![note(5, NoteType::Normal), note(6, NoteType::Normal)]),
            beat(vec![note(6, NoteType::Tie)]),
        ])];
        let marks = LinkMarks::of(&measures);
        assert!(marks.tie_starts((0, 0, 0, 1)));
        assert!(!marks.tie_starts((0, 0, 0, 0)));
    }

    #[test]
    fn a_rest_ends_what_a_tie_could_continue() {
        let mut rest = beat(Vec::new());
        rest.status = BeatStatus::Rest;
        let measures = vec![measure(vec![
            beat(vec![note(6, NoteType::Normal)]),
            rest,
            beat(vec![note(6, NoteType::Tie)]),
        ])];
        assert!(!LinkMarks::of(&measures).tie_starts((0, 0, 0, 0)));
    }

    /// A note tied over two bar lines, written as Guitar Pro writes it: origin on the first
    /// note, both on the middle one, destination on the last. Only the destinations used to
    /// be written, so Guitar Pro struck every tied note again.
    #[test]
    fn a_saved_tie_marks_both_ends_and_reads_back() {
        use super::super::SongGpifExportOps;
        let mut song = Song::default();
        song.tracks.push(Default::default());
        for (index, kind) in [NoteType::Normal, NoteType::Tie, NoteType::Tie]
            .into_iter()
            .enumerate()
        {
            song.measure_headers.push(MeasureHeader {
                number: u16::try_from(index + 1).unwrap(),
                ..Default::default()
            });
            let mut bar = measure(vec![beat(vec![note(6, kind)])]);
            bar.header_index = index;
            song.tracks[0].measures.push(bar);
        }

        let xml = song.write_gpif_xml().expect("written");
        let ties: Vec<&str> = xml
            .match_indices("<Tie ")
            .filter_map(|(at, _)| Some(&xml[at..at + xml[at..].find("/>")? + 2]))
            .collect();
        assert_eq!(
            ties,
            [
                "<Tie origin=\"true\" destination=\"false\" />",
                "<Tie origin=\"true\" destination=\"true\" />",
                "<Tie origin=\"false\" destination=\"true\" />",
            ]
        );

        let mut reread = Song::default();
        reread
            .read_gp(&song.write_gp().expect("written"))
            .expect("read back");
        let kinds: Vec<NoteType> = reread.tracks[0]
            .measures
            .iter()
            .map(|m| m.voices[0].beats[0].notes[0].kind.clone())
            .collect();
        assert_eq!(kinds, [NoteType::Normal, NoteType::Tie, NoteType::Tie]);
    }

    /// A note of `fret` whose hammer-on or pull-off goes to the next one.
    fn hammered(string: i8, fret: i16) -> Note {
        let mut from = note(string, NoteType::Normal);
        from.value = fret;
        from.effect.hammer = true;
        from
    }

    fn at_fret(string: i8, fret: i16, kind: NoteType) -> Note {
        let mut out = note(string, kind);
        out.value = fret;
        out
    }

    fn grace(notes: Vec<Note>) -> Beat {
        let mut out = beat(notes);
        out.grace = true;
        out
    }

    /// Guitar Pro ties and hammers to the voice's next beat only: the writer used to mark
    /// the last note on the string however many beats lay between.
    #[test]
    fn a_beat_without_the_string_ends_a_tie_and_a_hammer_on() {
        let across = |first: Note, last: Note| {
            let between = beat(vec![at_fret(4, 7, NoteType::Normal)]);
            LinkMarks::of(&[measure(vec![beat(vec![first]), between, beat(vec![last])])])
        };
        let tied = across(
            at_fret(5, 6, NoteType::Normal),
            at_fret(5, 6, NoteType::Tie),
        );
        assert!(tied.ties.is_empty());
        let hopo = across(hammered(5, 6), at_fret(5, 8, NoteType::Normal));
        assert!(hopo.hopos.is_empty());
    }

    #[test]
    fn a_bar_without_the_voice_ends_a_tie_and_a_hammer_on() {
        let measures = vec![
            measure(vec![beat(vec![hammered(5, 6)])]),
            measure(vec![Beat::default()]),
            measure(vec![beat(vec![at_fret(5, 6, NoteType::Tie)])]),
        ];
        let marks = LinkMarks::of(&measures);
        assert!(marks.ties.is_empty() && marks.hopos.is_empty());
    }

    /// A tie starts from the grace note before it when that is the same note (Guitar Pro
    /// marks the grace note, not the note before); a grace note of another fret or string
    /// is passed over.
    #[test]
    fn a_tie_starts_from_a_grace_note_of_its_own_fret() {
        let with_grace = |string: i8, fret: i16| {
            LinkMarks::of(&[measure(vec![
                beat(vec![at_fret(5, 6, NoteType::Normal)]),
                grace(vec![at_fret(string, fret, NoteType::Normal)]),
                beat(vec![at_fret(5, 6, NoteType::Tie)]),
            ])])
        };
        assert_eq!(with_grace(5, 6).ties, HashSet::from([(0, 0, 1, 0)]));
        assert_eq!(with_grace(5, 4).ties, HashSet::from([(0, 0, 0, 0)]));
        assert_eq!(with_grace(4, 6).ties, HashSet::from([(0, 0, 0, 0)]));
    }

    #[test]
    fn a_hammer_on_goes_to_a_grace_note_and_on_from_it() {
        let marks = LinkMarks::of(&[measure(vec![
            beat(vec![hammered(5, 6)]),
            grace(vec![hammered(5, 7)]),
            beat(vec![at_fret(5, 9, NoteType::Normal)]),
        ])]);
        assert_eq!(marks.hopos, HashSet::from([(0, 0, 1, 0), (0, 0, 2, 0)]));
    }

    /// One bar: a marked tie and hammer-on, then a tie and a hammer-on whose far ends the
    /// file does not mark.
    fn half_marked() -> Song {
        let mut song = Song::default();
        song.tracks.push(Default::default());
        song.measure_headers.push(MeasureHeader::default());
        song.tracks[0].measures.push(measure(vec![
            beat(vec![at_fret(1, 1, NoteType::Normal)]),
            beat(vec![at_fret(1, 1, NoteType::Tie)]),
            beat(vec![hammered(1, 1)]),
            beat(vec![at_fret(1, 2, NoteType::Normal)]),
            beat(vec![at_fret(2, 5, NoteType::Normal)]),
            beat(vec![at_fret(2, 5, NoteType::Tie)]),
            beat(vec![hammered(3, 8)]),
            beat(vec![at_fret(3, 8, NoteType::Normal)]),
        ]));
        let xml = write(&song);
        assert_eq!(
            marks(&xml),
            ["O.", ".D", "h.", ".l", "O.", ".D", "h.", ".l"]
        );
        // Take the far ends of the second tie and hammer-on out, as in the files.
        let tie = "<Tie origin=\"true\" destination=\"false\" />";
        let lands = "<Property name=\"HopoDestination\"><Enable /></Property>";
        let mut xml = xml;
        for mark in [tie, lands] {
            let at = xml.rfind(mark).unwrap();
            xml.replace_range(at..at.saturating_add(mark.len()), "");
        }
        assert_eq!(marks(&xml), ["O.", ".D", "h.", ".l", "", ".D", "h.", ""]);
        read(&xml)
    }

    fn write(song: &Song) -> String {
        use super::super::SongGpifExportOps;
        song.write_gpif_xml().unwrap()
    }

    fn read(xml: &str) -> Song {
        let mut song = Song::default();
        song.read_gpif_xml(xml).unwrap();
        song
    }

    /// Each note's marks: tie origin (O) and destination (D), hammer-on origin (h) and
    /// where one lands (l).
    fn marks(xml: &str) -> Vec<String> {
        let has = |note: &str, what: &str, mark: char| note.contains(what).then_some(mark);
        xml.split("<Note id=")
            .skip(1)
            .map(|note| {
                let mut out: String = [
                    has(note, "Tie origin=\"true\"", 'O'),
                    has(note, "name=\"HopoOrigin\"", 'h'),
                ]
                .into_iter()
                .flatten()
                .collect();
                let ends = has(note, "destination=\"true\"", 'D');
                let ends = ends.or(has(note, "name=\"HopoDestination\"", 'l'));
                match (out.is_empty(), ends) {
                    (true, None) => {}
                    (true, Some(end)) => out = format!(".{end}"),
                    (false, end) => out.push(end.unwrap_or('.')),
                }
                out
            })
            .collect()
    }

    fn notes(song: &mut Song) -> Vec<&mut Note> {
        let beats = &mut song.tracks[0].measures[0].voices[0].beats;
        beats.iter_mut().flat_map(|beat| &mut beat.notes).collect()
    }

    /// Ends the file leaves unmarked stay unmarked over any number of saves; the saved file
    /// used to get marks it never had.
    #[test]
    fn ends_the_file_leaves_unmarked_stay_so() {
        let first = write(&half_marked());
        assert_eq!(marks(&first), ["O.", ".D", "h.", ".l", "", ".D", "h.", ""]);
        assert_eq!(marks(&write(&read(&first))), marks(&first));
    }

    /// A tie or hammer-on that is not the file's any more is marked at both ends.
    #[test]
    fn a_link_changed_after_reading_is_marked_at_both_ends() {
        let whole = ["O.", ".D", "h.", ".l", "O.", ".D", "h.", ".l"];
        // Other frets at the far or the near end.
        for (tied, hammered) in [(5, 7), (4, 6)] {
            let mut song = half_marked();
            let mut notes = notes(&mut song);
            notes[tied].value = 7;
            notes[hammered].value = 10;
            assert_eq!(marks(&write(&song)), whole);
        }
        // Tied anew by the user (a tie action leaves its number), hammered anew (which
        // forgets the exception, as `NoteEffect::Hammer` does in gscore-model).
        let mut song = half_marked();
        let mut notes = notes(&mut song);
        notes[5].tie_chain = 1;
        notes[6].effect.hammer_unmarked = None;
        assert_eq!(marks(&write(&song)), whole);
    }

    /// The exceptions leave nothing behind when the link itself is gone.
    #[test]
    fn a_link_taken_off_leaves_no_mark() {
        let mut song = half_marked();
        let mut notes = notes(&mut song);
        notes[5].kind = NoteType::Normal;
        notes[6].effect.hammer = false;
        assert_eq!(
            marks(&write(&song)),
            ["O.", ".D", "h.", ".l", "", "", "", ""]
        );
    }

    /// A note put between the two notes of an unmarked tie, tied to both by the user.
    #[test]
    fn a_note_tied_in_between_is_marked_at_both_ends() {
        let mut song = half_marked();
        let mut between = at_fret(2, 5, NoteType::Tie);
        between.tie_chain = 1;
        song.tracks[0].measures[0].voices[0]
            .beats
            .insert(5, beat(vec![between]));
        assert_eq!(marks(&write(&song))[4..7], ["O.", "OD", ".D"]);
    }

    /// Early GuitarScore builds wrote only the tied note and the hammered-from one. A file
    /// without a single far end is theirs, and the next save completes it.
    #[test]
    fn a_file_without_any_far_end_is_completed() {
        let xml = write(&half_marked())
            .replace("<Tie origin=\"true\" destination=\"false\" />", "")
            .replace(
                "<Property name=\"HopoDestination\"><Enable /></Property>",
                "",
            );
        assert_eq!(marks(&xml), ["", ".D", "h.", "", "", ".D", "h.", ""]);
        assert_eq!(
            marks(&write(&read(&xml))),
            ["O.", ".D", "h.", ".l", "O.", ".D", "h.", ".l"]
        );
    }
}
