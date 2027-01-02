//! The GuitarScore document model.
//!
//! [`Song`] wraps the Guitar Pro song data of the `gscore-gp` crate, so every field of a loaded file is kept
//! and written back unchanged, including the ones GuitarScore does not understand yet.
//! The wrapped data is private: the rest of the code base sees only this crate's API —
//! read-only views ([`TrackView`], [`MeasureView`], [`VoiceView`], [`BeatView`],
//! [`NoteView`]), value types ([`Duration`], [`TimeSignature`], [`Fret`], ...) and index
//! types ([`TrackIndex`], [`BeatPosition`], ...). No public item takes or returns a
//! `gscore-gp` type, except in [`interop`], which only `gscore-io` may use; only this crate
//! and `gscore-io` may depend on `gscore-gp` (both enforced by `cargo xtask layers`).
//! Replacing the wrapped data later is therefore a change inside this crate only.
//!
//! A song is validated when it is created ([`interop::from_gp`]): structural
//! problems that break timing or navigation (a duration that is not a power of two, a
//! track with a different number of measures, ...) are rejected with a [`ModelError`].
//! Everything real files contain, such as unfilled measures or notes on strings a track
//! lacks, is reported by [`Song::issues`] instead, and kept unchanged.

#![warn(clippy::arithmetic_side_effects)]

mod chord_fingers;
mod chord_name;
mod chord_notes;
mod chord_shapes;
mod chords_used;
mod compare;
pub mod diff;
mod drums;
mod duration;
mod dynamics;
mod edit;
pub use edit::{
    CopiedBeat, NeckArea, OpenStrings, PassageParts, Refingering, TempoChange, TransposeBy,
    WrongBar, keep_pitch,
};
mod effects;
mod error;
mod grace;
mod instrument;
pub mod interop;
mod issues;
mod lyrics;
mod marks;
mod media;
pub mod merge;
mod metadata;
mod moved_marks;
mod page;
mod pedal;
mod playback;
mod position;
mod rasgueado;
mod score_views;
mod share;
mod signs;
mod song;
mod sound;
mod spelling;
mod staff_view;
mod style;
mod techniques;
mod template;
#[cfg(feature = "test-support")]
pub mod testing;
mod tuning;
mod validate;
mod views;

#[cfg(test)]
mod test_support;
#[cfg(test)]
mod tests;

pub use chord_fingers::{chord_barres, chord_fingers};
pub use chord_name::{
    CHORD_QUALITIES, ChordQuality, ChordSymbol, RootedChord, chord_degree, chord_name,
    chord_on_root, chord_symbol, jazz_chord_name, note_name,
};
pub use chord_notes::{ChordNotes, ChordPart};
pub use chord_shapes::{ShapeFilter, Voicing, chord_shapes};
pub use chords_used::UsedChord;
pub use compare::{Difference, differences, gp7_format_losses, settings_differences};
pub use diff::{
    BarAlignment, BarDiff, BarPair, BeatChange, BeatPos, FieldChange, Fraction, HeaderChange,
    NoteChange, SongDiff, SoundPointChange, Summary, TrackDiff, TrackPairing, VoiceDiff, diff,
    linked_media_changes, linked_media_lines,
};
pub use drums::{DrumHead, DrumNote, drum_key, drum_name, drum_note};
pub use duration::{Duration, NoteValue, TimeSignature};
pub use dynamics::Dynamic;
pub use edit::line_rules::{ArrangedSection, LineBase, LineScope, line_rule_ids};
pub use edit::{
    Change, DESIGN_SCALE_RANGE, DESIGN_SPACING_RANGE, HeldPiece, MAX_SECTION_TITLE_CHARS,
    MAX_SHORT_NAME_CHARS, MAX_STRINGS, MAX_TRACK_NAME_CHARS, MAX_TRACKS, MAX_TRANSPOSE, ScaleScope,
    StringStep,
};
pub use effects::{
    AccentKind, BEND_MAX_POSITION, BEND_MAX_VALUE, BeatEffect, Bend, BendKind, BendPoint,
    BendShape, Harmonic, HarmonicKind, Legato, MAX_BEND_POINTS, NoteEffect, OctaveSign, SlapKind,
    SlideKind, Stroke, StrokeDirection, StrokeKind, Vibrato, Whammy, WhammyShape,
};
pub use error::ModelError;
pub use grace::{Grace, GraceSpeed};
pub use gscore_gp::Highlight;
pub use gscore_gp::NewBackingTrack;
pub use gscore_gp::page::{PAGE_LINE_SIZES, PageAlign, PageLine, PageLineKind};
pub use gscore_gp::{BeamJoin, TempoMark};
pub use gscore_gp::{LastLine, LineBars, LineRules, SectionStart};
pub use gscore_gp::{MarkEnds, MarkKind, StaffLine};
pub use gscore_gp::{MidiAction, MidiMessage, MidiPoint};
pub use instrument::{DRUM_KITS, InstrumentKind, InstrumentSymbol, drum_kit_name, program_name};
pub use issues::{Issue, IssueKind};
pub use lyrics::{LYRIC_LINES, LyricLine, LyricSyllable, MAX_LYRIC_LINE_CHARS};
pub use marks::{Direction, Feel, Fermata, fermatas_text};
pub use media::{EmbeddedAudio, EmbeddedSyncPoint};
pub use merge::{
    BarOrigin, Choice, ConflictKind, Merge, MergeConflict, TrackOrigin, merge as merge_songs,
    merge_two,
};
pub use metadata::{
    MAX_SONG_NOTES_CHARS, MAX_SONG_TEXT_CHARS, MAX_TEMPO, SONG_TEXT_FIELDS, SongInfo, SongTextField,
};
pub use moved_marks::{BeatMark, MARK_PLACE_RANGE, MarkPlace};
pub use page::{
    BarNumbers, LyricPlace, MAX_BARS_PER_SYSTEM, MAX_FIRST_INDENT_MM, MAX_LINE_SPACE,
    MAX_MARGIN_MM, Margins, PAGE_SIZE_MM, PageSetup, PaperSize, SCALE_RANGE, SystemBreak,
    TabRhythm,
};
pub use pedal::{PedalSpan, PedalSpot};
pub use playback::{MASTER_UNITY, MasterMix, Repeat, RepeatGroup, TrackSound};
pub use position::{
    BeatIndex, BeatPosition, Fret, MeasureIndex, Pitch, StaffIndex, StringNumber, TrackIndex,
    VoiceIndex,
};
pub use rasgueado::{Rasgueado, RasgueadoStroke};
pub use score_views::{MAX_SCORE_VIEWS, MAX_VIEW_NAME_CHARS, ScoreView, ViewTrack};
pub use signs::{Barre, Golpe, Ornament};
pub use song::Song;
pub use sound::{MixPoint, MixTarget, SoundEntry, SoundSwitch};
pub use spelling::{Accidental, Spelling};
pub use staff_view::StaffView;
pub use style::{Clef, KeySignature, Section, SimileMark, TrackColor, TrackStaves};
pub use techniques::{
    ChordDiagram, Fade, Finger, Hairpin, Hand, MAX_BEAT_TEXT_CHARS, TremoloSpeed, Trill,
    TrillSpeed, Wah,
};
pub use tuning::{COMMON_TUNINGS, CommonTuning, MAX_TUNING_NAME, recognize as tuning_name};
pub use views::{
    BeatKind, BeatView, MeasureView, NoteKind, NoteView, StringTuning, TrackView, VoiceView,
    track_name_in_binary_formats,
};
