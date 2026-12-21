//! Building songs of unusual things for the layout tests: bars of any rhythm, notes,
//! effects and bar marks, through the model's own editing API.

use gscore_model::{
    BeatEffect, BeatIndex, BeatPosition, Fret, MeasureIndex, NoteEffect, NoteValue, Song,
    StaffIndex, StringNumber, TrackIndex, VoiceIndex, testing,
};

/// A song being built: one or more tracks of `measures` bars.
pub(crate) struct Build {
    pub(crate) song: Song,
}

/// The position of beat `beat` of bar `measure` on `track`, first voice.
pub(crate) fn at_on(track: usize, measure: usize, beat: usize) -> BeatPosition {
    BeatPosition {
        staff: StaffIndex::new(0),
        track: TrackIndex::new(track),
        measure: MeasureIndex::new(measure),
        voice: VoiceIndex::new(0),
        beat: BeatIndex::new(beat),
    }
}

/// The note value `1/value`, with `dots` and an optional tuplet.
pub(crate) fn value(value: u16, dots: u8, tuplet: Option<(u8, u8)>) -> NoteValue {
    NoteValue::new(value, dots, tuplet).unwrap()
}

impl Build {
    /// `measures` bars of four quarter rests on one track per tuning.
    pub(crate) fn new(tunings: &[&[i8]], measures: usize) -> Self {
        Build {
            song: testing::song(tunings, measures).unwrap(),
        }
    }

    /// Bar `measure` of every track gets beats of the given values (rests until notes are
    /// set).
    pub(crate) fn rhythm(&mut self, measure: usize, values: &[NoteValue]) -> &mut Self {
        for track in 0..self.song.track_count() {
            let old = self
                .song
                .measure_at(at_on(track, measure, 0))
                .unwrap()
                .voice(VoiceIndex::new(0))
                .unwrap()
                .beats()
                .len();
            for (i, v) in values.iter().enumerate() {
                let _ = self.song.insert_beat(at_on(track, measure, i), *v).unwrap();
            }
            for _ in 0..old {
                let _ = self
                    .song
                    .delete_beat(at_on(track, measure, values.len()))
                    .unwrap();
            }
        }
        self
    }

    /// Bar `measure` of every track gets `count` beats of `1/note`.
    pub(crate) fn even(&mut self, measure: usize, note: u16, count: usize) -> &mut Self {
        self.rhythm(measure, &vec![value(note, 0, None); count])
    }

    /// A fret on `string` (1 is the highest) of beat `beat` of bar `measure`, track 0.
    pub(crate) fn note(&mut self, measure: usize, beat: usize, string: u8, fret: u8) -> &mut Self {
        self.note_on(0, measure, beat, string, fret)
    }

    pub(crate) fn note_on(
        &mut self,
        track: usize,
        measure: usize,
        beat: usize,
        string: u8,
        fret: u8,
    ) -> &mut Self {
        let _ = self
            .song
            .set_note(
                at_on(track, measure, beat),
                StringNumber::new(string).unwrap(),
                Fret::new(fret).unwrap(),
            )
            .unwrap();
        self
    }

    /// The notes `(string, fret)` on beat `beat` of bar `measure`, track 0.
    pub(crate) fn chord(&mut self, measure: usize, beat: usize, notes: &[(u8, u8)]) -> &mut Self {
        for &(string, fret) in notes {
            self.note(measure, beat, string, fret);
        }
        self
    }

    /// A note effect on `string` of beat `beat` of bar `measure`, track 0.
    pub(crate) fn note_effect(
        &mut self,
        measure: usize,
        beat: usize,
        string: u8,
        effect: NoteEffect,
    ) -> &mut Self {
        let _ = self
            .song
            .set_note_effect(
                at_on(0, measure, beat),
                StringNumber::new(string).unwrap(),
                effect,
            )
            .unwrap();
        self
    }

    /// A beat effect on beat `beat` of bar `measure`, track 0.
    pub(crate) fn beat_effect(
        &mut self,
        measure: usize,
        beat: usize,
        effect: BeatEffect,
    ) -> &mut Self {
        let _ = self
            .song
            .set_beat_effect(at_on(0, measure, beat), effect)
            .unwrap();
        self
    }
}
