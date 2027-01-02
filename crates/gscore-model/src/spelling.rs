//! How a note's pitch is written: with a sharp, a flat, a natural or a double accidental.
//! The key signature decides it unless the file, or the user, chose another way to write
//! the same pitch (G flat for F sharp).

use gscore_gp::{KeptPitch, SpelledPitch};

use crate::effects::OctaveSign;
use crate::error::ModelError;
use crate::song::Song;
use crate::views::{NoteKind, NoteView, TrackView};
use crate::{BeatIndex, BeatPosition, Fret, MeasureIndex, Pitch, StringNumber};

/// The accidental a note is written with (whether or not the bar needs it shown).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Accidental {
    Natural,
    Sharp,
    Flat,
    DoubleSharp,
    DoubleFlat,
}

/// The natural notes: their letters and pitch classes, C first.
const LETTERS: [(&str, i32); 7] = [
    ("C", 0),
    ("D", 2),
    ("E", 4),
    ("F", 5),
    ("G", 7),
    ("A", 9),
    ("B", 11),
];

impl Accidental {
    /// Every accidental, the common ones first.
    pub const ALL: [Accidental; 5] = [
        Accidental::Sharp,
        Accidental::Flat,
        Accidental::Natural,
        Accidental::DoubleSharp,
        Accidental::DoubleFlat,
    ];

    /// How far it moves its letter, in semitones.
    pub fn semitones(self) -> i32 {
        match self {
            Accidental::Natural => 0,
            Accidental::Sharp => 1,
            Accidental::Flat => -1,
            Accidental::DoubleSharp => 2,
            Accidental::DoubleFlat => -2,
        }
    }

    /// The word edit commands use for it.
    pub fn id(self) -> &'static str {
        match self {
            Accidental::Natural => "natural",
            Accidental::Sharp => "sharp",
            Accidental::Flat => "flat",
            Accidental::DoubleSharp => "double_sharp",
            Accidental::DoubleFlat => "double_flat",
        }
    }

    /// The accidental with this [`Self::id`] (case-insensitive), if there is one.
    pub fn from_id(id: &str) -> Option<Accidental> {
        Self::ALL
            .into_iter()
            .find(|accidental| accidental.id().eq_ignore_ascii_case(id.trim()))
    }

    /// The text Guitar Pro stores.
    fn stored(self) -> &'static str {
        match self {
            Accidental::Natural => "",
            Accidental::Sharp => "#",
            Accidental::Flat => "b",
            Accidental::DoubleSharp => "x",
            Accidental::DoubleFlat => "bb",
        }
    }

    fn from_stored(text: &str) -> Option<Accidental> {
        if text == "##" {
            return Some(Accidental::DoubleSharp);
        }
        Self::ALL
            .into_iter()
            .find(|accidental| accidental.stored() == text)
    }

    /// `pitch` (a MIDI note) written with this accidental, or `None` where no letter gives
    /// it (a C has no flat).
    fn write(self, pitch: i32) -> Option<SpelledPitch> {
        let natural = pitch.saturating_sub(self.semitones());
        let (step, _) = LETTERS
            .iter()
            .find(|(_, class)| *class == natural.rem_euclid(12))?;
        Some(SpelledPitch {
            step: (*step).to_owned(),
            accidental: self.stored().to_owned(),
            octave: natural.div_euclid(12),
        })
    }

    /// The accidentals `pitch` (a MIDI note) can be written with.
    pub fn choices(pitch: i32) -> impl Iterator<Item = Accidental> {
        Self::ALL
            .into_iter()
            .filter(move |accidental| accidental.write(pitch).is_some())
    }
}

/// How a note is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Spelling {
    pub accidental: Accidental,
    /// It was chosen: the key signature would write the note another way.
    pub chosen: bool,
}

