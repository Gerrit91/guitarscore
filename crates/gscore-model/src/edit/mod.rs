//! Checked editing methods on [`Song`].
//!
//! Every method validates the request and is transactional (AGENTS.md rule 8): a failed
//! edit leaves the song exactly as it was. Note and beat edits work on a copy of the one
//! measure they touch ([`Song::edit_measure`]); measure insertion and removal check
//! everything before they change anything ([`Song::edit_structure`]). Neither copies the
//! whole song, so an edit takes as long in a long song as in a short one.
//!
//! Each successful method returns a [`Change`]. Keep it and call [`Song::revert`] to undo
//! the edit. The change is opaque: its data stays behind the model boundary, and
//! `gscore-edit` only has to keep it in its undo history.

mod anchors;
mod bar_rests;
mod beat_anchors;
mod beat_flags;
mod beats;
mod chord;
mod design;
mod dynamics;
mod effect_edits;
mod file_lines;
mod grand_staff;
mod headers;
mod keep_pitch;
pub(crate) mod line_rules;
pub(crate) mod measures;
mod mix;
mod new_strings;
mod notes;
mod paste;
pub use bar_rests::WrongBar;
pub use keep_pitch::{OpenStrings, keep_pitch};
pub use paste::CopiedBeat;
pub use refinger::{NeckArea, Refingering};
mod master_automation;
mod midi_points;
mod mix_automation;
mod page;
mod pedals;
mod refinger;
mod song;
mod sound_automation;
mod strings;
pub use strings::StringStep;
pub use transpose_passage::{PassageParts, TransposeBy};
mod tempo_automation;
mod tied_bends;
mod tracks;
mod transpose_passage;
mod views;
mod voices;

pub use crate::validate::MAX_STRINGS;
pub use design::{DESIGN_SCALE_RANGE, DESIGN_SPACING_RANGE, ScaleScope};
pub use headers::MAX_SECTION_TITLE_CHARS;
pub(crate) use page::{line_starts, system_break, systems_layout};
pub use tempo_automation::TempoChange;
pub use tied_bends::HeldPiece;
pub use tracks::{MAX_SHORT_NAME_CHARS, MAX_TRACK_NAME_CHARS, MAX_TRACKS};

use gscore_gp::{
    Beat as GpBeat, BeatStatus, Duration as GpDuration, Measure as GpMeasure,
    MeasureHeader as GpMeasureHeader, MidiChannel as GpMidiChannel, Note as GpNote, Song as GpSong,
    Track as GpTrack, Voice as GpVoice,
};

use crate::duration::NoteValue;
use crate::error::ModelError;
use crate::position::{BeatPosition, Fret, MeasureIndex, StringNumber, TrackIndex};
use crate::song::Song;
use anchors::{Anchors, BarEdit};
use tracks::{MixFlag, NotationTranspose};

/// An applied edit, kept so it can be undone with [`Song::revert`].
#[must_use = "keep the change to undo the edit"]
#[derive(Debug)]
pub struct Change {
    kind: ChangeKind,
}

impl Change {
    /// The change of one lyric line, for [`Song::set_lyric_line`].
    pub(crate) fn lyric_line(
        track: TrackIndex,
        previous_lyrics: gscore_gp::Lyrics,
        previous_track_lines: Vec<(u8, u16, String)>,
        previous_beats: Vec<(BeatPosition, Vec<String>)>,
    ) -> Self {
        Change {
            kind: ChangeKind::LyricLine {
                track,
                previous_lyrics: Box::new(previous_lyrics),
                previous_track_lines,
                previous_beats,
            },
        }
    }

    /// The change of a beat's chord diagram.
    pub(crate) fn chord_diagram(
        at: BeatPosition,
        previous: Option<crate::techniques::ChordDiagram>,
    ) -> Self {
        Change {
            kind: ChangeKind::ChordDiagram {
                at,
                previous: previous.map(Box::new),
            },
        }
    }
}

/// What an edit changed, with the data needed to put it back.
/// A GP7 track's RSE sound as the file had it (`<Sounds>` and `<AudioEngineState>`),
/// kept by an instrument change so undo can bring it back.
#[derive(Debug)]
struct RseSound {
    sounds: Option<String>,
    audio_engine: Option<String>,
    /// The track's own sound in its list of sounds, if it has one.
    own: Option<gscore_gp::SoundEntry>,
}

impl RseSound {
    /// Takes the RSE sound off `track`: it was chosen for the instrument the track had,
    /// and a GP7 save would otherwise keep playing it in Guitar Pro.
    fn take(track: &mut gscore_gp::Track) -> Self {
        let own = track.sound_entries.first().cloned();
        if let Some(entry) = track.sound_entries.first_mut() {
            // Without a program of its own it plays the track's.
            entry.program = None;
            forget_instrument(entry);
        }
        RseSound {
            sounds: track.gpif_sounds.take(),
            audio_engine: track.gpif_audio_engine.take(),
            own,
        }
    }

    /// Gives `track` this sound again.
    fn restore(&self, track: &mut gscore_gp::Track) {
        track.gpif_sounds.clone_from(&self.sounds);
        track.gpif_audio_engine.clone_from(&self.audio_engine);
        if let (Some(entry), Some(own)) = (track.sound_entries.first_mut(), &self.own) {
            entry.clone_from(own);
        }
    }

    /// The bytes it keeps, for the undo history's budget.
    fn size(&self) -> usize {
        self.sounds
            .as_ref()
            .map_or(0, String::len)
            .saturating_add(self.audio_engine.as_ref().map_or(0, String::len))
            .saturating_add(
                self.own
                    .as_ref()
                    .map_or(0, |own| own.name.len().saturating_add(own.path.len())),
            )
    }
}

/// Takes the Guitar Pro instrument off a sound that gets another program: a save then names
/// the instrument that fits the program. The sound keeps its name.
fn forget_instrument(entry: &mut gscore_gp::SoundEntry) {
    entry.path.clear();
    entry.role = None;
}

