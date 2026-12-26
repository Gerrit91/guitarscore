//! What joins the notes of a voice over beats and barlines: ties, hammer-ons, slides, the
//! brackets of tuplets, and signs that hold over several beats.

use std::collections::BTreeMap;
use std::fmt::Display;

use gscore_model::{
    BeatKind, BeatView, Hairpin, MeasureIndex, ModelError, NoteKind, NoteView, OctaveSign,
    SlideKind, Song, TrackView,
};

use super::beams::{Beams, beams};
use super::xml::Xml;

/// A beat's place in its staff: bar, voice and beat.
pub(super) type BeatKey = (usize, usize, usize);

/// How a note is joined to the notes beside it.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Links {
    /// The pitch it is written at: a tied note has the one it holds.
    pub(super) pitch: Option<u8>,
    pub(super) tie_from: bool,
    pub(super) tie_to: bool,
    /// A hammer-on (or, `true`, a pull-off) from the note before.
    pub(super) hammer_from: Option<bool>,
    pub(super) hammer_to: Option<bool>,
    /// A slide from the note before; `true` for a legato slide.
    pub(super) slide_from: Option<bool>,
    pub(super) slide_to: Option<bool>,
}

/// The joins and held signs of one staff.
#[derive(Debug, Default)]
pub(super) struct StaffLinks {
    notes: BTreeMap<(BeatKey, u8), Links>,
    /// Signs that start before a beat, as direction types.
    pub(super) before: BTreeMap<BeatKey, Vec<String>>,
    /// Signs that end after a beat.
    pub(super) after: BTreeMap<BeatKey, Vec<String>>,
    /// Beats that start and end a tuplet's bracket.
    pub(super) tuplets: BTreeMap<BeatKey, (bool, bool)>,
    pub(super) beams: BTreeMap<BeatKey, Beams>,
}

/// The last note on a string.
struct Last {
    key: (BeatKey, u8),
    pitch: u8,
    /// The beat's number in the voice, grace beats not counted.
    number: usize,
    hammer: bool,
    slide: Option<bool>,
}