impl TrackView<'_> {
    /// The MIDI note whose letter the staff shows for `note`: [`Self::notated_pitch`] in the
    /// instrument's key, without its octaves.
    pub fn shown_pitch(&self, note: &NoteView<'_>) -> Result<i32, ModelError> {
        let written = i32::from(self.notated_pitch(note)?.get());
        Ok(written.saturating_add(self.key_shift()))
    }

    /// How `note` is written on the staff in a bar where the song has `key` sharps (flats
    /// below 0); `None` for a drum and for a note without a pitch.
    pub fn spelling(&self, note: &NoteView<'_>, key: i8) -> Option<Spelling> {
        if self.is_percussion() {
            return None;
        }
        let written = self.shown_pitch(note).ok()?;
        let shown_key = self.shown_key(key);
        let usual = SpelledPitch::in_key(written, shown_key, false);
        let same =
            |spelled: &&SpelledPitch| spelled.midi().rem_euclid(12) == written.rem_euclid(12);
        let kept = note.inner.gpif_pitch.as_deref().filter(|kept| {
            kept.open.is_some()
                && kept.fret == note.inner.value
                && gp_string(self.string_count(), note.inner.string) == Some(kept.string)
                && kept.key.is_none_or(|read| read == key)
        });
        let chosen = kept
            .and_then(|kept| [&kept.concert, &kept.transposed].into_iter().find(same))
            .cloned()
            .or_else(|| {
                note.inner
                    .swaps_accidental(key)
                    .then(|| SpelledPitch::in_key(written, shown_key, true))
            })
            .and_then(|spelled| Accidental::from_stored(&spelled.accidental))
            .filter(|accidental| accidental.stored() != usual.accidental);
        Some(Spelling {
            accidental: match chosen {
                Some(accidental) => accidental,
                None => Accidental::from_stored(&usual.accidental)?,
            },
            chosen: chosen.is_some(),
        })
    }
}

/// The letters each key signature alters, in the order it writes them.
const SHARP_ORDER: [usize; 7] = [3, 0, 4, 1, 5, 2, 6];
const FLAT_ORDER: [usize; 7] = [6, 2, 5, 1, 4, 0, 3];

/// How far `key` (sharps, flats below 0) moves the letter with this index, C first.
fn key_alters(letter: usize, key: i8) -> i32 {
    let count = usize::from(key.unsigned_abs());
    let (order, by) = if key > 0 {
        (SHARP_ORDER, 1)
    } else {
        (FLAT_ORDER, -1)
    };
    if order.iter().take(count).any(|own| *own == letter) {
        by
    } else {
        0
    }
}

/// The lines and spaces of the staff, counted as steps of the written scale: `octave * 7 +
/// letter`, so C4 is 28 and the D above it 29.
impl TrackView<'_> {
    /// The step `note` is written on in a bar where the song has `key` sharps, in a beat under
    /// `octave` (see [`crate::Song::octave_at`]); `None` for a drum and for a note without a
    /// pitch.
    pub fn written_step(
        &self,
        note: &NoteView<'_>,
        key: i8,
        octave: Option<OctaveSign>,
    ) -> Option<i32> {
        let accidental = self.spelling(note, key)?.accidental;
        let written = i32::from(self.notated_pitch(note).ok()?.get());
        let natural = written
            .saturating_add(self.staff_shift_under(octave))
            .saturating_sub(accidental.semitones());
        let class = natural.rem_euclid(12);
        let letter = LETTERS.iter().position(|(_, own)| *own == class)?;
        let octave = natural.div_euclid(12).saturating_sub(1);
        Some(
            octave
                .saturating_mul(7)
                .saturating_add(i32::try_from(letter).ok()?),
        )
    }

    /// The pitch ([`Self::written_pitch`]) of a note written on `step` without an accidental
    /// in a bar where the song has `key` sharps, in a beat under `octave`; `None` outside
    /// MIDI's range and for drums.
    pub fn pitch_on_step(&self, step: i32, key: i8, octave: Option<OctaveSign>) -> Option<Pitch> {
        if self.is_percussion() {
            return None;
        }
        let letter = usize::try_from(step.rem_euclid(7)).ok()?;
        let (_, class) = LETTERS.get(letter)?;
        let written = step
            .div_euclid(7)
            .saturating_add(1)
            .saturating_mul(12)
            .saturating_add(*class)
            .saturating_add(key_alters(letter, self.shown_key(key)));
        let pitch = written.saturating_sub(self.staff_shift_under(octave));
        Pitch::new(u8::try_from(pitch).ok()?).ok()
    }

    /// The name of the note on `step` in a bar where the song has `key` sharps: `F#4`. With
    /// `own`, that note's accidental counts and not the key's.
    pub fn step_name(&self, step: i32, key: i8, own: Option<Accidental>) -> String {
        let letter = usize::try_from(step.rem_euclid(7)).unwrap_or(0);
        let name = LETTERS.get(letter).map_or("", |(name, _)| *name);
        let alters = own.map_or_else(
            || key_alters(letter, self.shown_key(key)),
            Accidental::semitones,
        );
        let sign = match alters {
            1 => "#",
            2 => "##",
            -1 => "b",
            -2 => "bb",
            _ => "",
        };
        format!("{name}{sign}{}", step.div_euclid(7))
    }
}