#[derive(Debug)]
enum ChangeKind {
    /// A note was added or replaced; `previous` is what was on the string before.
    NoteSet {
        at: BeatPosition,
        string: StringNumber,
        previous: Option<Box<GpNote>>,
        previous_status: BeatStatus,
    },
    /// A note was removed. Clearing the last note turns the beat into a rest.
    NoteCleared {
        at: BeatPosition,
        /// Its place among the beat's notes (a drum chord has several on one string).
        index: usize,
        note: Box<GpNote>,
        previous_status: BeatStatus,
    },
    /// A beat's length changed.
    DurationSet {
        at: BeatPosition,
        previous: GpDuration,
    },
    /// A rest beat was inserted before `at.beat`; `created_voice` (the first voice created)
    /// if the insertion had to
    /// create the voice (a measure imported without voices).
    BeatInserted {
        at: BeatPosition,
        count: usize,
        /// The redo command retains the pasted music.
        retained: usize,
        /// The voice index created for the beat, if it had to be.
        created_voice: Option<usize>,
    },
    /// The beat at `at.beat` was removed.
    BeatRemoved {
        at: BeatPosition,
        beat: Box<GpBeat>,
    },
    /// A measure was inserted at `at` in every track.
    /// `score_layout` is the multitrack line layout as it was (here and below).
    MeasureInserted {
        at: MeasureIndex,
        score_layout: Option<String>,
    },
    /// `change` moved what names bars by their number too; `before` has it as it was.
    WithAnchors {
        change: Box<Change>,
        before: Box<Anchors>,
    },
    /// Measures were removed at `at`, one from every staff of every track (in that order),
    /// plus the measure header.
    MeasureRemoved {
        at: MeasureIndex,
        score_layout: Option<String>,
        header: Box<GpMeasureHeader>,
        measures: Vec<GpMeasure>,
    },
    /// A track was inserted at `at`; `channel` is the MIDI channel appended for it.
    TrackInserted {
        at: TrackIndex,
        channel: Option<usize>,
    },
    /// The track at `at` was removed.
    TrackRemoved {
        at: TrackIndex,
        track: Box<GpTrack>,
        /// Where the tempo changes on its beats went.
        tempos: gscore_gp::MovedTempos,
        /// The song's lyrics before, when the removal changed them (they were on the
        /// track and went with it, or on a later one and moved down).
        lyrics: Option<Box<gscore_gp::Lyrics>>,
    },
    /// The track at `from` moved to `to`.
    TrackMoved {
        from: TrackIndex,
        to: TrackIndex,
    },
    /// `count` measures moved from `from` to start at `to`, in every track.
    MeasuresMoved {
        from: MeasureIndex,
        count: usize,
        to: MeasureIndex,
        score_layout: Option<String>,
    },
    /// A track's name changed.
    TrackRenamed {
        at: TrackIndex,
        previous: String,
    },
    /// A track's short name changed.
    TrackShortName {
        at: TrackIndex,
        previous: String,
    },
    /// A track's color changed.
    TrackColor {
        at: TrackIndex,
        previous: i32,
    },
    /// The instrument symbol drawn for a track changed.
    TrackSymbol {
        at: TrackIndex,
        previous: Option<String>,
    },
    /// The instrument a track is changed, and with it how it is stored for Guitar Pro.
    TrackInstrument {
        at: TrackIndex,
        previous_type: Option<String>,
        previous_name: Option<String>,
        previous_transpose: NotationTranspose,
        /// Its icon and playing style.
        previous_playback: Vec<String>,
    },
    /// A track's own sound state (GuitarScore's opaque payload) changed.
    TrackSoundState {
        at: TrackIndex,
        previous: Option<String>,
    },
    /// A track's sounds (their names, paths and programs) or the switches between them
    /// changed; both are kept as they were before the edit.
    SoundAutomation {
        at: TrackIndex,
        /// As the track stored them: none for a song that names no sounds.
        previous_entries: Vec<gscore_gp::SoundEntry>,
        previous_switches: Vec<(MeasureIndex, Vec<gscore_gp::SoundSwitch>)>,
        /// The track's GP7 program before (sound 0's).
        previous_program: Option<i32>,
    },
    /// One bar's sound switches changed; `previous` is the bar's switches before.
    SoundPointChanged {
        at: TrackIndex,
        measure: MeasureIndex,
        previous: Vec<gscore_gp::SoundSwitch>,
    },
    /// The master's volume or pan changes changed or were switched on or off.
    MasterPoints {
        previous: Vec<gscore_gp::model::song::MasterEffectInfo>,
        previous_mix: Option<(f32, f32)>,
    },
    /// A tempo change was set or removed.
    TempoPoint {
        measure: MeasureIndex,
        previous: Box<gscore_gp::TempoEdit>,
    },
    /// A track's volume or pan changes were switched on or off; `previous` is the list of what
    /// was off.
    MixPointsSwitched {
        at: TrackIndex,
        previous: Option<String>,
    },
    /// The volume and pan changes of a bar changed.
    MixPointsChanged {
        at: TrackIndex,
        measure: MeasureIndex,
        previous: Vec<gscore_gp::MixPoint>,
    },
    /// The sustain pedal marks of some bars of a track changed.
    PedalsChanged {
        at: TrackIndex,
        previous: Vec<(usize, Vec<gscore_gp::PedalMark>)>,
    },
    /// One bar's messages for the MIDI device changed.
    MidiPointsChanged {
        at: TrackIndex,
        measure: MeasureIndex,
        previous: Vec<gscore_gp::MidiPoint>,
    },
    /// The song-wide sound state (GuitarScore's opaque payload: the mixer's buses, ...)
    /// changed.
    SongSoundState {
        previous: Option<String>,
    },
    /// The recording/video source and its sync points changed.
    SongMediaState {
        previous: Option<String>,
    },
    /// The score views changed; `previous` is the whole list.
    ScoreViews {
        previous: Vec<crate::score_views::StoredView>,
    },
    /// Whether a track is shown when all are shown together changed.
    TrackVisible {
        at: TrackIndex,
        previous: bool,
    },
    MultiVoice {
        previous: bool,
    },
    /// A track's mute or solo flag changed.
    TrackLetRing {
        at: TrackIndex,
        previous: bool,
    },
    TrackFlag {
        at: TrackIndex,
        flag: MixFlag,
        previous: bool,
    },
    /// A track's General MIDI program changed.
    TrackProgram {
        at: TrackIndex,
        previous: Option<i32>,
        /// The GP7 sound the track had, when the instrument changed and it was dropped.
        previous_rse: Option<RseSound>,
    },
    /// A track became (or stopped being) a drum kit, which also changes its GP7
    /// instrument type and name.
    TrackDrums {
        at: TrackIndex,
        previous: bool,
        previous_type: Option<String>,
        previous_name: Option<String>,
        /// The staff switches the track had (notation, tablature, slash): a new kit starts
        /// on its percussion staff alone.
        previous_staves: (bool, bool, bool),
        /// The GP7 sound the track had, when it became or stopped being a kit and it was
        /// dropped.
        previous_rse: Option<RseSound>,
        previous_transpose: NotationTranspose,
    },
    /// How a track's instrument is written changed.
    TrackNotationTranspose {
        at: TrackIndex,
        previous: NotationTranspose,
    },
    /// A track's capo fret changed.
    TrackCapo {
        at: TrackIndex,
        previous: i32,
    },
    /// The page setup changed.
    PageSetup {
        previous: Box<gscore_gp::page::PageSetup>,
    },
    /// A line around the music changed.
    PageLine {
        previous: Box<gscore_gp::page::PageLineBefore>,
    },
    /// A measure's line or page break changed.
    SystemBreak {
        track: TrackIndex,
        measure: MeasureIndex,
        previous: gscore_gp::LineBreak,
    },
    /// The line breaks of all tracks shown together changed; `previous` is the systems
    /// layout before.
    ScoreLineBreaks {
        previous: Option<String>,
    },
    /// The rules of the song's lines changed.
    LineRules {
        previous: Option<gscore_gp::LineRules>,
        previous_views: Vec<(gscore_gp::LineView, gscore_gp::LineRules)>,
        previous_sources: Vec<(gscore_gp::LineView, gscore_gp::LineSource)>,
        previous_hand: Vec<gscore_gp::HandLine>,
    },
    /// A track's bars-per-line limit changed.
    BarsPerSystem {
        track: TrackIndex,
        previous: Option<u8>,
    },
    /// A track's string count and tuning changed.
    TrackStrings {
        at: TrackIndex,
        previous: Vec<(i8, i8)>,
        previous_has_tuning: bool,
        previous_label: Option<String>,
    },
    /// One string's open pitch changed.
    TrackStringPitch {
        at: TrackIndex,
        string: StringNumber,
        previous: i8,
        previous_has_tuning: bool,
        previous_label: Option<String>,
    },
    /// One text field of the song changed.
    SongText {
        field: crate::metadata::SongTextField,
        previous: String,
    },
    /// The initial tempo changed; `previous_first` is measure 1's tempo when it had one
    /// (GP6 and later store the initial tempo there too) and was changed with it.
    SongTempo {
        previous: i16,
        /// Whether it was not shown.
        previous_hidden: bool,
        previous_first: Option<i32>,
    },
    /// A beat's text changed; `previous` is the text before.
    BeatText {
        at: BeatPosition,
        previous: String,
    },
    /// A beat became a grace beat or an ordinary one; `previous` is what it was.
    GraceBeat {
        at: BeatPosition,
        previous: bool,
        /// Each note's own grace note, which neither kind of beat keeps.
        graces: Vec<Option<gscore_gp::GraceEffect>>,
    },
    /// A bar's width scale changed (Guitar Pro's design mode); `previous` is the scale the
    /// file had, `None` for the natural width.
    MeasureScale {
        scope: ScaleScope,
        measure: MeasureIndex,
        previous: Option<f32>,
    },
    /// A beat column's offset changed; `previous` is the offset before.
    BeatSpacing {
        at: BeatPosition,
        previous: Option<f32>,
    },
    /// A mark of a beat was moved by hand; `previous` are the beat's moved marks before.
    MovedMarks {
        at: BeatPosition,
        previous: Vec<gscore_gp::MovedMark>,
    },
    /// A lyric line changed; `previous` is its starting measure and text before.
    LyricLine {
        track: TrackIndex,
        /// The song's lyrics (the lyric track's lines and which track that is).
        previous_lyrics: Box<gscore_gp::Lyrics>,
        /// The track's own typed lines.
        previous_track_lines: Vec<(u8, u16, String)>,
        previous_beats: Vec<(BeatPosition, Vec<String>)>,
    },
    /// A beat's chord diagram changed.
    ChordDiagram {
        at: BeatPosition,
        previous: Option<Box<crate::techniques::ChordDiagram>>,
    },
    /// All notes of a beat changed (it was made a rest, or tremolo picked); as they were.
    BeatNotes {
        at: BeatPosition,
        previous_status: BeatStatus,
        notes: Vec<GpNote>,
    },
    /// A note became (or stopped being) a tie, with the tie-fill marks it had before.
    NoteTie {
        at: BeatPosition,
        string: StringNumber,
        previous: gscore_gp::NoteType,
        previous_chain: u64,
        previous_filled: bool,
    },
    /// A beat's dynamic changed; `previous` holds its notes' velocities, in note order.
    BeatDynamic {
        at: BeatPosition,
        previous: Vec<i16>,
    },
    /// A note became (or stopped being) a dead note.
    NoteDead {
        at: BeatPosition,
        string: StringNumber,
        previous: gscore_gp::NoteType,
    },
    /// One effect of a note changed; `previous` is the note's whole effect block, and the
    /// color behind it is beside that.
    NoteEffect {
        at: BeatPosition,
        string: StringNumber,
        previous: Box<gscore_gp::NoteEffect>,
        highlight: Option<crate::Highlight>,
    },
    /// How a note and the ones tied to it are written changed.
    Accidentals {
        string: StringNumber,
        previous: Vec<crate::spelling::StoredSpelling>,
    },
    /// One effect of a beat changed; `previous` is the beat's whole effect block, and the
    /// octave sign, the signs (hairpin, wah, barre, stem...) and the beam settings the beat
    /// keeps beside it.
    BeatEffect {
        at: BeatPosition,
        previous: Box<gscore_gp::BeatEffects>,
        octave: gscore_gp::Octave,
        kept: Box<gscore_gp::GpifBeatKept>,
        x_properties: Vec<gscore_gp::XProperty>,
        highlight: Option<crate::Highlight>,
    },
    /// A measure's tempo changed; at measure 1 the song's initial tempo changed too.
    MeasureTempo {
        measure: MeasureIndex,
        previous: i32,
        /// Whether it was not shown.
        previous_hidden: bool,
        previous_initial: Option<i16>,
        /// The tempo changes the bar before kept at its very end (the same instant), which
        /// the new tempo replaces.
        previous_end_tempos: Vec<(f32, i16)>,
    },
    /// A measure's time signature changed, in the header and every track, and the bar's own
    /// beam groups (in its layout properties) went.
    TimeSignature {
        measure: MeasureIndex,
        previous_header: gscore_gp::TimeSignature,
        previous_properties: Vec<gscore_gp::XProperty>,
        previous_measures: Vec<gscore_gp::TimeSignature>,
    },
    /// A measure's key signature changed, in the header and every track.
    KeySignature {
        measure: MeasureIndex,
        previous_header: gscore_gp::KeySignature,
        previous_measures: Vec<gscore_gp::KeySignature>,
    },
    /// A measure's section marker changed.
    Section {
        measure: MeasureIndex,
        previous: Option<gscore_gp::Marker>,
    },
    /// A measure's repeat signs and alternative endings changed; `previous` is
    /// `(repeat_open, repeat_close, repeat_alternative)`.
    Repeat {
        measure: MeasureIndex,
        previous: (bool, i8, u8),
    },
    /// Whether a measure ends with a double barline changed.
    DoubleBar {
        measure: MeasureIndex,
        previous: bool,
    },
    /// A measure's feel changed; `previous` is its triplet feel, `previous_initial` the
    /// song's (set with the first measure's).
    Feel {
        measure: MeasureIndex,
        previous: gscore_gp::TripletFeel,
        previous_initial: Option<gscore_gp::TripletFeel>,
    },
    /// A measure's navigation signs changed; `previous` is the whole list.
    Directions {
        measure: MeasureIndex,
        previous: Vec<gscore_gp::DirectionSign>,
    },
    /// A measure's fermatas changed; `previous` is the whole list.
    Fermata {
        measure: MeasureIndex,
        previous: Vec<(String, String, String)>,
    },
    /// Whether the first bar is a pickup bar changed.
    Pickup {
        previous: bool,
    },
    /// A measure's free-time (no metronome) switch changed.
    FreeTime {
        measure: MeasureIndex,
        previous: bool,
    },
    /// The clef changed from a measure on; `previous` is the clef of each of the bars it
    /// changed in and whether the file stored one.
    Clef {
        track: TrackIndex,
        measure: MeasureIndex,
        previous: Vec<(crate::style::Clef, bool)>,
    },
    /// A measure's bar-repetition (simile) mark changed; `previous` is its stored value.
    SimileMark {
        track: TrackIndex,
        measure: MeasureIndex,
        previous: Option<String>,
    },
    /// A track's notation, tab and slash switches changed; `previous` is
    /// `(notation, tablature, slash)`.
    TrackStaves {
        at: TrackIndex,
        previous: (bool, bool, bool),
    },
    /// A track got another number of staves, or other strings for the same notes; `previous` is
    /// what it had.
    Staves {
        at: TrackIndex,
        previous: Box<grand_staff::StavesBefore>,
    },
    /// What the song sounds like was transposed; `previous` is each changed track's
    /// transposition in semitones before the edit, `previous_active` the on/off switch.
    SongTranspose {
        previous: Vec<(TrackIndex, i32)>,
        previous_active: bool,
    },
    /// The transposition was switched on or off (a listening aid, not part of the file).
    TransposeActive {
        previous: bool,
    },
    /// Notes were moved on the fretboard; `previous` is the notes each changed beat had.
    NotesTransposed {
        previous: Vec<(BeatPosition, Vec<gscore_gp::Note>)>,
    },
    /// The voices of one bar were written anew; `previous` are their beats before.
    BarVoices {
        at: BeatPosition,
        previous: Vec<gscore_gp::Voice>,
    },
    /// The master volume and pan changed (`None`: the song had none).
    MasterMix {
        previous: Option<(f32, f32)>,
    },
    /// Several changes made as one edit, undone in reverse order.
    Batch {
        changes: Vec<Change>,
    },
    /// A track's volume or pan changed. `previous_channel` is the channel the track used
    /// before; `added` is the channel appended for it when it had to stop sharing one.
    TrackMix {
        at: TrackIndex,
        previous_channel: usize,
        /// The track's MIDI port before (it follows the channel it is put on).
        previous_port: u8,
        previous: GpMidiChannel,
        added: Option<usize>,
        /// How many channels the song had before; undo trims any channel (and padding)
        /// this edit appended.
        previous_channel_count: usize,
    },
}