impl StaffLinks {
    pub(super) fn read(song: &Song, view: &TrackView<'_>) -> Result<Self, ModelError> {
        let mut links = StaffLinks::default();
        let voices = view.measures().map(|bar| bar.voices().len()).max();
        for voice in 0..voices.unwrap_or(0) {
            let mut beats: Vec<(BeatKey, BeatView<'_>)> = Vec::new();
            for bar in 0..view.measures().len() {
                // A bar with a repeat sign has the notes of the bar it repeats.
                let source = view.sounding_measure(MeasureIndex::new(bar));
                let Some(source) = view.measure(source) else {
                    continue;
                };
                let Some(voice_view) = source.voice(gscore_model::VoiceIndex::new(voice)) else {
                    continue;
                };
                let own = voice_view.beats();
                let own = own.filter(|beat| beat.kind() != BeatKind::Empty);
                beats.extend(own.map(|beat| ((bar, voice, beat.index().get()), beat)));
            }
            links.join_notes(view, &beats);
            let brackets = links.bracket_tuplets(&beats)?;
            for bar in beats.chunk_by(|(one, _), (other, _)| one.0 == other.0) {
                let Some(((index, ..), _)) = bar.first() else {
                    continue;
                };
                let index = MeasureIndex::new(*index);
                let Some(measure) = view.measure(index) else {
                    continue;
                };
                let time = measure.time_signature()?;
                let own = beams(bar, time, &song.beam_groups(index), &brackets)?;
                links.beams.extend(own);
            }
            links.hold_signs(voice, &beats);
        }
        Ok(links)
    }

    pub(super) fn note(&self, beat: BeatKey, string: u8) -> Links {
        self.notes.get(&(beat, string)).copied().unwrap_or_default()
    }

    fn join_notes(&mut self, view: &TrackView<'_>, beats: &[(BeatKey, BeatView<'_>)]) {
        let mut last: BTreeMap<u8, Last> = BTreeMap::new();
        let mut number = 0_usize;
        for (beat_key, beat) in beats {
            if !beat.is_grace() {
                number = number.saturating_add(1);
            }
            for note in beat.notes() {
                let (Ok(string), Ok(pitch)) = (note.string(), view.written_pitch(&note)) else {
                    continue;
                };
                let string = string.get();
                let key = (*beat_key, string);
                let mut pitch = pitch.get();
                let mut own = Links::default();
                let before = last.remove(&string);
                let next_to = before.as_ref().filter(|before| {
                    // A grace beat has the number of the beat before it.
                    number.saturating_sub(before.number) <= 1
                });
                let mut held = (false, None);
                if let Some(before) = next_to {
                    let origin = self.notes.entry(before.key).or_default();
                    if note.kind() == NoteKind::Tie {
                        pitch = before.pitch;
                        origin.tie_to = true;
                        own.tie_from = true;
                        held = (before.hammer, before.slide);
                    } else {
                        if before.hammer {
                            let pull = pitch < before.pitch;
                            origin.hammer_to = Some(pull);
                            own.hammer_from = Some(pull);
                        }
                        origin.slide_to = before.slide;
                        own.slide_from = before.slide;
                    }
                }
                own.pitch = Some(pitch);
                self.notes.insert(key, own);
                last.insert(
                    string,
                    Last {
                        key,
                        pitch,
                        number,
                        hammer: note.is_hammer() || held.0,
                        slide: slide_to_next(&note).or(held.1),
                    },
                );
            }
        }
    }

    /// A bracket ends where its notes fill the beats the tuplet stands for. Returns which
    /// bracket each beat is in.
    fn bracket_tuplets(
        &mut self,
        beats: &[(BeatKey, BeatView<'_>)],
    ) -> Result<BTreeMap<BeatKey, usize>, ModelError> {
        /// A bracket that is not full yet.
        struct Run {
            tuplet: (u8, u8),
            bar: usize,
            last: BeatKey,
            /// The written length so far and the shortest note, in 1024ths of a whole note.
            filled: u64,
            shortest: u64,
        }
        let mut open: Option<Run> = None;
        let mut brackets = BTreeMap::new();
        let mut count = 0_usize;
        for (key, beat) in beats.iter().filter(|(_, beat)| !beat.is_grace()) {
            let value = beat.note_value()?;
            let continues = |run: &Run| Some(run.tuplet) == value.tuplet() && run.bar == key.0;
            if let Some(ended) = open.take_if(|run| !continues(run)) {
                self.tuplets.entry(ended.last).or_default().1 = true;
            }
            let Some(tuplet) = value.tuplet() else {
                continue;
            };
            let plain = 1024_u64.checked_div(u64::from(value.value())).unwrap_or(1);
            let mut length = plain;
            for dot in 1..=u32::from(value.dots()) {
                length = length.saturating_add(plain.checked_shr(dot).unwrap_or(0));
            }
            let run = open.get_or_insert_with(|| {
                self.tuplets.entry(*key).or_default().0 = true;
                count = count.saturating_add(1);
                Run {
                    tuplet,
                    bar: key.0,
                    last: *key,
                    filled: 0,
                    shortest: u64::MAX,
                }
            });
            run.last = *key;
            brackets.insert(*key, count);
            run.filled = run.filled.saturating_add(length);
            run.shortest = run.shortest.min(plain);
            let group = run.shortest.saturating_mul(u64::from(tuplet.0));
            if run.filled.checked_rem(group) == Some(0) {
                self.tuplets.entry(*key).or_default().1 = true;
                open = None;
            }
        }
        if let Some(run) = open {
            self.tuplets.entry(run.last).or_default().1 = true;
        }
        Ok(brackets)
    }

    /// Finds where the signs over several beats start and end.
    fn hold_signs(&mut self, voice: usize, beats: &[(BeatKey, BeatView<'_>)]) {
        let own = beats.iter().filter(|(_, beat)| !beat.is_grace());
        let own: Vec<(BeatKey, [Option<Held>; 5])> =
            own.map(|(key, beat)| (*key, held_signs(beat))).collect();
        // Up to three of them have dashes.
        let number = voice.saturating_mul(3).saturating_add(1);
        for (index, (key, signs)) in own.iter().enumerate() {
            let before = index.checked_sub(1).and_then(|index| own.get(index));
            let after = own.get(index.saturating_add(1));
            for (row, sign) in signs.iter().enumerate() {
                let Some(sign) = sign else {
                    continue;
                };
                let same = |beside: Option<&(BeatKey, [Option<Held>; 5])>| {
                    let there = beside.and_then(|(_, signs)| signs.get(row));
                    there.and_then(Option::as_ref) == Some(sign)
                };
                if !same(before) {
                    self.before
                        .entry(*key)
                        .or_default()
                        .push(sign.write(true, number, voice));
                }
                if !same(after) {
                    self.after
                        .entry(*key)
                        .or_default()
                        .push(sign.write(false, number, voice));
                }
            }
        }
    }
}

/// A sign that holds over the beats that have it.
#[derive(Debug, Clone, PartialEq)]
enum Held {
    PalmMute,
    LetRing,
    Barre(String),
    Hairpin(Hairpin),
    Octave(OctaveSign),
}

fn held_signs(beat: &BeatView<'_>) -> [Option<Held>; 5] {
    let any = |sign: fn(&NoteView<'_>) -> bool| beat.notes().any(|note| sign(&note));
    [
        any(|note| note.is_palm_muted()).then_some(Held::PalmMute),
        any(|note| note.is_let_ring()).then_some(Held::LetRing),
        beat.barre().map(|barre| Held::Barre(barre.label())),
        beat.hairpin().map(Held::Hairpin),
        beat.octave().map(Held::Octave),
    ]
}

impl Held {
    /// The direction types that start or end it. Signs with dashes are numbered from
    /// `number`, so those of several voices are told apart.
    fn write(&self, start: bool, number: usize, voice: usize) -> String {
        let mut xml = Xml::default();
        let voice = voice.saturating_add(1);
        let state = if start { "start" } else { "stop" };
        let (words, dashes) = match self {
            Held::PalmMute => ("P.M.", number),
            Held::LetRing => ("let ring", number.saturating_add(1)),
            Held::Barre(label) => (label.as_str(), number.saturating_add(2)),
            Held::Hairpin(hairpin) => {
                let kind = match hairpin {
                    _ if !start => "stop",
                    Hairpin::Crescendo => "crescendo",
                    Hairpin::Decrescendo => "diminuendo",
                };
                xml.open("direction-type", &[]);
                xml.empty("wedge", &[("type", &kind), ("number", &voice)]);
                return xml.finish();
            }
            Held::Octave(octave) => {
                let size = match octave {
                    OctaveSign::Ottava | OctaveSign::OttavaBassa => 8,
                    OctaveSign::Quindicesima | OctaveSign::QuindicesimaBassa => 15,
                };
                // The notes are written the other way than they sound.
                let kind = match octave.below() {
                    _ if !start => "stop",
                    true => "up",
                    false => "down",
                };
                xml.open("direction-type", &[]);
                let attributes: [(&str, &dyn Display); 3] =
                    [("type", &kind), ("number", &voice), ("size", &size)];
                xml.empty("octave-shift", &attributes);
                return xml.finish();
            }
        };
        if start {
            xml.open("direction-type", &[]);
            xml.leaf("words", words);
            xml.close();
        }
        xml.open("direction-type", &[]);
        xml.empty("dashes", &[("type", &state), ("number", &dashes)]);
        xml.finish()
    }
}

/// A slide to the next note, and whether it is a legato one.
fn slide_to_next(note: &NoteView<'_>) -> Option<bool> {
    note.slides().find_map(|slide| match slide {
        SlideKind::ShiftSlideTo => Some(false),
        SlideKind::LegatoSlideTo => Some(true),
        _ => None,
    })
}