impl NoteView<'_> {
    /// What the note's own spelling is, if it has one, in words that are the same whether
    /// an older file or GP7 keeps it (to compare songs).
    pub(crate) fn own_spelling(&self) -> Option<&'static str> {
        own_spelling(self.inner)
    }
}

/// See [`NoteView::own_spelling`].
fn own_spelling(note: &gscore_gp::Note) -> Option<&'static str> {
    if note.swap_accidentals {
        return Some("the other accidental");
    }
    let kept = note.gpif_pitch.as_deref()?;
    if kept.fret != note.value {
        return None;
    }
    let key = kept.key?;
    let read_key = gscore_gp::key_shifted(key, kept.transpose.saturating_neg());
    [(&kept.concert, key), (&kept.transposed, read_key)]
        .into_iter()
        .find(|(pitch, key)| {
            SpelledPitch::in_key(pitch.midi(), *key, false).accidental != pitch.accidental
        })
        .and_then(|(pitch, _)| Accidental::from_stored(&pitch.accidental))
        .map(Accidental::id)
}

/// `note` for comparing: the pitch the file wrote beside it says the same as its string and
/// fret, against the track's transposition of the time, so only a spelling of the note's
/// own is left of it. Never for a note that is kept.
pub(crate) fn compare_by_spelling(note: &mut gscore_gp::Note) {
    let spelling = own_spelling(note);
    note.swap_accidentals = false;
    note.gpif_pitch = spelling.map(|accidental| {
        let pitch = SpelledPitch {
            step: String::new(),
            accidental: accidental.to_owned(),
            octave: 0,
        };
        Box::new(KeptPitch {
            string: 0,
            fret: 0,
            open: None,
            transpose: 0,
            key: None,
            concert: pitch.clone(),
            transposed: pitch,
        })
    });
}

/// The string as GP7 counts it (1 is the lowest).
fn gp_string(count: usize, string: i8) -> Option<i8> {
    i8::try_from(count)
        .ok()?
        .checked_add(1)?
        .checked_sub(string)
}

/// A note's spelling as stored, for undo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StoredSpelling {
    at: BeatPosition,
    swapped: bool,
    kept: Option<Box<KeptPitch>>,
}

impl Song {
    /// Writes the note at `at` on `string`, and the notes tied to it, with `accidental`:
    /// the same pitch on another line (`None`: as the key signature has it). Returns what
    /// was stored before.
    pub(crate) fn set_accidental(
        &mut self,
        at: BeatPosition,
        string: StringNumber,
        accidental: Option<Accidental>,
    ) -> Result<Vec<StoredSpelling>, ModelError> {
        let invalid = |text: String| ModelError::Invalid(format!("{at}: {text}"));
        let track = self
            .staff(at.track, at.staff)
            .ok_or_else(|| invalid("no such track".to_owned()))?;
        if track.is_percussion() {
            return Err(invalid("a drum has no accidental".to_owned()));
        }
        let tied = self.tied_notes(at, string);
        if tied.is_empty() {
            return Err(invalid(format!("no note on {string}")));
        }
        let mut stored = Vec::new();
        for &at in &tied {
            stored.push((at, self.new_spelling(at, string, accidental)?));
        }
        let mut previous = Vec::new();
        for (at, (swapped, kept)) in stored {
            previous.push(self.swap_spelling(string, StoredSpelling { at, swapped, kept })?);
        }
        Ok(previous)
    }