impl Change {
    /// About how many bytes this change keeps in memory (for an undo history capped by
    /// memory). An estimate: the sizes of the kept notes, beats and measures, not their
    /// text or allocator overhead.
    pub fn size_estimate(&self) -> usize {
        let base = size_of::<Change>();
        let extra = match &self.kind {
            ChangeKind::NoteSet { previous, .. } => {
                previous.as_ref().map_or(0, |_| size_of::<GpNote>())
            }
            ChangeKind::NoteCleared { .. } => size_of::<GpNote>(),
            ChangeKind::DurationSet { .. }
            | ChangeKind::GraceBeat { .. }
            | ChangeKind::TrackVisible { .. }
            | ChangeKind::MultiVoice { .. } => 0,
            ChangeKind::BeatInserted { retained, .. } => *retained,
            ChangeKind::BeatRemoved { beat, .. } => beat_size(beat),
            ChangeKind::WithAnchors { change, before } => {
                change.size_estimate().saturating_add(before.size())
            }
            ChangeKind::MeasureInserted { score_layout, .. }
            | ChangeKind::MeasuresMoved { score_layout, .. } => {
                score_layout.as_ref().map_or(0, String::len)
            }
            ChangeKind::MeasureRemoved {
                measures,
                score_layout,
                ..
            } => size_of::<GpMeasureHeader>()
                .saturating_add(measures.iter().map(measure_size).sum())
                .saturating_add(score_layout.as_ref().map_or(0, String::len)),
            ChangeKind::NotesTransposed { previous } => previous
                .iter()
                .map(|(_, notes)| notes.len().saturating_mul(size_of::<gscore_gp::Note>()))
                .sum(),
            ChangeKind::Staves { previous, .. } => {
                let bars = previous.bars().map(measure_size);
                bars.fold(0_usize, usize::saturating_add)
            }
            ChangeKind::BarVoices { previous, .. } => {
                let beats = previous.iter().flat_map(|voice| &voice.beats);
                beats.map(beat_size).fold(0_usize, usize::saturating_add)
            }
            ChangeKind::TrackRenamed { previous, .. }
            | ChangeKind::TrackShortName { previous, .. } => previous.len(),
            ChangeKind::TrackSymbol { previous, .. } => previous.as_ref().map_or(0, String::len),
            ChangeKind::TrackInstrument {
                previous_type,
                previous_name,
                previous_playback,
                ..
            } => {
                let names = previous_type.iter().chain(previous_name);
                let sizes = names.chain(previous_playback).map(String::len);
                sizes.fold(0_usize, usize::saturating_add)
            }
            ChangeKind::TrackSoundState { previous, .. }
            | ChangeKind::SongSoundState { previous }
            | ChangeKind::SongMediaState { previous } => previous.as_ref().map_or(0, String::len),
            ChangeKind::SoundAutomation {
                previous_entries,
                previous_switches,
                ..
            } => previous_entries
                .iter()
                .map(|entry| {
                    entry
                        .name
                        .len()
                        .saturating_add(entry.path.len())
                        .saturating_add(entry.role.as_ref().map_or(0, String::len))
                })
                .sum::<usize>()
                .saturating_add(
                    previous_switches
                        .iter()
                        .map(|(_, switches)| {
                            switches.len().saturating_mul(
                                size_of::<gscore_gp::SoundSwitch>()
                                    .saturating_add(size_of::<String>()),
                            )
                        })
                        .sum(),
                ),
            ChangeKind::MasterPoints { previous, .. } => previous
                .iter()
                .map(|effect| {
                    let points = effect.automations.len();
                    points.saturating_mul(size_of::<gscore_gp::model::song::MasterAutomation>())
                })
                .sum(),
            ChangeKind::TempoPoint { previous, .. } => previous.size(),
            ChangeKind::MixPointsSwitched { previous, .. } => {
                previous.as_ref().map_or(0, String::len)
            }
            ChangeKind::MixPointsChanged { previous, .. } => previous
                .len()
                .saturating_mul(size_of::<gscore_gp::MixPoint>()),
            ChangeKind::MidiPointsChanged { previous, .. } => previous
                .iter()
                .map(|point| {
                    size_of_val(point).saturating_add(size_of_val(point.messages.as_slice()))
                })
                .sum(),
            ChangeKind::PedalsChanged { previous, .. } => previous
                .iter()
                .map(|(_, marks)| size_of_val(marks.as_slice()))
                .sum(),
            ChangeKind::SoundPointChanged { previous, .. } => previous.len().saturating_mul(
                size_of::<gscore_gp::SoundSwitch>().saturating_add(size_of::<String>()),
            ),
            ChangeKind::TrackRemoved {
                track,
                tempos,
                lyrics,
                ..
            } => track_size(track)
                .saturating_add(tempos.size())
                .saturating_add(lyrics.as_ref().map_or(0, |lyrics| {
                    lyrics.lines.iter().map(|line| line.2.len()).sum()
                })),
            ChangeKind::TrackProgram {
                previous,
                previous_rse,
                ..
            } => previous
                .map_or(0, |_| size_of::<i32>())
                .saturating_add(previous_rse.as_ref().map_or(0, RseSound::size)),
            ChangeKind::TrackDrums {
                previous_type,
                previous_name,
                previous_rse,
                ..
            } => previous_type
                .as_ref()
                .map_or(0, String::len)
                .saturating_add(previous_name.as_ref().map_or(0, String::len))
                .saturating_add(previous_rse.as_ref().map_or(0, RseSound::size)),
            ChangeKind::TrackStrings {
                previous,
                previous_label,
                ..
            } => previous
                .len()
                .saturating_mul(size_of::<(i8, i8)>())
                .saturating_add(previous_label.as_ref().map_or(0, String::len)),
            ChangeKind::TrackStringPitch { previous_label, .. } => {
                previous_label.as_ref().map_or(0, String::len)
            }
            ChangeKind::SongText { previous, .. } | ChangeKind::BeatText { previous, .. } => {
                previous.len()
            }
            ChangeKind::LyricLine {
                previous_lyrics,
                previous_track_lines,
                previous_beats,
                ..
            } => previous_lyrics
                .lines
                .iter()
                .chain(previous_track_lines)
                .map(|(_, _, text)| text.len().saturating_add(size_of::<(u8, u16, String)>()))
                .sum::<usize>()
                .saturating_add(
                    previous_beats
                        .iter()
                        .map(|(_, texts)| {
                            texts
                                .iter()
                                .map(|text| text.len().saturating_add(size_of::<String>()))
                                .sum::<usize>()
                        })
                        .sum::<usize>(),
                ),
            ChangeKind::ChordDiagram { previous, .. } => previous.as_ref().map_or(0, |diagram| {
                diagram
                    .name
                    .len()
                    .saturating_add(diagram.frets.len().saturating_mul(size_of::<(u8, i8)>()))
            }),
            ChangeKind::SongTempo { .. } => 0,
            ChangeKind::BeatNotes { notes, .. } => notes.len().saturating_mul(size_of::<GpNote>()),
            ChangeKind::NoteTie { .. } | ChangeKind::NoteDead { .. } => 0,
            ChangeKind::BeatDynamic { previous, .. } => {
                previous.len().saturating_mul(size_of::<i16>())
            }
            ChangeKind::NoteEffect { .. } => size_of::<gscore_gp::NoteEffect>(),
            ChangeKind::Accidentals { previous, .. } => previous
                .len()
                .saturating_mul(size_of::<gscore_gp::KeptPitch>()),
            ChangeKind::BeatEffect { x_properties, .. } => size_of::<gscore_gp::BeatEffects>()
                .saturating_add(size_of::<gscore_gp::GpifBeatKept>())
                .saturating_add(
                    x_properties
                        .len()
                        .saturating_mul(size_of::<gscore_gp::XProperty>()),
                ),
            ChangeKind::MeasureTempo {
                previous_end_tempos,
                ..
            } => previous_end_tempos
                .len()
                .saturating_mul(size_of::<(f32, i16)>()),
            ChangeKind::TimeSignature {
                previous_measures, ..
            } => previous_measures
                .len()
                .saturating_mul(size_of::<gscore_gp::TimeSignature>()),
            ChangeKind::KeySignature {
                previous_measures, ..
            } => previous_measures
                .len()
                .saturating_mul(size_of::<gscore_gp::KeySignature>()),
            ChangeKind::Section { previous, .. } => {
                previous.as_ref().map_or(0, |marker| marker.title.len())
            }
            ChangeKind::TrackStaves { .. } | ChangeKind::MasterMix { .. } => 0,
            ChangeKind::Repeat { .. }
            | ChangeKind::DoubleBar { .. }
            | ChangeKind::Feel { .. }
            | ChangeKind::Pickup { .. }
            | ChangeKind::FreeTime { .. }
            | ChangeKind::SimileMark { .. } => 0,
            ChangeKind::Clef { previous, .. } => previous
                .len()
                .saturating_mul(size_of::<(crate::style::Clef, bool)>()),
            ChangeKind::Directions { previous, .. } => previous.len(),
            ChangeKind::ScoreViews { previous } => {
                previous
                    .iter()
                    .map(|view| {
                        view.name.len().saturating_add(
                            view.tracks
                                .len()
                                .saturating_mul(size_of::<(u64, crate::TrackStaves)>()),
                        )
                    })
                    .sum()
            }
            ChangeKind::Fermata { previous, .. } => previous
                .iter()
                .map(|(kind, offset, length)| {
                    kind.len()
                        .saturating_add(offset.len())
                        .saturating_add(length.len())
                })
                .sum(),
            ChangeKind::Batch { changes } => changes
                .iter()
                .map(Change::size_estimate)
                .fold(0_usize, usize::saturating_add),
            ChangeKind::MeasureScale { .. }
            | ChangeKind::BeatSpacing { .. }
            | ChangeKind::MovedMarks { .. }
            | ChangeKind::TrackInserted { .. }
            | ChangeKind::TrackMoved { .. }
            | ChangeKind::TrackColor { .. }
            | ChangeKind::TrackFlag { .. }
            | ChangeKind::TrackLetRing { .. }
            | ChangeKind::TrackNotationTranspose { .. }
            | ChangeKind::TrackCapo { .. }
            | ChangeKind::SongTranspose { .. }
            | ChangeKind::TransposeActive { .. }
            | ChangeKind::SystemBreak { .. }
            | ChangeKind::BarsPerSystem { .. }
            | ChangeKind::TrackMix { .. } => 0,
            ChangeKind::ScoreLineBreaks { previous } => previous.as_ref().map_or(0, String::len),
            ChangeKind::LineRules {
                previous_views,
                previous_sources,
                previous_hand,
                ..
            } => size_of_val(previous_views.as_slice())
                .saturating_add(size_of_val(previous_sources.as_slice()))
                .saturating_add(size_of_val(previous_hand.as_slice())),
            ChangeKind::PageSetup { .. } => size_of::<gscore_gp::page::PageSetup>(),
            ChangeKind::PageLine { .. } => size_of::<gscore_gp::page::PageLineBefore>(),
        };
        base.saturating_add(extra)
    }

