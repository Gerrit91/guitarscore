//! Copied music for a staff with other strings: the notes keep their pitch, not their frets.

use std::collections::{BTreeMap, BTreeSet};

use gscore_gp::{HarmonicType, Note as GpNote, NoteType, SlideType};

use super::grand_staff::{move_frets, open_of};
use super::paste::CopiedBeat;
use crate::error::ModelError;
use crate::instrument::{InstrumentKind, classify};
use crate::playback::harmonic_interval;
use crate::position::{StaffIndex, TrackIndex};
use crate::song::Song;

/// The highest fret a note is moved to, unless it was higher before.
const LAST_FRET: i32 = 24;
/// A note stays on its string while that one is tuned at most this many semitones apart. A
/// bass's strings are no guitar's: there every note gets the string it is played best on.
const SAME_STRING: i32 = 7;

/// What the strings of a staff sound open, with the capo and the track's transposition.
#[derive(Debug, Clone)]
pub struct OpenStrings {
    /// Number (1 is the highest) and pitch.
    strings: Vec<(i8, i8)>,
    drums: bool,
    strung: bool,
}

impl OpenStrings {
    /// Whether the same fret sounds the same on both.
    pub fn sound_alike(&self, other: &OpenStrings) -> bool {
        self.drums == other.drums && (self.drums || self.strings == other.strings)
    }

    /// Whether it is a drum kit's, whose numbers are sounds.
    pub fn is_drums(&self) -> bool {
        self.drums
    }
}

impl Song {
    /// What the strings of a staff sound open; `None` when there is no such staff.
    pub fn open_strings(&self, at: TrackIndex, staff: StaffIndex) -> Option<OpenStrings> {
        let track = self.staff(at, staff)?;
        let data = track.staff_data();
        let up = data.offset.saturating_add(track.transpose());
        let strings = data.strings.iter().map(|(number, pitch)| {
            let pitch = i32::from(*pitch).saturating_add(up);
            (*number, i8::try_from(pitch).unwrap_or(i8::MAX))
        });
        Some(OpenStrings {
            strings: strings.collect(),
            drums: track.is_percussion(),
            strung: classify(track.inner) == InstrumentKind::Strings,
        })
    }
}

/// Notes of one string that a tie, a hammer-on, a pull-off or a slide joins: they move
/// together. Each is the index of its beat.
struct Chain {
    string: i8,
    beats: Vec<usize>,
}

impl Chain {
    fn span(&self) -> std::ops::RangeInclusive<usize> {
        let first = self.beats.first().copied().unwrap_or(0);
        first..=self.beats.last().copied().unwrap_or(0)
    }
}

fn slides_on(note: &GpNote) -> bool {
    let on =
        |slide: &SlideType| matches!(slide, SlideType::ShiftSlideTo | SlideType::LegatoSlideTo);
    note.effect.slides.iter().any(on)
}

fn chains(run: &[CopiedBeat]) -> Vec<Chain> {
    let mut chains: Vec<Chain> = Vec::new();
    // The last note of each string: its chain, its beat, and how it leads on.
    let mut last: BTreeMap<i8, (usize, usize, bool, bool)> = BTreeMap::new();
    for (beat, notes) in run.iter().map(|beat| &beat.0.notes).enumerate() {
        for note in notes {
            let joined = last
                .get(&note.string)
                .filter(|(_, before, slides, hammer)| {
                    let next = before.saturating_add(1) == beat;
                    note.kind == NoteType::Tie || *slides || (*hammer && next)
                });
            let chain = joined.map_or(chains.len(), |(chain, ..)| *chain);
            match chains.get_mut(chain) {
                Some(own) => own.beats.push(beat),
                None => chains.push(Chain {
                    string: note.string,
                    beats: vec![beat],
                }),
            }
            let on = (chain, beat, slides_on(note), note.effect.hammer);
            let _ = last.insert(note.string, on);
        }
    }
    chains
}