    /// Stores a spelling and returns the one it replaces.
    pub(crate) fn swap_spelling(
        &mut self,
        string: StringNumber,
        spelling: StoredSpelling,
    ) -> Result<StoredSpelling, ModelError> {
        let StoredSpelling { at, swapped, kept } = spelling;
        self.edit_measure_at(at, |measure| {
            let note = crate::edit::beat_in(measure, at)?
                .notes
                .iter_mut()
                .find(|note| u8::try_from(note.string).ok() == Some(string.get()))
                .ok_or_else(|| ModelError::Invalid(format!("{at}: no note on {string}")))?;
            Ok(StoredSpelling {
                at,
                swapped: std::mem::replace(&mut note.swap_accidentals, swapped),
                kept: std::mem::replace(&mut note.gpif_pitch, kept),
            })
        })
    }

    /// What to store for the note at `at` on `string` to be written with `accidental`:
    /// whether its accidental is swapped (all an older file can say), and its pitch as GP7
    /// writes it.
    fn new_spelling(
        &self,
        at: BeatPosition,
        string: StringNumber,
        accidental: Option<Accidental>,
    ) -> Result<(bool, Option<Box<KeptPitch>>), ModelError> {
        let Some(accidental) = accidental else {
            return Ok((false, None));
        };
        let missing = || ModelError::Invalid(format!("{at}: no note on {string}"));
        let track = self.staff(at.track, at.staff).ok_or_else(missing)?;
        let beat = self.beat(at).ok_or_else(missing)?;
        let note = beat
            .notes()
            .find(|note| note.string().ok() == Some(string))
            .ok_or_else(missing)?;
        let key = self.key_signature(at.measure).map_or(0, |key| key.key);
        let shown_key = track.shown_key(key);
        let sounding = i32::from(track.written_pitch(&note)?.get());
        // The accidental is the one on the staff.
        let written = track.shown_pitch(&note)?;
        if accidental.write(written).is_none() {
            let choices: Vec<_> = Accidental::choices(written).map(Accidental::id).collect();
            return Err(ModelError::Invalid(format!(
                "{at}, {string}: this pitch can be written with {}",
                choices.join(", ")
            )));
        }
        let usual = SpelledPitch::in_key(written, shown_key, false);
        if usual.accidental == accidental.stored() {
            return Ok((false, None));
        }
        let swapped =
            SpelledPitch::in_key(written, shown_key, true).accidental == accidental.stored();
        // GP7 stores the open string's pitch and the fret; with a capo, or for a harmonic,
        // the written pitch is another one and only the swap can be kept.
        let transpose = track.inner.notation_transpose();
        let open = track
            .written_pitch_at(string, Fret::new(0)?)
            .ok()
            .map(|open| i32::from(open.get()))
            .filter(|open| {
                track.capo().ok() == Some(0)
                    && open.saturating_add(i32::from(note.inner.value)) == sounding
            });
        let kept = open.and_then(|open| {
            // The same accidental where the other pitch has it: an instrument in another key
            // reads another note there.
            let spelled = |pitch: i32, key: i8| {
                accidental
                    .write(pitch)
                    .unwrap_or_else(|| SpelledPitch::in_key(pitch, key, false))
            };
            let read_key = gscore_gp::key_shifted(key, transpose.saturating_neg());
            Some(Box::new(KeptPitch {
                string: gp_string(track.string_count(), note.inner.string)?,
                fret: note.inner.value,
                open: i16::try_from(open).ok(),
                transpose,
                key: Some(key),
                concert: spelled(sounding, key),
                transposed: spelled(sounding.saturating_sub(transpose), read_key),
            }))
        });
        if kept.is_none() && !swapped {
            return Err(ModelError::Invalid(format!(
                "{at}, {string}: with a capo or on a harmonic, only a sharp or a flat"
            )));
        }
        Ok((swapped, kept))
    }