    /// Combines several changes into one undoable edit (a paste, a palette action that
    /// touches many beats). Undoing it reverts the parts in reverse order.
    pub fn batch(changes: Vec<Change>) -> Change {
        Change {
            kind: ChangeKind::Batch { changes },
        }
    }
}

/// About how many bytes a beat and its notes take.
fn beat_size(beat: &GpBeat) -> usize {
    size_of::<GpBeat>().saturating_add(beat.notes.len().saturating_mul(size_of::<GpNote>()))
}

/// About how many bytes a track, its name and every staff's measures take.
fn track_size(track: &GpTrack) -> usize {
    size_of::<GpTrack>()
        .saturating_add(track.name.len())
        .saturating_add(track.all_measures().map(measure_size).sum())
}

/// About how many bytes a measure and its beats take.
fn measure_size(measure: &GpMeasure) -> usize {
    let beats: usize = measure
        .voices
        .iter()
        .flat_map(|voice| &voice.beats)
        .map(beat_size)
        .sum();
    size_of::<GpMeasure>()
        .saturating_add(measure.voices.len().saturating_mul(size_of::<GpVoice>()))
        .saturating_add(beats)
}

impl Song {
    /// Sets a normal note at `fret` on `string` of the beat at `at`, replacing any note
    /// already on that string but keeping its effects. The beat becomes a normal beat.
    pub fn set_note(
        &mut self,
        at: BeatPosition,
        string: StringNumber,
        fret: Fret,
    ) -> Result<Change, ModelError> {
        notes::set(self, at, string, fret)
    }