/// The lowest and the highest pitch the notes of `chain` are fretted at on `from`; `None` for
/// dead notes alone.
fn reach(run: &[CopiedBeat], chain: &Chain, from: &OpenStrings) -> Option<(i32, i32)> {
    let open = open_of(&from.strings, chain.string)?;
    let notes = chain.beats.iter().filter_map(|beat| run.get(*beat));
    let notes = notes.flat_map(|beat| &beat.0.notes);
    let own = notes.filter(|note| note.string == chain.string && note.kind != NoteType::Dead);
    let frets = own.flat_map(|note| {
        let grace = note.effect.grace.as_ref().filter(|grace| !grace.is_dead);
        let trill = note.effect.trill.as_ref();
        [
            Some(i32::from(note.value)),
            grace.map(|grace| grace.fret.into()),
            trill.map(|trill| trill.fret.into()),
        ]
    });
    let (mut low, mut high) = (i32::MAX, i32::MIN);
    for fret in frets.flatten() {
        low = low.min(fret);
        high = high.max(fret);
    }
    (low <= high).then(|| (low.saturating_add(open), high.saturating_add(open)))
}

/// A natural harmonic sounds on its own string alone: on another one it is the plain note it
/// is heard as.
fn plain(note: &mut GpNote) {
    let natural = |harmonic: &gscore_gp::HarmonicEffect| harmonic.kind == HarmonicType::Natural;
    if !note.effect.harmonic.as_ref().is_some_and(natural) {
        return;
    }
    let interval = u8::try_from(note.value).ok().and_then(harmonic_interval);
    if let Some(fret) = interval.and_then(|interval| i16::try_from(interval).ok()) {
        note.value = fret;
    }
    note.effect.harmonic = None;
}