    /// The note at `at` on `string` with the notes it is tied to, before and after it.
    fn tied_notes(&self, at: BeatPosition, string: StringNumber) -> Vec<BeatPosition> {
        let kind = |at: BeatPosition| {
            self.beat(at)?
                .notes()
                .find(|note| note.string().ok() == Some(string))
                .map(|note| note.kind())
        };
        let Some(first) = kind(at) else {
            return Vec::new();
        };
        let mut chain = vec![at];
        let (mut here, mut tied) = (at, first == NoteKind::Tie);
        while tied && let Some(before) = self.beat_before(here) {
            here = before;
            if let Some(kind) = kind(before) {
                chain.push(before);
                tied = kind == NoteKind::Tie;
            }
        }
        here = at;
        while let Some(after) = self.beat_after(here) {
            here = after;
            match kind(after) {
                Some(NoteKind::Tie) => chain.push(after),
                Some(_) => break,
                None => {}
            }
        }
        chain
    }

    /// The beat of the same voice before `at`, across barlines.
    pub(crate) fn beat_before(&self, at: BeatPosition) -> Option<BeatPosition> {
        if let Some(beat) = at.beat.get().checked_sub(1) {
            return Some(BeatPosition {
                beat: BeatIndex::new(beat),
                ..at
            });
        }
        let mut measure = at.measure.get().checked_sub(1)?;
        loop {
            let last = self.voice_length(at, measure).checked_sub(1);
            if let Some(beat) = last {
                return Some(BeatPosition {
                    measure: MeasureIndex::new(measure),
                    beat: BeatIndex::new(beat),
                    ..at
                });
            }
            measure = measure.checked_sub(1)?;
        }
    }

    /// The beat of the same voice after `at`, across barlines.
    pub(crate) fn beat_after(&self, at: BeatPosition) -> Option<BeatPosition> {
        let next = at.beat.get().saturating_add(1);
        if next < self.voice_length(at, at.measure.get()) {
            return Some(BeatPosition {
                beat: BeatIndex::new(next),
                ..at
            });
        }
        (at.measure.get().saturating_add(1)..self.measure_count())
            .find(|&measure| self.voice_length(at, measure) > 0)
            .map(|measure| BeatPosition {
                measure: MeasureIndex::new(measure),
                beat: BeatIndex::new(0),
                ..at
            })
    }

    /// How many beats the voice of `at` has in `measure`.
    fn voice_length(&self, at: BeatPosition, measure: usize) -> usize {
        self.staff(at.track, at.staff)
            .and_then(|staff| staff.measure(MeasureIndex::new(measure)))
            .and_then(|measure| measure.voices().nth(at.voice.get()))
            .map_or(0, |voice| voice.beats().count())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pitch_has_the_accidentals_a_letter_gives_it() {
        let choices = |pitch| Accidental::choices(pitch).collect::<Vec<_>>();
        use Accidental::{DoubleFlat, DoubleSharp, Flat, Natural, Sharp};
        // C: B sharp, C, D double flat.
        assert_eq!(choices(60), [Sharp, Natural, DoubleFlat]);
        // D: D, C double sharp, E double flat.
        assert_eq!(choices(62), [Natural, DoubleSharp, DoubleFlat]);
        // F sharp: G flat, E double sharp.
        assert_eq!(choices(66), [Sharp, Flat, DoubleSharp]);
        // G sharp has no double accidental.
        assert_eq!(choices(68), [Sharp, Flat]);
    }

    #[test]
    fn an_accidental_can_move_the_note_into_another_octave() {
        let spelled = |accidental: Accidental, pitch| {
            let spelled = accidental.write(pitch).map(|p| (p.step, p.octave));
            spelled.unwrap_or_default()
        };
        assert_eq!(spelled(Accidental::Sharp, 60), ("B".to_owned(), 4));
        assert_eq!(spelled(Accidental::Flat, 59), ("C".to_owned(), 5));
    }
}