    /// Removes the note on `string` of the beat at `at`. If it was the last note, the beat
    /// becomes a rest, which is what Guitar Pro stores for a beat without notes.
    pub fn clear_note(
        &mut self,
        at: BeatPosition,
        string: StringNumber,
    ) -> Result<Change, ModelError> {
        notes::clear(self, at, string)
    }

    /// Sets the length of the beat at `at`.
    pub fn set_duration(
        &mut self,
        at: BeatPosition,
        length: NoteValue,
    ) -> Result<Change, ModelError> {
        beats::set_duration(self, at, length)
    }

    /// Inserts a rest beat with the given length before `at.beat`. `at.beat` may be one
    /// past the voice's last beat to append.
    pub fn insert_beat(
        &mut self,
        at: BeatPosition,
        length: NoteValue,
    ) -> Result<Change, ModelError> {
        self.keep_sync_points(|song| {
            let change = beats::insert(song, at, length)?;
            beat_anchors::inserted(song, at, 1);
            Ok(change)
        })
    }

    /// Removes the beat at `at.beat`.
    pub fn delete_beat(&mut self, at: BeatPosition) -> Result<Change, ModelError> {
        self.keep_sync_points(|song| {
            let change = beats::delete(song, at)?;
            beat_anchors::deleted(song, at);
            Ok(change)
        })
    }

    /// Inserts an empty measure (filled with rests) before `at` in every track, plus its
    /// measure header. `at` may be one past the last measure to append. The new measure
    /// inherits the time and key signature in effect there.
    pub fn insert_measure(&mut self, at: MeasureIndex) -> Result<Change, ModelError> {
        let change = measures::insert(self, at)?;
        Ok(Anchors::follow(self, BarEdit::Inserted(at), change))
    }

    /// Removes the measure at `at` from every track, plus its measure header. The last
    /// remaining measure cannot be removed: a song without measures is not useful, and
    /// Guitar Pro stores no such score. A bar that becomes the first one and begins with a
    /// volume or pan of its own gives it to the mixer, whose values a song starts with.
    pub fn delete_measure(&mut self, at: MeasureIndex) -> Result<Change, ModelError> {
        let starts = if at.get() == 0 {
            self.mix_starts(MeasureIndex::new(1))
        } else {
            Vec::new()
        };
        let change = measures::delete(self, at)?;
        let change = Anchors::follow(self, BarEdit::Deleted(at), change);
        self.start_with(&starts, change)
    }

    /// Moves the `count` measures starting at `from` so they start at `to` in the resulting
    /// order, in every staff of every track, with their headers: each bar keeps everything
    /// it holds (notes, signatures, tempo change, section, repeats, endings, directions,
    /// fermatas, clefs, line breaks). Both ranges must lie inside the song.
    pub fn move_measures(
        &mut self,
        from: MeasureIndex,
        count: usize,
        to: MeasureIndex,
    ) -> Result<Change, ModelError> {
        measures::move_block(self, from, count, to)
    }