/// Gives the notes of `run`, the beats of one voice in their order, the strings and frets on
/// which they sound on `to` as they did on `from`.
///
/// A note stays on its string where it can be played there, else it goes to a free one. One
/// that fits nowhere gets a negative fret; returns how many of those a player of strings has.
/// Drums stay as they are. It fails when more notes sound together than there are strings.
pub fn keep_pitch(
    run: &mut [CopiedBeat],
    from: &OpenStrings,
    to: &OpenStrings,
) -> Result<usize, ModelError> {
    if from.drums || to.drums || from.sound_alike(to) {
        return Ok(0);
    }
    let step = |was: i8, now: i8| {
        let was = open_of(&from.strings, was)?;
        Some(was.saturating_sub(open_of(&to.strings, now)?))
    };
    for note in run.iter_mut().flat_map(|beat| &mut beat.0.notes) {
        if step(note.string, note.string) != Some(0) {
            plain(note);
        }
    }
    let chains = chains(run);
    let mut taken: Vec<BTreeSet<i8>> = vec![BTreeSet::new(); run.len()];
    let take = |taken: &mut Vec<BTreeSet<i8>>, chain: &Chain, string: i8| {
        for beat in taken
            .iter_mut()
            .take(chain.span().end().saturating_add(1))
            .skip(*chain.span().start())
        {
            let _ = beat.insert(string);
        }
    };
    // Where each chain goes; first those that stay.
    let mut moved: Vec<(&Chain, i8)> = Vec::new();
    let mut leaving: Vec<(i32, i32, &Chain)> = Vec::new();
    for chain in &chains {
        let own = step(chain.string, chain.string);
        let reach = reach(run, chain, from);
        let stays = match (own, reach) {
            (None, _) => false,
            (Some(_), None) => true,
            (Some(own), Some((low, high))) => {
                let open = open_of(&to.strings, chain.string).unwrap_or(0);
                let before = open_of(&from.strings, chain.string).unwrap_or(0);
                let last = LAST_FRET.max(high.saturating_sub(before));
                own.abs() <= SAME_STRING && low >= open && high.saturating_sub(open) <= last
            }
        };
        if stays {
            take(&mut taken, chain, chain.string);
            moved.push((chain, chain.string));
        } else {
            let (low, high) = reach.unwrap_or((i32::MAX, i32::MAX));
            leaving.push((low, high, chain));
        }
    }
    // The lowest first, so that one which fits nowhere keeps the lowest string.
    leaving.sort_by_key(|(low, _, chain)| (*low, std::cmp::Reverse(chain.string)));
    let mut rest = leaving.as_slice();
    while let Some(((low, high, chain), after)) = rest.split_first() {
        rest = after;
        let span = chain.span();
        let busy = |string: i8| {
            let mut beats = span.clone();
            beats.any(|beat| taken.get(beat).is_some_and(|own| own.contains(&string)))
        };
        let free: Vec<(i8, i32)> = to
            .strings
            .iter()
            .filter(|(number, _)| !busy(*number))
            .map(|(number, pitch)| (*number, i32::from(*pitch)))
            .collect();
        // Those still to place that sound with it need the strings above.
        let above = after.iter().filter(|(_, _, other)| {
            let other = other.span();
            other.start() <= span.end() && span.start() <= other.end()
        });
        let above: BTreeSet<i8> = above.map(|(_, _, other)| other.string).collect();
        let room = |number: i8| {
            let higher = free.iter().filter(|(own, _)| *own < number).count();
            higher >= above.len()
        };
        let fits = |(_, open): &&(i8, i32)| {
            low >= open && (*low == i32::MAX || high.saturating_sub(*open) <= LAST_FRET)
        };
        let fitting = free.iter().filter(fits);
        // The one it is played lowest on.
        let best = fitting
            .max_by_key(|(number, open)| (room(*number), *open))
            // Else the one it is the least below, or the highest for one above them all.
            .or_else(|| {
                let off = |open: i32| low.saturating_sub(open);
                free.iter().max_by_key(|(_, open)| {
                    let off = off(*open);
                    (off >= 0, off.abs().saturating_neg())
                })
            });
        let Some((string, _)) = best else {
            return Err(ModelError::Invalid(format!(
                "more notes sound together than the track has strings ({})",
                to.strings.len()
            )));
        };
        take(&mut taken, chain, *string);
        moved.push((chain, *string));
    }
    // By their old strings, all at once: one may take a string another leaves.
    let goals: BTreeMap<(usize, i8), i8> = moved
        .iter()
        .flat_map(|(chain, to)| chain.beats.iter().map(|beat| ((*beat, chain.string), *to)))
        .collect();
    let mut below = 0_usize;
    for (index, beat) in run.iter_mut().enumerate() {
        for note in &mut beat.0.notes {
            let was = note.string;
            let Some(now) = goals.get(&(index, was)).copied() else {
                continue;
            };
            note.string = now;
            if note.kind != NoteType::Dead {
                move_frets(note, step(was, now).unwrap_or(0));
            }
            if let Some(kept) = note.gpif_pitch.as_deref_mut() {
                kept.string = kept.string.saturating_add(was).saturating_sub(now);
            }
            if note.value < 0 && note.kind != NoteType::Tie {
                below = below.saturating_add(1);
            }
        }
    }
    Ok(if to.strung { below } else { 0 })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{self, TestNote};
    use crate::{
        BeatIndex, BeatPosition, MeasureIndex, NoteEffect, SlideKind, StringNumber, VoiceIndex,
    };

    fn strings(pitches: &[i8]) -> OpenStrings {
        OpenStrings {
            strings: (1..).zip(pitches.iter().copied()).collect(),
            drums: false,
            strung: true,
        }
    }

    fn e_standard() -> OpenStrings {
        strings(&[64, 59, 55, 50, 45, 40])
    }

    fn d_standard() -> OpenStrings {
        strings(&[62, 57, 53, 48, 43, 38])
    }

    fn bass() -> OpenStrings {
        strings(&[43, 38, 33, 28])
    }

    fn song(beats: &[&[(u8, u8)]]) -> Song {
        let beats: Vec<Vec<TestNote<'_>>> = beats
            .iter()
            .map(|beat| {
                beat.iter()
                    .map(|(string, fret)| TestNote::new(*string, *fret))
                    .collect()
            })
            .collect();
        let beats: Vec<(u16, &[TestNote<'_>])> = beats.iter().map(|beat| (4, &beat[..])).collect();
        testing::song_with_notes(&beats).unwrap()
    }

    fn at(beat: usize) -> BeatPosition {
        BeatPosition {
            track: TrackIndex::new(0),
            staff: StaffIndex::new(0),
            measure: MeasureIndex::new(0),
            voice: VoiceIndex::new(0),
            beat: BeatIndex::new(beat),
        }
    }

    fn copied(song: &Song, beats: usize) -> Vec<CopiedBeat> {
        let beats = (0..beats).map(|beat| CopiedBeat::from_view(&song.beat(at(beat)).unwrap()));
        beats.collect()
    }

    fn placed(run: &[CopiedBeat]) -> Vec<Vec<(i8, i16)>> {
        let beats = run.iter().map(|beat| {
            let notes = beat.0.notes.iter();
            let mut notes: Vec<_> = notes.map(|note| (note.string, note.value)).collect();
            notes.sort_unstable();
            notes
        });
        beats.collect()
    }

    /// Strings, frets and the number below after `beats` went from one tuning to the other.
    fn kept(
        beats: &[&[(u8, u8)]],
        from: &OpenStrings,
        to: &OpenStrings,
    ) -> (Vec<Vec<(i8, i16)>>, usize) {
        let mut run = copied(&song(beats), beats.len());
        let below = keep_pitch(&mut run, from, to).unwrap();
        (placed(&run), below)
    }

    #[test]
    fn a_guitar_tuned_lower_plays_the_same_shape_higher() {
        let (notes, below) = kept(
            &[&[(6, 0), (5, 2), (4, 2)], &[(1, 3)]],
            &e_standard(),
            &d_standard(),
        );
        assert_eq!(notes, [vec![(4, 4), (5, 4), (6, 2)], vec![(1, 5)]]);
        assert_eq!(below, 0);
    }

    #[test]
    fn a_note_below_its_string_goes_to_a_free_one() {
        // The open C is the A string's third fret, and the G below it the low E string's.
        let (notes, below) = kept(
            &[&[(4, 0)], &[(5, 0), (4, 0)]],
            &d_standard(),
            &e_standard(),
        );
        assert_eq!(notes, [vec![(5, 3)], vec![(5, 3), (6, 3)]]);
        assert_eq!(below, 0);
    }

    #[test]
    fn what_no_string_plays_gets_a_negative_fret_and_is_counted() {
        let (notes, below) = kept(
            &[&[(6, 0)], &[(6, 2)], &[(6, 1)]],
            &d_standard(),
            &e_standard(),
        );
        assert_eq!(notes, [[(6, -2)], [(6, 0)], [(6, -1)]]);
        assert_eq!(below, 2);
        // With every string struck there is no other one to go to: the shape stays.
        let open = [(6, 0), (5, 0), (4, 0), (3, 0), (2, 0), (1, 0)];
        let (notes, below) = kept(&[&open], &d_standard(), &e_standard());
        assert_eq!(
            notes,
            [[(1, -2), (2, -2), (3, -2), (4, -2), (5, -2), (6, -2)]]
        );
        assert_eq!(below, 6);
    }

    #[test]
    fn a_bass_plays_a_guitars_notes_on_its_own_strings() {
        let (notes, below) = kept(
            &[&[(6, 0), (5, 2), (4, 2)], &[(6, 3)]],
            &e_standard(),
            &bass(),
        );
        assert_eq!(notes, [vec![(1, 9), (2, 9), (3, 7)], vec![(1, 0)]]);
        assert_eq!(below, 0);
        let chord = [(6, 0), (5, 2), (4, 2), (3, 1), (2, 0)];
        let mut run = copied(&song(&[&chord]), 1);
        assert!(keep_pitch(&mut run, &e_standard(), &bass()).is_err());
    }

    #[test]
    fn joined_notes_move_together() {
        // The slide starts below the D string: both of its notes go to the A string.
        let mut song = song(&[&[(4, 0)], &[(4, 4)], &[(4, 4)]]);
        let slide = NoteEffect::Slide(SlideKind::LegatoSlideTo, true);
        let string = StringNumber::new(4).unwrap();
        let _ = song.set_note_effect(at(0), string, slide).unwrap();
        let mut run = copied(&song, 3);
        assert_eq!(
            keep_pitch(&mut run, &d_standard(), &e_standard()).unwrap(),
            0
        );
        assert_eq!(placed(&run), [[(5, 3)], [(5, 7)], [(4, 2)]]);
    }

    #[test]
    fn a_natural_harmonic_becomes_the_note_it_sounds_as() {
        let mut song = song(&[&[(6, 12)]]);
        let harmonic = crate::Harmonic {
            kind: crate::HarmonicKind::Natural,
            node: None,
        };
        let string = StringNumber::new(6).unwrap();
        let _ = song
            .set_note_effect(at(0), string, NoteEffect::Harmonic(Some(harmonic)))
            .unwrap();
        let mut run = copied(&song, 1);
        let _ = keep_pitch(&mut run, &e_standard(), &d_standard()).unwrap();
        assert_eq!(placed(&run), [[(6, 14)]]);
        assert!(run[0].0.notes[0].effect.harmonic.is_none());
        // On strings tuned the same it stays one.
        let mut run = copied(&song, 1);
        let _ = keep_pitch(&mut run, &e_standard(), &e_standard()).unwrap();
        assert!(run[0].0.notes[0].effect.harmonic.is_some());
    }

    #[test]
    fn drums_stay_as_they_are() {
        let mut drums = e_standard();
        drums.drums = true;
        let (notes, _) = kept(&[&[(6, 36)]], &drums, &d_standard());
        assert_eq!(notes, [[(6, 36)]]);
    }
}