    /// Undoes a change returned by one of the editing methods. The editor must revert
    /// changes in the reverse order they were applied; anything else is reported as an
    /// error and leaves the song untouched.
    pub fn revert(&mut self, change: &Change) -> Result<(), ModelError> {
        match &change.kind {
            ChangeKind::NoteSet {
                at,
                string,
                previous,
                previous_status,
            } => self.edit_measure_at(*at, |measure| {
                notes::restore(measure, *at, *string, previous.as_deref())?;
                beat_in(measure, *at)?.status = previous_status.clone();
                Ok(())
            }),
            ChangeKind::NoteCleared {
                at,
                index,
                note,
                previous_status,
            } => self.edit_measure_at(*at, |measure| {
                let beat = beat_in(measure, *at)?;
                let index = (*index).min(beat.notes.len());
                beat.notes.insert(index, note.as_ref().clone());
                beat.status = previous_status.clone();
                Ok(())
            }),
            ChangeKind::DurationSet { at, previous } => self.edit_measure_at(*at, |measure| {
                beat_in(measure, *at)?.duration = previous.clone();
                Ok(())
            }),
            ChangeKind::BeatInserted {
                at,
                created_voice,
                count,
                ..
            } => self.edit_measure_at(*at, |measure| {
                let voice = voice_in(measure, *at)?;
                let index = at.beat.get();
                let end = index.saturating_add(*count);
                if end > voice.beats.len() {
                    return Err(ModelError::Invalid(format!("{at}: no such beat")));
                }
                voice.beats.drain(index..end);
                if let Some(first) = *created_voice
                    && voice.beats.is_empty()
                {
                    measure.voices.truncate(first);
                }
                Ok(())
            }),
            ChangeKind::BeatRemoved { at, beat } => self.edit_measure_at(*at, |measure| {
                let voice = voice_in(measure, *at)?;
                let index = at.beat.get();
                if index > voice.beats.len() {
                    return Err(ModelError::Invalid(format!("{at}: no such beat")));
                }
                voice.beats.insert(index, beat.as_ref().clone());
                Ok(())
            }),
            ChangeKind::WithAnchors { change, before } => {
                self.revert(change)?;
                before.restore(self);
                Ok(())
            }
            ChangeKind::MeasureInserted { at, score_layout } => self.edit_structure(|inner| {
                let done = measures::remove(inner, *at)?;
                inner.score_systems_layout.clone_from(score_layout);
                Ok(done)
            }),
            ChangeKind::MeasureRemoved {
                at,
                score_layout,
                header,
                measures,
            } => self.edit_structure(|inner| {
                let done = measures::restore(inner, *at, header.as_ref(), measures)?;
                inner.score_systems_layout.clone_from(score_layout);
                Ok(done)
            }),
            ChangeKind::MeasuresMoved {
                from,
                count,
                to,
                score_layout,
            } => self.edit_structure(|inner| {
                let done = measures::move_back(inner, *from, *count, *to)?;
                inner.score_systems_layout.clone_from(score_layout);
                Ok(done)
            }),
            ChangeKind::TrackInserted { at, channel } => self.edit_tracks(|inner| {
                if at.get() >= inner.tracks.len() {
                    return Err(ModelError::Invalid(format!(
                        "{at}: no such track to remove"
                    )));
                }
                inner.tracks.remove(at.get());
                tracks::lyrics_follow(inner, |track| match track.cmp(&at.get()) {
                    std::cmp::Ordering::Less => Some(track),
                    std::cmp::Ordering::Equal => None,
                    std::cmp::Ordering::Greater => Some(track.saturating_sub(1)),
                });
                if let Some(channel) = channel
                    && channel.saturating_add(1) == inner.channels.len()
                {
                    inner.channels.pop();
                }
                tracks::renumber(inner)
            }),
            ChangeKind::TrackRemoved {
                at,
                track,
                tempos,
                lyrics,
            } => self.edit_tracks(|inner| {
                if at.get() > inner.tracks.len() {
                    return Err(ModelError::Invalid(format!(
                        "{at}: the song has {} track(s)",
                        inner.tracks.len()
                    )));
                }
                tempos.restore(inner);
                inner.tracks.insert(at.get(), track.as_ref().clone());
                if let Some(lyrics) = lyrics {
                    inner.lyrics = lyrics.as_ref().clone();
                }
                tracks::renumber(inner)
            }),
            ChangeKind::TrackMoved { from, to } => self.edit_tracks(|inner| {
                let count = inner.tracks.len();
                if from.get() >= count || to.get() >= count {
                    return Err(ModelError::Invalid(
                        "the undo data does not match the song's tracks".to_owned(),
                    ));
                }
                let track = inner.tracks.remove(to.get());
                inner.tracks.insert(from.get(), track);
                tracks::lyrics_follow(inner, |track| Some(tracks::moved(track, *to, *from)));
                tracks::renumber(inner)
            }),
            ChangeKind::TrackShortName { at, previous } => self.edit_track_settings(|inner| {
                track_mut(inner, *at)?.short_name.clone_from(previous);
                Ok(())
            }),
            ChangeKind::TrackRenamed { at, previous } => self.edit_track_settings(|inner| {
                track_mut(inner, *at)?.name = previous.clone();
                Ok(())
            }),
            ChangeKind::TrackColor { at, previous } => self.edit_track_settings(|inner| {
                track_mut(inner, *at)?.color = *previous;
                Ok(())
            }),
            ChangeKind::TrackSymbol { at, previous } => self.edit_track_settings(|inner| {
                track_mut(inner, *at)?.symbol.clone_from(previous);
                Ok(())
            }),
            ChangeKind::TrackInstrument {
                at,
                previous_type,
                previous_name,
                previous_transpose,
                previous_playback,
            } => self.edit_track_settings(|inner| {
                let track = track_mut(inner, *at)?;
                track.instrument_type.clone_from(previous_type);
                track.instrument_name.clone_from(previous_name);
                track.gpif_playback.clone_from(previous_playback);
                previous_transpose.store(track);
                Ok(())
            }),
            ChangeKind::TrackSoundState { at, previous } => self.edit_track_settings(|inner| {
                track_mut(inner, *at)?.sound_state.clone_from(previous);
                Ok(())
            }),
            ChangeKind::SoundAutomation {
                at,
                previous_entries,
                previous_switches,
                previous_program,
            } => self.edit_tracks(|inner| {
                let track = track_mut(inner, *at)?;
                track.sound_entries.clone_from(previous_entries);
                track.midi_program_gpif = *previous_program;
                // Every bar as it was, also one the edit gave its first switch.
                for measure in &mut track.measures {
                    measure.sound_switches.clear();
                }
                for (measure, switches) in previous_switches {
                    if let Some(measure) = track.measures.get_mut(measure.get()) {
                        measure.sound_switches.clone_from(switches);
                    }
                }
                Ok(())
            }),
            ChangeKind::SoundPointChanged {
                at,
                measure,
                previous,
            } => {
                let measure = MeasureIndex::new(measure.get());
                self.edit_measure(*at, measure, |bar| {
                    bar.sound_switches.clone_from(previous);
                    Ok(())
                })
            }
            ChangeKind::MasterPoints {
                previous,
                previous_mix,
            } => self.edit_metadata(|inner| {
                inner.gpif_master_effects.clone_from(previous);
                inner.master_volume_pan = *previous_mix;
                Ok(())
            }),
            ChangeKind::TempoPoint { measure, previous } => {
                self.edit_headers(|inner| {
                    previous.restore(inner);
                    Ok(())
                })?;
                self.touch_tempo(*measure);
                Ok(())
            }
            ChangeKind::MixPointsSwitched { at, previous } => self.edit_tracks(|inner| {
                let track = track_mut(inner, *at)?;
                track.gpif_bypassed_automations.clone_from(previous);
                Ok(())
            }),
            ChangeKind::MixPointsChanged {
                at,
                measure,
                previous,
            } => self.edit_measure(*at, *measure, |bar| {
                bar.mix_points.clone_from(previous);
                Ok(())
            }),
            ChangeKind::MidiPointsChanged {
                at,
                measure,
                previous,
            } => self.edit_measure(*at, *measure, |bar| {
                bar.midi_points.clone_from(previous);
                Ok(())
            }),
            ChangeKind::PedalsChanged { at, previous } => self.edit_tracks(|inner| {
                let track = track_mut(inner, *at)?;
                for (bar, marks) in previous {
                    if let Some(measure) = track.measures.get_mut(*bar) {
                        measure.pedals.clone_from(marks);
                    }
                }
                Ok(())
            }),
            ChangeKind::SongSoundState { previous } => {
                self.replace_sound_state(previous.clone());
                Ok(())
            }
            ChangeKind::SongMediaState { previous } => {
                self.replace_media_state(previous.clone());
                Ok(())
            }
            ChangeKind::ScoreViews { previous } => {
                self.restore_score_views(previous);
                Ok(())
            }
            ChangeKind::MultiVoice { previous } => {
                let _ = self.set_multi_voice(*previous)?;
                Ok(())
            }
            ChangeKind::TrackVisible { at, previous } => self.edit_track_settings(|inner| {
                track_mut(inner, *at)?.visible = *previous;
                Ok(())
            }),
            ChangeKind::TrackLetRing { at, previous } => self.edit_track_settings(|inner| {
                track_mut(inner, *at)?.settings.auto_let_ring = *previous;
                Ok(())
            }),
            ChangeKind::TrackFlag { at, flag, previous } => self.edit_track_settings(|inner| {
                let track = track_mut(inner, *at)?;
                match flag {
                    MixFlag::Mute => track.mute = *previous,
                    MixFlag::Solo => track.solo = *previous,
                }
                Ok(())
            }),
            ChangeKind::TrackProgram {
                at,
                previous,
                previous_rse,
            } => self.edit_track_settings(|inner| {
                let track = track_mut(inner, *at)?;
                track.midi_program_gpif = *previous;
                if let Some(rse) = previous_rse {
                    rse.restore(track);
                }
                Ok(())
            }),
            ChangeKind::TrackDrums {
                at,
                previous,
                previous_type,
                previous_name,
                previous_staves,
                previous_rse,
                previous_transpose,
            } => self.edit_track_settings(|inner| {
                let track = track_mut(inner, *at)?;
                track.percussion_track = *previous;
                (
                    track.settings.notation,
                    track.settings.tablature,
                    track.settings.slash,
                ) = *previous_staves;
                previous_transpose.store(track);
                track.instrument_type.clone_from(previous_type);
                track.instrument_name.clone_from(previous_name);
                if let Some(rse) = previous_rse {
                    rse.restore(track);
                }
                Ok(())
            }),
            ChangeKind::Staves { at, previous } => {
                self.edit_track_settings(|inner| {
                    previous.restore(track_mut(inner, *at)?);
                    Ok(())
                })?;
                self.touch_all_measures();
                Ok(())
            }
            ChangeKind::BarVoices { at, previous } => self.edit_measure_at(*at, |measure| {
                measure.voices.clone_from(previous);
                Ok(())
            }),
            ChangeKind::NotesTransposed { previous } => {
                for (at, notes) in previous {
                    let measure = self
                        .inner_mut()
                        .tracks
                        .get_mut(at.track.get())
                        .and_then(|track| {
                            if at.staff.get() == 0 {
                                track.measures.get_mut(at.measure.get())
                            } else {
                                track
                                    .staves
                                    .get_mut(at.staff.get().saturating_sub(1))
                                    .and_then(|staff| staff.measures.get_mut(at.measure.get()))
                            }
                        })
                        .and_then(|measure| measure.voices.get_mut(at.voice.get()))
                        .and_then(|voice| voice.beats.get_mut(at.beat.get()));
                    if let Some(beat) = measure {
                        beat.notes.clone_from(notes);
                    }
                }
                self.touch_all_measures();
                Ok(())
            }
            ChangeKind::TransposeActive { previous } => {
                self.transpose_active = *previous;
                Ok(())
            }
            ChangeKind::TrackNotationTranspose { at, previous } => {
                self.edit_track_settings(|inner| {
                    previous.store(track_mut(inner, *at)?);
                    Ok(())
                })
            }
            ChangeKind::TrackCapo { at, previous } => self.edit_track_settings(|inner| {
                track_mut(inner, *at)?.offset = *previous;
                Ok(())
            }),
            ChangeKind::SongTranspose {
                previous,
                previous_active,
            } => {
                self.transpose_active = *previous_active;
                self.edit_track_settings(|inner| {
                    for &(at, semitones) in previous {
                        track_mut(inner, at)?.transpose_sound = semitones;
                    }
                    Ok(())
                })
            }
            ChangeKind::PageSetup { previous } => self.edit_metadata(|inner| {
                inner.page_setup.clone_from(previous);
                Ok(())
            }),
            ChangeKind::PageLine { previous } => self.edit_metadata(|inner| {
                inner.restore_page_line(previous);
                Ok(())
            }),
            ChangeKind::ScoreLineBreaks { previous } => self.edit_metadata(|inner| {
                inner.score_systems_layout = previous.clone();
                Ok(())
            }),
            ChangeKind::LineRules {
                previous,
                previous_views,
                previous_sources,
                previous_hand,
            } => self.edit_metadata(|inner| {
                inner.line_rules = *previous;
                inner.view_line_rules.clone_from(previous_views);
                inner.view_line_sources.clone_from(previous_sources);
                inner.hand_lines.clone_from(previous_hand);
                Ok(())
            }),
            ChangeKind::SystemBreak {
                track,
                measure,
                previous,
            } => self.edit_track_settings(|inner| {
                track_mut(inner, *track)?
                    .measures
                    .get_mut(measure.get())
                    .ok_or_else(|| ModelError::Invalid(format!("{measure}: no such measure")))?
                    .line_break = previous.clone();
                Ok(())
            }),
            ChangeKind::BarsPerSystem { track, previous } => self.edit_track_settings(|inner| {
                track_mut(inner, *track)?.bars_per_system = *previous;
                Ok(())
            }),
            ChangeKind::TrackStrings {
                at,
                previous,
                previous_has_tuning,
                previous_label,
            } => self.edit_track_settings(|inner| {
                let track = track_mut(inner, *at)?;
                track.strings.clone_from(previous);
                track.has_tuning = *previous_has_tuning;
                track.tuning_label.clone_from(previous_label);
                Ok(())
            }),
            ChangeKind::TrackStringPitch {
                at,
                string,
                previous,
                previous_has_tuning,
                previous_label,
            } => self.edit_track_settings(|inner| {
                let track = track_mut(inner, *at)?;
                let entry = track
                    .strings
                    .iter_mut()
                    .find(|(number, _)| u8::try_from(*number).ok() == Some(string.get()))
                    .ok_or_else(|| {
                        ModelError::Invalid(format!("{at} has no {string} to restore"))
                    })?;
                entry.1 = *previous;
                track.has_tuning = *previous_has_tuning;
                track.tuning_label.clone_from(previous_label);
                Ok(())
            }),
            ChangeKind::SongText { field, previous } => self.edit_metadata(|inner| {
                let replace = |slot: &mut String| slot.clone_from(previous);
                match field {
                    crate::metadata::SongTextField::Title => replace(&mut inner.name),
                    crate::metadata::SongTextField::Subtitle => replace(&mut inner.subtitle),
                    crate::metadata::SongTextField::Artist => replace(&mut inner.artist),
                    crate::metadata::SongTextField::Album => replace(&mut inner.album),
                    crate::metadata::SongTextField::Lyricist => replace(&mut inner.words),
                    crate::metadata::SongTextField::Composer => replace(&mut inner.author),
                    crate::metadata::SongTextField::Copyright => replace(&mut inner.copyright),
                    crate::metadata::SongTextField::TabAuthor => replace(&mut inner.writer),
                    crate::metadata::SongTextField::Instructions => {
                        replace(&mut inner.instructions);
                    }
                    crate::metadata::SongTextField::Notes => {
                        inner.notice = if previous.is_empty() {
                            Vec::new()
                        } else {
                            previous.split('\n').map(str::to_owned).collect()
                        };
                    }
                }
                Ok(())
            }),
            ChangeKind::SongTempo {
                previous,
                previous_hidden,
                previous_first,
            } => self.edit_metadata(|inner| {
                inner.tempo = *previous;
                inner.hide_tempo = *previous_hidden;
                if let Some(first) = previous_first
                    && let Some(header) = inner.measure_headers.first_mut()
                {
                    header.tempo = *first;
                }
                Ok(())
            }),
            ChangeKind::BeatText { at, previous } => self.edit_measure_at(*at, |measure| {
                beat_in(measure, *at)?.text = previous.clone();
                Ok(())
            }),
            ChangeKind::GraceBeat {
                at,
                previous,
                graces,
            } => self.edit_measure_at(*at, |measure| {
                let beat = beat_in(measure, *at)?;
                beat.grace = *previous;
                for (note, grace) in beat.notes.iter_mut().zip(graces) {
                    note.effect.grace.clone_from(grace);
                }
                Ok(())
            }),
            ChangeKind::MeasureScale {
                scope,
                measure,
                previous,
            } => match scope {
                ScaleScope::Song => self.edit_headers(|inner| {
                    let header = inner
                        .measure_headers
                        .get_mut(measure.get())
                        .ok_or_else(|| {
                            ModelError::Invalid(format!("{measure}: no such measure"))
                        })?;
                    header.set_display_scale(*previous);
                    Ok(())
                }),
                ScaleScope::Staff { track, staff } => {
                    self.edit_measure_of(*track, *staff, *measure, |measure| {
                        measure.set_display_scale(*previous);
                        Ok(())
                    })
                }
            },
            ChangeKind::BeatSpacing { at, previous } => self.edit_measure_at(*at, |measure| {
                beat_in(measure, *at)?.spacing = *previous;
                Ok(())
            }),
            ChangeKind::MovedMarks { at, previous } => self.edit_measure_at(*at, |measure| {
                beat_in(measure, *at)?.moved.clone_from(previous);
                Ok(())
            }),
            ChangeKind::LyricLine {
                track,
                previous_lyrics,
                previous_track_lines,
                previous_beats,
            } => {
                crate::lyrics::restore_line(
                    self,
                    *track,
                    previous_lyrics,
                    previous_track_lines,
                    previous_beats,
                );
                Ok(())
            }
            ChangeKind::ChordDiagram { at, previous } => self.edit_measure_at(*at, |measure| {
                beat_in(measure, *at)?.chord_diagram =
                    previous.as_ref().map(|diagram| diagram.to_gp());
                Ok(())
            }),
            ChangeKind::BeatNotes {
                at,
                previous_status,
                notes,
            } => self.edit_measure_at(*at, |measure| {
                let beat = beat_in(measure, *at)?;
                beat.notes.clone_from(notes);
                beat.status = previous_status.clone();
                Ok(())
            }),
            ChangeKind::BeatDynamic { at, previous } => {
                self.edit_measure_at(*at, |measure| dynamics::restore(measure, *at, previous))
            }
            ChangeKind::NoteTie {
                at,
                string,
                previous,
                previous_chain,
                previous_filled,
            } => self.edit_measure_at(*at, |measure| {
                let beat = beat_in(measure, *at)?;
                let note = beat
                    .notes
                    .iter_mut()
                    .find(|note| u8::try_from(note.string).ok() == Some(string.get()))
                    .ok_or_else(|| {
                        ModelError::Invalid(format!("{at} has no {string} to restore"))
                    })?;
                note.kind = previous.clone();
                note.tie_chain = *previous_chain;
                note.tie_filled = *previous_filled;
                Ok(())
            }),
            ChangeKind::NoteDead {
                at,
                string,
                previous,
            } => self.edit_measure_at(*at, |measure| {
                let beat = beat_in(measure, *at)?;
                let note = beat
                    .notes
                    .iter_mut()
                    .find(|note| u8::try_from(note.string).ok() == Some(string.get()))
                    .ok_or_else(|| {
                        ModelError::Invalid(format!("{at} has no {string} to restore"))
                    })?;
                note.kind = previous.clone();
                Ok(())
            }),
            ChangeKind::Accidentals { string, previous } => {
                for spelling in previous {
                    self.swap_spelling(*string, spelling.clone())?;
                }
                Ok(())
            }
            ChangeKind::NoteEffect {
                at,
                string,
                previous,
                highlight,
            } => self.edit_measure_at(*at, |measure| {
                let beat = beat_in(measure, *at)?;
                let note = beat
                    .notes
                    .iter_mut()
                    .find(|note| u8::try_from(note.string).ok() == Some(string.get()))
                    .ok_or_else(|| {
                        ModelError::Invalid(format!("{at} has no {string} to restore"))
                    })?;
                note.effect = previous.as_ref().clone();
                note.highlight = *highlight;
                Ok(())
            }),
            ChangeKind::BeatEffect {
                at,
                previous,
                octave,
                kept,
                x_properties,
                highlight,
            } => self.edit_measure_at(*at, |measure| {
                let beat = beat_in(measure, *at)?;
                beat.highlight = *highlight;
                beat.effect = previous.as_ref().clone();
                beat.octave = octave.clone();
                beat.kept = kept.as_ref().clone();
                beat.x_properties.clone_from(x_properties);
                Ok(())
            }),
            ChangeKind::MeasureTempo {
                measure,
                previous,
                previous_hidden,
                previous_initial,
                previous_end_tempos,
            } => self.edit_headers(|inner| {
                if let Some(before) = measure
                    .get()
                    .checked_sub(1)
                    .and_then(|before| inner.measure_headers.get_mut(before))
                {
                    before.end_tempos.clone_from(previous_end_tempos);
                }
                let header = inner
                    .measure_headers
                    .get_mut(measure.get())
                    .ok_or_else(|| ModelError::Invalid(format!("{measure}: no such measure")))?;
                header.tempo = *previous;
                if let Some(initial) = previous_initial {
                    inner.tempo = *initial;
                    inner.hide_tempo = *previous_hidden;
                } else {
                    header.hide_tempo = *previous_hidden;
                }
                Ok(())
            }),
            ChangeKind::TimeSignature {
                measure,
                previous_header,
                previous_properties,
                previous_measures,
            } => self
                .edit_headers(|inner| {
                    let header = inner
                        .measure_headers
                        .get_mut(measure.get())
                        .ok_or_else(|| {
                            ModelError::Invalid(format!("{measure}: no such measure"))
                        })?;
                    header.time_signature = previous_header.clone();
                    header.x_properties.clone_from(previous_properties);
                    let lists = inner
                        .tracks
                        .iter_mut()
                        .flat_map(gscore_gp::Track::measure_lists_mut);
                    for (list, previous) in lists.zip(previous_measures) {
                        if let Some(slot) = list.get_mut(measure.get()) {
                            slot.time_signature = previous.clone();
                        }
                    }
                    Ok(())
                })
                .map(|()| {
                    // Like the edit itself: every measure's layout may depend on the signature.
                    self.touch_all_measures();
                }),
            ChangeKind::KeySignature {
                measure,
                previous_header,
                previous_measures,
            } => self.edit_headers(|inner| {
                let header = inner
                    .measure_headers
                    .get_mut(measure.get())
                    .ok_or_else(|| ModelError::Invalid(format!("{measure}: no such measure")))?;
                header.key_signature = previous_header.clone();
                let lists = inner
                    .tracks
                    .iter_mut()
                    .flat_map(gscore_gp::Track::measure_lists_mut);
                for (list, previous) in lists.zip(previous_measures) {
                    if let Some(slot) = list.get_mut(measure.get()) {
                        slot.key_signature = previous.clone();
                    }
                }
                Ok(())
            }),
            ChangeKind::Section { measure, previous } => self.edit_headers(|inner| {
                let header = inner
                    .measure_headers
                    .get_mut(measure.get())
                    .ok_or_else(|| ModelError::Invalid(format!("{measure}: no such measure")))?;
                header.marker.clone_from(previous);
                Ok(())
            }),
            ChangeKind::Repeat { measure, previous } => self.edit_headers(|inner| {
                let header = inner
                    .measure_headers
                    .get_mut(measure.get())
                    .ok_or_else(|| ModelError::Invalid(format!("{measure}: no such measure")))?;
                (
                    header.repeat_open,
                    header.repeat_close,
                    header.repeat_alternative,
                ) = *previous;
                Ok(())
            }),
            ChangeKind::DoubleBar { measure, previous } => self.edit_headers(|inner| {
                let header = inner
                    .measure_headers
                    .get_mut(measure.get())
                    .ok_or_else(|| ModelError::Invalid(format!("{measure}: no such measure")))?;
                header.double_bar = *previous;
                Ok(())
            }),
            ChangeKind::Feel {
                measure,
                previous,
                previous_initial,
            } => self.edit_headers(|inner| {
                let header = inner
                    .measure_headers
                    .get_mut(measure.get())
                    .ok_or_else(|| ModelError::Invalid(format!("{measure}: no such measure")))?;
                header.triplet_feel = previous.clone();
                if let Some(initial) = previous_initial {
                    inner.triplet_feel = initial.clone();
                }
                Ok(())
            }),
            ChangeKind::Directions { measure, previous } => self.edit_headers(|inner| {
                let header = inner
                    .measure_headers
                    .get_mut(measure.get())
                    .ok_or_else(|| ModelError::Invalid(format!("{measure}: no such measure")))?;
                header.directions.clone_from(previous);
                Ok(())
            }),
            ChangeKind::Fermata { measure, previous } => self.edit_headers(|inner| {
                let header = inner
                    .measure_headers
                    .get_mut(measure.get())
                    .ok_or_else(|| ModelError::Invalid(format!("{measure}: no such measure")))?;
                header.fermatas.clone_from(previous);
                Ok(())
            }),
            ChangeKind::Pickup { previous } => self.edit_headers(|inner| {
                inner.anacrusis = *previous;
                Ok(())
            }),
            ChangeKind::FreeTime { measure, previous } => {
                self.edit_headers(|inner| {
                    let header = inner
                        .measure_headers
                        .get_mut(measure.get())
                        .ok_or_else(|| {
                            ModelError::Invalid(format!("{measure}: no such measure"))
                        })?;
                    header.free_time = *previous;
                    Ok(())
                })?;
                self.touch_all_measures();
                Ok(())
            }
            ChangeKind::Clef {
                track,
                measure,
                previous,
            } => {
                for (index, (clef, stored)) in (measure.get()..).zip(previous) {
                    self.edit_measure(*track, MeasureIndex::new(index), |m| {
                        m.clef = clef.to_gp();
                        m.has_clef = *stored;
                        Ok(())
                    })?;
                }
                Ok(())
            }
            ChangeKind::SimileMark {
                track,
                measure,
                previous,
            } => self.edit_measure(*track, *measure, |m| {
                m.simile_mark.clone_from(previous);
                Ok(())
            }),
            ChangeKind::TrackStaves { at, previous } => {
                self.edit_track_settings(|inner| {
                    let track = track_mut(inner, *at)?;
                    (
                        track.settings.notation,
                        track.settings.tablature,
                        track.settings.slash,
                    ) = *previous;
                    Ok(())
                })?;
                self.touch_all_measures();
                Ok(())
            }
            ChangeKind::MasterMix { previous } => self.edit_metadata(|inner| {
                inner.master_volume_pan = *previous;
                Ok(())
            }),
            ChangeKind::Batch { changes } => {
                for change in changes.iter().rev() {
                    self.revert(change)?;
                }
                Ok(())
            }
            ChangeKind::TrackMix {
                at,
                previous_channel,
                previous_port,
                previous,
                added,
                previous_channel_count,
            } => self.edit_track_settings(|inner| {
                let track = track_mut(inner, *at)?;
                track.channel_index = *previous_channel;
                track.port = *previous_port;
                match added {
                    Some(added) if added.saturating_add(1) == inner.channels.len() => {
                        // The appended channel (and any padding) is the tail: trim it.
                        inner
                            .channels
                            .truncate((*previous_channel_count).min(inner.channels.len()));
                    }
                    Some(added) => {
                        // A later edit appended behind this channel; leave it in place but
                        // restore its contents so the channel table is unchanged.
                        if let Some(channel) = inner.channels.get_mut(*added) {
                            *channel = *previous;
                        }
                    }
                    None => {
                        if let Some(channel) = inner.channels.get_mut(*previous_channel) {
                            *channel = *previous;
                        }
                    }
                }
                Ok(())
            }),
        }
    }
}

/// The track at `index`, or an error naming what is missing.
fn track_mut(song: &mut GpSong, index: TrackIndex) -> Result<&mut GpTrack, ModelError> {
    let count = song.tracks.len();
    song.tracks
        .get_mut(index.get())
        .ok_or_else(|| ModelError::Invalid(format!("{index}: the song has {count} track(s)")))
}

/// The voice addressed by `at` in its measure, or an error naming what is missing.
fn voice_in(measure: &mut GpMeasure, at: BeatPosition) -> Result<&mut GpVoice, ModelError> {
    let voices = measure.voices.len();
    measure
        .voices
        .get_mut(at.voice.get())
        .ok_or_else(|| ModelError::Invalid(format!("{at}: the measure has {voices} voice(s)")))
}

/// The beat addressed by `at` in its measure, or an error naming what is missing.
pub(crate) fn beat_in(
    measure: &mut GpMeasure,
    at: BeatPosition,
) -> Result<&mut GpBeat, ModelError> {
    let voice = voice_in(measure, at)?;
    let beats = voice.beats.len();
    voice
        .beats
        .get_mut(at.beat.get())
        .ok_or_else(|| ModelError::Invalid(format!("{at}: the voice has {beats} beat(s)")))
}

#[cfg(test)]
mod design_tests;
#[cfg(test)]
mod dynamic_tests;
#[cfg(test)]
mod effect_tests;
#[cfg(test)]
mod header_tests;
#[cfg(test)]
mod line_rules_tests;
#[cfg(test)]
mod mix_tests;
#[cfg(test)]
mod page_tests;
#[cfg(test)]
mod reach_tests;
#[cfg(test)]
mod song_tests;
#[cfg(test)]
mod sound_tests;
#[cfg(test)]
mod staff_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tied_bend_tests;
mod transpose;

pub use transpose::MAX_TRANSPOSE;

/// Rest beats filling a measure with `signature`, for the merge to build empty bars.
pub(crate) fn rests_for_merge(
    signature: &gscore_gp::TimeSignature,
) -> Result<Vec<gscore_gp::Beat>, ModelError> {
    measures::rests_for(signature)
}
#[cfg(test)]
mod track_tests;
#[cfg(test)]
mod transpose_tests;
#[cfg(test)]
mod view_tests;
