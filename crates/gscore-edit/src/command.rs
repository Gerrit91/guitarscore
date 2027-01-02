//! The command enum: what an edit is, whether it can run, and how it applies.

use gscore_model::{
    BeatEffect, BeatIndex, BeatKind, BeatPosition, BeatView, BendShape, Change, ChordDiagram, Clef,
    Direction, Dynamic, Feel, Fermata, Fret, InstrumentSymbol, LineBase, LineRules, LineScope,
    MAX_BARS_PER_SYSTEM, MAX_SECTION_TITLE_CHARS, MAX_TEMPO, MeasureIndex, ModelError, NoteEffect,
    NoteValue, PageLine, PageLineKind, PageSetup, PassageParts, Pitch, Repeat, ScaleScope,
    SimileMark, Song, SongTextField, StaffIndex, StringNumber, SystemBreak, TimeSignature,
    TrackColor, TrackIndex, TrackStaves, TransposeBy, ViewTrack, VoiceIndex,
};

use crate::info::{
    ADD_TRACK_SOUND, DELETE_TRACK_SOUND, MOVE_TRACK_SOUND, REMOVE_MASTER_POINT, REMOVE_MIDI_POINT,
    REMOVE_MIX_POINT, REMOVE_SOUND_SWITCH, REMOVE_TEMPO_POINT, RENAME_TRACK_SOUND,
    SET_MASTER_POINT, SET_MIDI_POINT, SET_MIX_POINT, SET_SOUND_SWITCH, SET_TEMPO_LABEL,
    SET_TEMPO_POINT, SET_TRACK_SOUND_PROGRAM, SWITCH_MASTER_POINTS, SWITCH_MIX_POINTS,
};
use crate::info::{
    BATCH, CLEAR_NOTE, CLEAR_SECTION, CommandInfo, DELETE_BEAT, DELETE_MEASURE, DELETE_SCORE_VIEW,
    DELETE_TRACK, DUPLICATE_TRACK, INSERT_BEAT, INSERT_MEASURE, INSERT_TRACK, MOVE_MEASURES,
    MOVE_TRACK, PASTE_TIE, REDO, RENAME_TRACK, SET_BEAT_EFFECT, SET_BEAT_REST, SET_BEAT_TEXT,
    SET_BEAT_TIE, SET_CHORD_DIAGRAM, SET_CLEF, SET_DEAD_NOTE, SET_DIRECTIONS, SET_DOUBLE_BAR,
    SET_DURATION, SET_DYNAMIC, SET_FEEL, SET_FERMATA, SET_FREE_TIME, SET_FRET, SET_GRACE_BEAT,
    SET_KEY_SIGNATURE, SET_LYRIC_LINE, SET_MASTER_PAN, SET_MASTER_VOLUME, SET_MEASURE_TEMPO,
    SET_NOTE_EFFECT, SET_PICKUP, SET_REPEAT, SET_SECTION, SET_SIMILE_MARK, SET_SONG_MEDIA,
    SET_SONG_SOUND, SET_SONG_TEXT, SET_TEMPO, SET_TIE, SET_TIME_SIGNATURE, SET_TIME_SIGNATURE_HERE,
    SET_TRACK_CAPO, SET_TRACK_CHORUS, SET_TRACK_COLOR, SET_TRACK_DRUMS, SET_TRACK_MUTE,
    SET_TRACK_PAN, SET_TRACK_PROGRAM, SET_TRACK_REVERB, SET_TRACK_SOLO, SET_TRACK_SOUND,
    SET_TRACK_STAVES, SET_TRACK_STRING_PITCH, SET_TRACK_STRINGS, SET_TRACK_SYMBOL,
    SET_TRACK_TUNING_NAME, SET_TRACK_VOLUME, TRANSPOSE_NOTES, TRANSPOSE_SONG, TRANSPOSE_TRACK,
    TRANSPOSE_TUNINGS, UNDO,
};
use crate::info::{
    MOVE_MARK, SET_BARS_PER_SYSTEM, SET_BEAT_SPACING, SET_CONCERT_TONE, SET_LET_RINGS,
    SET_MEASURE_SCALE, SET_PAGE_LINE, SET_PAGE_SETUP, SET_PALM_MUTES, SET_PEDAL,
    SET_SCORE_LINE_BREAK, SET_SCORE_VIEW, SET_SYSTEM_BREAK, SET_TRACK_SHORT_NAME,
    SET_TRACK_VISIBLE, SET_TRACK_WRITTEN_PITCH, SET_TRANSPOSE_ACTIVE, SET_TRANSPOSITION,
};
use crate::palm_mutes::{NoteFilter, NoteMark};
use crate::selection::Selection;

/// One edit, with every parameter already checked for syntax and range.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Put a note on a string of one beat.
    SetFret {
        /// The beat.
        at: BeatPosition,
        /// The string.
        string: StringNumber,
        /// The fret.
        fret: Fret,
    },
    /// Move the note on one string of a beat to another pitch, with the notes tied to it.
    MoveNote {
        /// The beat.
        at: BeatPosition,
        /// The string.
        string: StringNumber,
        /// How far: 1 to 12 up, or below 0 down.
        semitones: i32,
    },
    /// Remove the note on one string of a beat, with the notes tied to it.
    ClearNote {
        /// The beat.
        at: BeatPosition,
        /// The string.
        string: StringNumber,
    },
    /// Set a beat's note value, dots and tuplet.
    SetDuration {
        /// The beat.
        at: BeatPosition,
        /// The new length.
        duration: NoteValue,
    },
    /// Insert the original musical data into one voice, including opaque GP properties.
    PasteBeats {
        /// First insertion point.
        at: BeatPosition,
        /// The complete run for this bar.
        music: crate::PastedBeats,
    },
    /// Put one copied note, with its effects, on a string of a beat.
    PasteNote {
        /// The beat.
        at: BeatPosition,
        /// The string it goes to.
        string: StringNumber,
        /// A beat with only that note.
        music: crate::PastedBeats,
    },
    /// Insert a rest beat before `at.beat`.
    InsertBeat {
        /// Where to insert.
        at: BeatPosition,
        /// The rest's length.
        duration: NoteValue,
    },
    /// Remove the beat at `at.beat`.
    DeleteBeat {
        /// The beat.
        at: BeatPosition,
    },
    /// Insert a rest-filled measure in every track before `measure`.
    InsertMeasure {
        /// Where to insert.
        measure: MeasureIndex,
    },
    /// Remove the measure in every track at `measure`.
    DeleteMeasure {
        /// The measure.
        measure: MeasureIndex,
    },
    /// Move `count` measures, starting at `from`, so they start at `to` in the resulting
    /// order, in every track: each bar keeps its notes and every bar-level setting.
    MoveMeasures {
        /// The first measure moved.
        from: MeasureIndex,
        /// How many measures move.
        count: usize,
        /// Where the first of them ends up.
        to: MeasureIndex,
    },
    /// Insert a new, rest-filled track before `at` (one past the last track appends).
    InsertTrack {
        /// Where to insert.
        at: TrackIndex,
    },
    /// Remove the track at `track`.
    DeleteTrack {
        /// The track.
        track: TrackIndex,
    },
    /// Copy the track at `track` and insert the copy after it.
    DuplicateTrack {
        /// The track.
        track: TrackIndex,
    },
    /// Move the track at `from` to index `to` in the resulting order.
    MoveTrack {
        /// The track to move.
        from: TrackIndex,
        /// Where it ends up.
        to: TrackIndex,
    },
    /// Rename the track at `track`.
    RenameTrack {
        /// The track.
        track: TrackIndex,
        /// The new name.
        name: String,
    },
    /// Set the short name written before the track's staves (empty uses the name).
    SetTrackShortName {
        /// The track.
        track: TrackIndex,
        /// The short name.
        short_name: String,
    },
    /// Set the track's color.
    SetTrackColor {
        /// The track.
        track: TrackIndex,
        /// The new color.
        color: TrackColor,
    },
    /// Set the symbol the app draws for the track (an instrument icon).
    SetTrackSymbol {
        /// The track.
        track: TrackIndex,
        /// The instrument symbol.
        symbol: InstrumentSymbol,
    },
    /// Set the instrument the track is, as Guitar Pro stores it: whether it has strings.
    SetTrackInstrument {
        /// The track.
        track: TrackIndex,
        /// The instrument.
        instrument: InstrumentSymbol,
    },
    /// Set GuitarScore's own sound state for a track: the app's opaque payload (what
    /// plays the track, its tone and chain, its sends, ...), or `None` for its defaults.
    /// The Guitar Pro format has no field for it; the app saves it in the song's notes.
    SetTrackSound {
        /// The track.
        track: TrackIndex,
        /// The app's state, or `None` to clear it.
        state: Option<String>,
    },
    /// Add a further sound to a track (the track's own sound is sound 1).
    AddTrackSound {
        /// The track.
        track: TrackIndex,
        /// The new sound's name.
        name: String,
        /// Its General MIDI program, when it names one.
        program: Option<u8>,
        /// Its RSE path (what GP7 writes), when known.
        path: Option<String>,
    },
    /// Rename a sound of a track.
    RenameTrackSound {
        /// The track.
        track: TrackIndex,
        /// The sound, 1-based.
        sound: usize,
        /// The new name.
        name: String,
    },
    /// Set a sound's General MIDI program.
    SetTrackSoundProgram {
        /// The track.
        track: TrackIndex,
        /// The sound, 1-based.
        sound: usize,
        /// The program, 0 to 127.
        program: u8,
    },
    /// Delete a sound of a track (not its only one); its switches go too. When sound 1
    /// goes, sound 2 becomes the track's own.
    DeleteTrackSound {
        /// The track.
        track: TrackIndex,
        /// The sound, 1-based.
        sound: usize,
    },
    /// Move a sound of a track to another place in its list; the switches follow it.
    MoveTrackSound {
        /// The track.
        track: TrackIndex,
        /// The sound, 1-based.
        sound: usize,
        /// Its new place, 1-based (1 makes it the track's own sound).
        to: usize,
    },
    /// Make a track play one of its sounds from a point in a bar.
    SetSoundSwitch {
        /// The track.
        track: TrackIndex,
        /// The bar.
        measure: MeasureIndex,
        /// The place in the bar, in thousandths (0 to 1000).
        position: u16,
        /// The sound, 1-based.
        sound: usize,
        /// The sound as GP7 writes it (its RSE path), when known.
        value: Option<String>,
    },
    /// Remove the sound switch at a point in a bar.
    RemoveSoundSwitch {
        /// The track.
        track: TrackIndex,
        /// The bar.
        measure: MeasureIndex,
        /// The place in the bar, in thousandths (0 to 1000).
        position: u16,
    },
    /// Send messages to the player's MIDI device at a point in a bar.
    SetMidiPoint {
        /// The track.
        track: TrackIndex,
        /// The bar.
        measure: MeasureIndex,
        /// The place in the bar, in thousandths (0 to 1000).
        position: u16,
        /// What is sent, in this order.
        messages: Vec<gscore_model::MidiMessage>,
    },
    /// Remove the MIDI messages at a point in a bar.
    RemoveMidiPoint {
        /// The track.
        track: TrackIndex,
        /// The bar.
        measure: MeasureIndex,
        /// The place in the bar, in thousandths (0 to 1000).
        position: u16,
    },
    /// Make a track's volume or pan change at a point in a bar.
    SetMixPoint {
        /// The track.
        track: TrackIndex,
        /// The bar.
        measure: MeasureIndex,
        /// The place in the bar, in thousandths (0 to 1000).
        position: u16,
        /// What changes: the volume or the pan.
        target: gscore_model::MixTarget,
        /// The value from there on (0-127; 64 is the middle of a pan).
        value: u8,
        /// Whether the value moves evenly from there to the next point.
        gradual: bool,
    },
    /// Switch a track's volume or pan changes on or off; off, they stay in the song.
    SwitchMixPoints {
        /// The track.
        track: TrackIndex,
        /// What changes: the volume or the pan.
        target: gscore_model::MixTarget,
        /// Whether they are heard.
        on: bool,
    },
    /// Hold a track's sustain pedal down from one place to another, or keep it up there.
    SetPedal {
        /// The track.
        track: TrackIndex,
        /// The bar it starts in.
        measure: MeasureIndex,
        /// The place in that bar, in thousandths (0 to 1000).
        position: u16,
        /// The bar it ends in.
        to: MeasureIndex,
        /// The place in that bar, in thousandths (1000 is the bar's end).
        to_position: u16,
        /// Down, or up.
        on: bool,
    },
    /// Make the master's volume or pan change at a point in a bar.
    SetMasterPoint {
        /// The bar.
        measure: MeasureIndex,
        /// The place in the bar, in thousandths (0 to 1000).
        position: u16,
        /// What changes: the volume or the pan.
        target: gscore_model::MixTarget,
        /// The value from there on (0-127; 64 is the middle of a pan).
        value: u8,
        /// Whether the value moves evenly from there to the next point.
        gradual: bool,
    },
    /// Switch the master's volume or pan changes on or off; off, they stay in the song.
    SwitchMasterPoints {
        /// What changes: the volume or the pan.
        target: gscore_model::MixTarget,
        /// Whether they are heard.
        on: bool,
    },
    /// Remove the master's volume or pan change at a point in a bar.
    RemoveMasterPoint {
        /// The bar.
        measure: MeasureIndex,
        /// The place in the bar, in thousandths (0 to 1000).
        position: u16,
        /// What changes: the volume or the pan.
        target: gscore_model::MixTarget,
    },
    /// Make the tempo change at a point in a bar.
    SetTempoPoint {
        /// The bar.
        measure: MeasureIndex,
        /// The place in the bar, in thousandths (0 to 1000).
        position: u16,
        /// Quarter notes per minute.
        tempo: u32,
        /// Whether the tempo moves evenly from there to the next change.
        gradual: bool,
    },
    /// Say what is written at a tempo change.
    SetTempoLabel {
        /// The bar.
        measure: MeasureIndex,
        /// The place in the bar, in thousandths (0 to 1000).
        position: u16,
        /// What is written before the tempo, such as "rit."; empty for nothing.
        label: String,
        /// Whether the tempo is hidden in the score. It is played all the same.
        hidden: bool,
    },
    /// Remove the tempo change at a point in a bar.
    RemoveTempoPoint {
        /// The bar.
        measure: MeasureIndex,
        /// The place in the bar, in thousandths (0 to 1000).
        position: u16,
    },
    /// Remove a track's volume or pan change at a point in a bar.
    RemoveMixPoint {
        /// The track.
        track: TrackIndex,
        /// The bar.
        measure: MeasureIndex,
        /// The place in the bar, in thousandths (0 to 1000).
        position: u16,
        /// What changes: the volume or the pan.
        target: gscore_model::MixTarget,
    },
    /// Set GuitarScore's own song-wide sound state: the app's opaque payload (the mixer's
    /// reverb and compressor buses, ...), or `None` for the program's own settings.
    SetSongSound {
        /// The app's state, or `None` to clear it.
        state: Option<String>,
    },
    /// Set GuitarScore's own recording/video source and sync points, an opaque payload the
    /// app saves in its notes block, or `None` for no linked media.
    SetSongMedia {
        /// The app's media state, or `None` to clear it.
        state: Option<String>,
    },
    /// Set the track's volume (0-127).
    SetTrackVolume {
        /// The track.
        track: TrackIndex,
        /// The volume.
        volume: u8,
    },
    /// Choose which staves the track's page shows.
    SetTrackStaves {
        /// The track.
        track: TrackIndex,
        /// Notation and tab, tab only, or notation only.
        staves: TrackStaves,
    },
    /// Write the track on a grand staff, or on one staff again.
    SetGrandStaff {
        /// The track.
        track: TrackIndex,
        /// Whether it is on two staves.
        on: bool,
    },
    /// Set the master volume (0-127; 97, Guitar Pro's default, plays every track at its own
    /// volume).
    SetMasterVolume {
        /// The volume.
        volume: u8,
    },
    /// Set the master pan (0 left, 64 leaves every track's pan, 127 right).
    SetMasterPan {
        /// The pan.
        pan: u8,
    },
    /// Set the track's pan (0 left, 64 middle, 127 right).
    SetTrackPan {
        /// The track.
        track: TrackIndex,
        /// The pan.
        pan: u8,
    },
    /// Set the track's reverb send (0-127).
    SetTrackReverb {
        /// The track.
        track: TrackIndex,
        /// The send.
        reverb: u8,
    },
    /// Set the track's chorus send (0-127).
    SetTrackChorus {
        /// The track.
        track: TrackIndex,
        /// The send.
        chorus: u8,
    },
    /// Let every note of a track ring on (Guitar Pro's "Let ring throughout").
    SetTrackLetRing {
        /// The track.
        track: TrackIndex,
        /// Whether its notes ring on.
        on: bool,
    },
    /// Mute or unmute the track.
    SetTrackMute {
        /// The track.
        track: TrackIndex,
        /// Whether it is muted.
        mute: bool,
    },
    /// Solo or unsolo the track.
    SetTrackSolo {
        /// The track.
        track: TrackIndex,
        /// Whether it is soloed.
        solo: bool,
    },
    /// Set the track's General MIDI program (the SoundFont preset it plays).
    SetTrackProgram {
        /// The track.
        track: TrackIndex,
        /// The program, 0 to 127.
        program: u8,
    },
    /// Make the track a drum kit, or an ordinary instrument again.
    SetTrackDrums {
        /// The track.
        track: TrackIndex,
        /// Whether the track is a drum kit.
        drums: bool,
    },
    /// Set the track's capo fret (0 for none).
    SetTrackCapo {
        /// The track.
        track: TrackIndex,
        /// The capo fret.
        capo: u8,
    },
    /// Set how the track's instrument is written: how far it sounds above the notes on its
    /// staff. The tab and the sound stay.
    SetTrackWrittenPitch {
        /// The track.
        track: TrackIndex,
        /// Semitones (-2 for a B flat trumpet).
        semitones: i32,
        /// Octaves (-1 for a guitar).
        octave: i32,
    },
    /// Show the notes that sound on every staff, not the ones written for the instrument.
    SetConcertTone {
        /// Whether the score is in concert tone.
        on: bool,
    },
    /// Change how many strings the track has.
    SetTrackStrings {
        /// The track.
        track: TrackIndex,
        /// The number of strings.
        strings: usize,
    },
    /// Give the track other strings and another capo; its notes keep their pitch.
    SetTrackTuning {
        /// The track.
        track: TrackIndex,
        /// The open strings, the lowest first.
        strings: Vec<Pitch>,
        /// The capo fret.
        capo: u8,
    },
    /// Set one string's open pitch.
    SetTrackStringPitch {
        /// The track.
        track: TrackIndex,
        /// The string (1 = highest).
        string: StringNumber,
        /// The open-string pitch.
        pitch: Pitch,
    },
    /// Name the track's tuning (empty: named by its notes).
    SetTrackTuningName {
        /// The track.
        track: TrackIndex,
        /// The name.
        name: String,
    },
    /// Write a line around the music (title block, copyright, page number, later pages'
    /// header) as `line` has it.
    SetPageLine {
        /// Which line.
        kind: PageLineKind,
        /// How it is written.
        line: PageLine,
    },
    /// Set how the song is printed: paper, margins, score size, header and footer.
    SetPageSetup {
        /// The new page setup.
        setup: PageSetup,
    },
    /// Make a measure of a track start a new line or page, or remove its break.
    SetSystemBreak {
        /// The track.
        track: TrackIndex,
        /// The measure (not the first).
        measure: MeasureIndex,
        /// The break.
        kind: SystemBreak,
    },
    /// Start a new line at a measure when all tracks are shown together (Guitar Pro's
    /// multitrack layout), or remove that break.
    SetScoreLineBreak {
        /// The measure (not the first, for a break).
        measure: MeasureIndex,
        /// Whether a line starts there.
        on: bool,
    },
    /// Set the rules the lines of the song or of one view follow (`None`: nothing is set for
    /// it any more, also not for its sections or by hand).
    SetLineRules {
        /// The whole song or a view.
        scope: LineScope,
        /// The rules.
        rules: Option<LineRules>,
    },
    /// Base the lines of a view on others: whose rules hold where it has none of its own.
    SetLineBase {
        /// A track alone or a score view.
        scope: LineScope,
        /// What they are based on.
        base: LineBase,
    },
    /// Set the rules of a section's lines; what they leave open follows the song's.
    SetSectionLineRules {
        /// The whole song or a view.
        scope: LineScope,
        /// The measure the section starts at.
        measure: MeasureIndex,
        /// The rules.
        rules: LineRules,
    },
    /// Give one line of a section a number of bars of its own, or take that back.
    SetLineBars {
        /// The whole song or a view.
        scope: LineScope,
        /// The measure the section starts at; the first one also for the bars before the
        /// first section.
        measure: MeasureIndex,
        /// Which of the section's lines, from 0.
        line: usize,
        /// The bars it holds; `None` as the rules say.
        bars: Option<u8>,
    },
    /// Take the lines the file was saved with over into the rules.
    TakeFileLines {
        /// The whole song or a track.
        scope: LineScope,
    },
    /// Limit how many bars a line of a track holds (`None`: as many as fit).
    SetBarsPerSystem {
        /// The track.
        track: TrackIndex,
        /// The limit, 1 to 32.
        bars: Option<u8>,
    },
    /// Guitar Pro's design mode: a bar's width, in percent of its natural width
    /// (`None`: natural). With `track` none the whole song's bars at that measure change;
    /// else that staff's own bar, which overrides the song's.
    SetMeasureScale {
        /// The track whose bar it is, or `None` for the song's.
        track: Option<TrackIndex>,
        /// Which staff of the track (0 for most tracks).
        staff: StaffIndex,
        /// The measure.
        measure: MeasureIndex,
        /// The width in percent, 25 to 400, or `None` for the natural width.
        percent: Option<u16>,
    },
    /// Guitar Pro's design mode: move a beat's column, in hundredths of a staff space
    /// (negative moves it left; `None` puts it back).
    SetBeatSpacing {
        /// The beat.
        at: BeatPosition,
        /// The offset in hundredths of a staff space, -400 to 400.
        offset: Option<i16>,
    },
    /// Design mode: move a mark of a beat, or put it back where the layout has it.
    MoveMark {
        /// The beat.
        at: BeatPosition,
        /// Which of its marks.
        mark: gscore_model::BeatMark,
        /// Where it goes.
        place: MarkMove,
    },
    /// Set one text field of the song.
    SetSongText {
        /// Which field.
        field: SongTextField,
        /// The new text.
        text: String,
    },
    /// Set the song's initial tempo.
    SetTempo {
        /// Quarter notes per minute.
        tempo: u32,
    },
    /// Transpose what the song sounds like by `semitones` (1 to 12 up or down), keeping the
    /// written notes as they are.
    TransposeSong {
        /// Semitones, positive for higher.
        semitones: i32,
    },
    /// Set the whole song's transposition (the number typed in the toolbar).
    SetTransposition {
        /// Semitones, positive for higher, 0 for none.
        semitones: i32,
    },
    /// Transpose what one track sounds like, like [`Self::TransposeSong`].
    TransposeTrack {
        /// The track.
        track: TrackIndex,
        /// Semitones, positive for higher.
        semitones: i32,
    },
    /// Move the notes of the whole song (`track` `None`) or of one track `semitones` up or
    /// down on the fretboard, re-fingered so the tablature shows the new pitches.
    TransposeNotes {
        /// The one track, or `None` for every track.
        track: Option<TrackIndex>,
        /// Semitones, positive for higher.
        semitones: i32,
    },
    /// Change every instrument's tuning by `semitones`, keeping the fret numbers and the
    /// tablature; tracks without a real tuning have their notes moved, and the whole song
    /// moves its key signatures too.
    TransposeTunings {
        /// The one track, or `None` for the whole song.
        track: Option<TrackIndex>,
        /// Semitones, positive for higher.
        semitones: i32,
    },
    /// Switch the song's transposition on or off (a listening aid; the value is kept).
    SetTransposeActive {
        /// Whether the transposition is applied.
        active: bool,
    },
    /// Remove a beat's notes, leaving a rest.
    SetBeatRest {
        /// The beat.
        at: BeatPosition,
    },
    /// Make a note dead (muted) or normal again.
    SetDeadNote {
        /// The beat.
        at: BeatPosition,
        /// The string.
        string: StringNumber,
        /// Whether it is dead.
        dead: bool,
    },
    /// Set how loud a beat's notes are played.
    SetDynamic {
        /// The beat.
        at: BeatPosition,
        /// The dynamic mark.
        dynamic: Dynamic,
    },
    /// Restore a tie on a pasted note without extending it over earlier beats.
    PasteTie {
        /// The pasted beat.
        at: BeatPosition,
        /// The string carrying the copied tie.
        string: StringNumber,
    },
    /// Tie a note to the previous one, or remove the tie.
    SetTie {
        /// The beat.
        at: BeatPosition,
        /// The string.
        string: StringNumber,
        /// Whether it is tied.
        tie: bool,
    },
    /// Tie every note of a beat to the note on its string in the previous beat, or remove
    /// those ties.
    SetBeatTie {
        /// The beat.
        at: BeatPosition,
        /// Whether the notes are tied.
        tie: bool,
    },
    /// Make a beat a grace beat (its notes ornament the next beat and take no time), or an
    /// ordinary beat again.
    SetGraceBeat {
        /// The beat.
        at: BeatPosition,
        /// Whether it is a grace beat.
        grace: bool,
    },
    /// Set the text written above a beat; an empty text removes it.
    SetBeatText {
        /// The beat.
        at: BeatPosition,
        /// The new text.
        text: String,
    },
    /// Set one lyric line: where its text starts and the text (an empty text removes it).
    SetLyricLine {
        /// The track whose lyrics change; `None` is the lyric track GP3-5 files carry
        /// (command lines written before every track had its own lyrics).
        track: Option<TrackIndex>,
        /// The line, 0 to 4 (the first is 1 in the command line).
        line: u8,
        /// The measure the first syllable starts at.
        start: MeasureIndex,
        /// The syllables, separated by spaces.
        text: String,
    },
    /// Set the chord diagram shown at a beat; `None` removes it.
    SetChordDiagram {
        /// The beat.
        at: BeatPosition,
        /// The diagram, or `None` to remove it.
        diagram: Option<ChordDiagram>,
    },
    /// Set the tempo a measure starts at.
    SetMeasureTempo {
        /// The measure.
        measure: MeasureIndex,
        /// Quarter notes per minute.
        tempo: u32,
    },
    /// Set a measure's time signature.
    SetTimeSignature {
        /// The measure.
        measure: MeasureIndex,
        /// Beats per measure.
        numerator: u8,
        /// Note value of one beat.
        denominator: u16,
    },
    /// Set exactly one measure's time signature; the bars after it keep theirs (a paste).
    SetTimeSignatureHere {
        /// The measure.
        measure: MeasureIndex,
        /// Beats per measure.
        numerator: u8,
        /// Note value of one beat.
        denominator: u16,
    },
    /// Set a measure's key signature.
    SetKeySignature {
        /// The measure.
        measure: MeasureIndex,
        /// Sharps (positive) or flats (negative), -7 to 7.
        key: i8,
        /// Whether the key is minor.
        minor: bool,
    },
    /// Set (or replace) a measure's section marker.
    SetSection {
        /// The measure.
        measure: MeasureIndex,
        /// The section's title.
        title: String,
        /// The marker's color.
        color: TrackColor,
    },
    /// Remove a measure's section marker.
    ClearSection {
        /// The measure.
        measure: MeasureIndex,
    },
    /// Set a measure's repeat signs and alternative endings.
    SetRepeat {
        /// The measure.
        measure: MeasureIndex,
        /// The repeat signs and endings.
        repeat: Repeat,
    },
    /// Show a double barline at the end of a measure, or remove it.
    SetDoubleBar {
        /// The measure.
        measure: MeasureIndex,
        /// Whether the barline is doubled.
        double_bar: bool,
    },
    /// Set a measure's feel (triplet feel).
    SetFeel {
        /// The measure.
        measure: MeasureIndex,
        /// The feel.
        feel: Feel,
    },
    /// Set a named view of the score (GuitarScore's own; saved in the song's notes), or
    /// add one when `view` is one past the last.
    SetScoreView {
        /// The view, 0-based.
        view: usize,
        /// Its name.
        name: String,
        /// The tracks shown, top to bottom, with their staves.
        tracks: Vec<ViewTrack>,
        /// Whether a track is left out of a line where it has no note.
        hide_empty_staves: bool,
    },
    /// Remove a named view of the score.
    DeleteScoreView {
        /// The view, 0-based.
        view: usize,
    },
    /// Show or hide a track when all tracks are shown together (Guitar Pro's eye).
    SetTrackVisible {
        /// The track.
        track: TrackIndex,
        /// Whether it is shown.
        visible: bool,
    },
    /// Switch Guitar Pro's multivoice mode: every voice black and open to edits, or only
    /// the cursor's.
    SetMultiVoice {
        /// Whether it is on.
        on: bool,
    },
    /// Set a measure's navigation signs (codas, segnos, fine, D.C./D.S. jumps); empty
    /// clears them.
    SetDirections {
        /// The measure.
        measure: MeasureIndex,
        /// The signs, in [`Direction::ALL`] order, each once.
        directions: Vec<Direction>,
    },
    /// Set or clear the fermata over a beat of a measure.
    SetFermata {
        /// The measure.
        measure: MeasureIndex,
        /// Where in the measure (from its start, whole notes): over the beat starting there.
        at: gscore_model::Duration,
        /// The fermata, or `None` to clear it.
        fermata: Option<Fermata>,
    },
    /// Set the clef of one track's standard-notation staff from a measure on.
    SetClef {
        /// The track.
        track: TrackIndex,
        /// The first measure.
        measure: MeasureIndex,
        /// The last one; `None` for until the next clef change.
        last: Option<MeasureIndex>,
        /// The clef.
        clef: Clef,
    },
    /// Make the song's first bar a pickup bar (an upbeat), or a whole bar again.
    SetPickup {
        /// Whether it is only as long as its notes.
        pickup: bool,
    },
    /// Set or clear a measure's free time (no metronome).
    SetFreeTime {
        /// The measure.
        measure: MeasureIndex,
        /// Whether the measure is in free time.
        free_time: bool,
    },
    /// Set or clear a measure's bar-repetition (simile) mark.
    SetSimileMark {
        /// The track.
        track: TrackIndex,
        /// The measure.
        measure: MeasureIndex,
        /// The mark, or `None` to clear it.
        mark: Option<SimileMark>,
    },
    /// Set or clear one effect of a note.
    SetNoteEffect {
        /// The beat.
        at: BeatPosition,
        /// The string.
        string: StringNumber,
        /// The effect and its new state.
        effect: NoteEffect,
    },
    /// Bend the whole held note a note belongs to (struck and tied on, over barlines) with
    /// one shape over its length, or clear every piece's bend. Each written note gets the
    /// part of the shape in its own time, as Guitar Pro stores it.
    SetHeldBend {
        /// A beat of the held note.
        at: BeatPosition,
        /// The string.
        string: StringNumber,
        /// The bend over the whole held note, from 0 to 12 over its length; `None` clears.
        shape: Option<BendShape>,
    },
    /// Palm mutes on or off for every note of a range that is on the chosen strings and
    /// within the fret range (Tools › Palm mutes), as one edit.
    SetPalmMutes {
        /// The notes' range: a beat selection, or bars of one track or of every track.
        range: Selection,
        /// Which notes of it.
        filter: NoteFilter,
        /// On or off.
        on: bool,
    },
    /// Let ring on or off for the notes [`Command::SetPalmMutes`] would take, as one edit.
    SetLetRings {
        /// The notes' range: a beat selection, or bars of one track or of every track.
        range: Selection,
        /// Which notes of it.
        filter: NoteFilter,
        /// On or off.
        on: bool,
    },
    /// The chosen notes of a range to the string beside theirs, at the same pitch or on the
    /// same fret, with their effects; the notes a tie, hammer-on or slide joins them to move along.
    MoveToString {
        /// The notes' range: a beat selection, or bars of one track or of every track.
        range: Selection,
        /// Which notes of it.
        filter: NoteFilter,
        /// Which way, and what stays.
        step: gscore_model::StringStep,
    },
    /// The chosen notes of a range to the strings where they lie in a part of the neck, or as
    /// near to it as they can be played.
    Refinger {
        /// The notes' range: a beat selection, or bars of one track or of every track.
        range: Selection,
        /// Which notes of it.
        filter: NoteFilter,
        /// The frets and strings to play them on.
        area: gscore_model::NeckArea,
    },
    /// The notes of a range moved by semitones or by steps of the key's scale, with the chords
    /// over them.
    TransposePassage {
        /// Whole beats: a beat selection, or bars of one track or of every track.
        range: Selection,
        /// How far.
        by: TransposeBy,
        /// The notes, the chord names or both.
        parts: PassageParts,
    },
    /// Bars whose beats do not add up to their time signature made right with rests at their
    /// end; the notes stay.
    FixBars {
        /// The bars: of one track or of every track, or of one voice.
        range: Selection,
    },
    /// Notes of one voice moved to another, at their time and with their length; notes joined
    /// with them by a tie, hammer-on or slide move along.
    MoveToVoice {
        /// The notes' range: a beat selection, or bars of one track or of every track.
        range: Selection,
        /// Which notes of it.
        filter: NoteFilter,
        /// The voice they are in (a beat selection's own).
        from: VoiceIndex,
        /// The voice they go to.
        to: VoiceIndex,
    },
    /// Two voices swapped in whole bars.
    SwapVoices {
        /// The bars: of one track or of every track.
        range: Selection,
        /// One voice.
        from: VoiceIndex,
        /// The other one.
        to: VoiceIndex,
    },
    /// Voices merged into the first one in whole bars; rests they leave disappear.
    ClearVoices {
        /// The bars: of one track or of every track.
        range: Selection,
        /// The voice; `None` for every one after the first.
        voice: Option<VoiceIndex>,
    },
    /// Set or clear one effect of a whole beat.
    SetBeatEffect {
        /// The beat.
        at: BeatPosition,
        /// The effect and its new state.
        effect: BeatEffect,
    },
    /// Several edits applied and undone as one step.
    Batch {
        /// The edits, in order (no `undo`/`redo`).
        commands: Vec<Command>,
    },
    /// Undo the last edit (handled by [`crate::Editor`]).
    Undo,
    /// Redo the last undone edit (handled by [`crate::Editor`]).
    Redo,
}

/// A mixer value's name in a command line.
pub(crate) fn target_name(target: gscore_model::MixTarget) -> &'static str {
    match target {
        gscore_model::MixTarget::Volume => "volume",
        gscore_model::MixTarget::Pan => "pan",
    }
}

/// The `for` parameter of a line's rules; nothing for the whole song.
fn line_scope_text(scope: LineScope) -> String {
    match scope {
        LineScope::Song => String::new(),
        LineScope::Track(track) => format!(" for=track{}", track.get().saturating_add(1)),
        LineScope::View(view) => format!(" for=view{}", view.saturating_add(1)),
    }
}

/// The parameters of a line's rules that are set.
fn line_rules_text(rules: LineRules) -> String {
    use gscore_model::line_rule_ids::{bars_id, last_id, start_id};
    let mut text = String::new();
    if let Some(bars) = rules.bars {
        text.push_str(&format!(" bars={}", bars_id(bars)));
    }
    if let Some(on) = rules.even_grid {
        text.push_str(&format!(" even={on}"));
    }
    if let Some(start) = rules.start {
        text.push_str(&format!(" start={}", start_id(start)));
    }
    if let Some(last) = rules.last {
        text.push_str(&format!(" last={}", last_id(last)));
    }
    text
}

fn line_rules_fit(rules: &LineRules) -> bool {
    match rules.bars {
        Some(gscore_model::LineBars::Number(bars)) => (1..=MAX_BARS_PER_SYSTEM).contains(&bars),
        _ => true,
    }
}

impl Command {
    /// The command as one line of the command language, which [`crate::parse_line`] reads
    /// back as the same command (positions 1-based). The recovery journal stores commands
    /// this way.
    pub fn to_line(&self) -> String {
        let one = |index: usize| index.saturating_add(1);
        let at = |at: &BeatPosition| {
            // The staff is written only when it is not the track's first: a line without
            // one (from a journal written before staves were editable) means staff 1.
            let staff = match at.staff.get() {
                0 => String::new(),
                index => format!(" staff={}", one(index)),
            };
            format!(
                "track={}{staff} measure={} voice={} beat={}",
                one(at.track.get()),
                one(at.measure.get()),
                one(at.voice.get()),
                one(at.beat.get())
            )
        };
        let id = self.info().id;
        match self {
            Command::SetFret {
                at: p,
                string,
                fret,
            } => format!("{id} {} string={} fret={}", at(p), string.get(), fret.get()),
            Command::ClearNote { at: p, string } => {
                format!("{id} {} string={}", at(p), string.get())
            }
            Command::MoveNote {
                at: p,
                string,
                semitones,
            } => format!(
                "{id} {} string={} semitones={semitones}",
                at(p),
                string.get()
            ),
            Command::PasteBeats { at: p, music } => {
                format!("{id} {} music={}", at(p), music.encoded)
            }
            Command::PasteNote {
                at: p,
                string,
                music,
            } => {
                let string = string.get();
                format!("{id} {} string={string} music={}", at(p), music.encoded)
            }
            Command::SetDuration { at: p, duration } | Command::InsertBeat { at: p, duration } => {
                format!("{id} {} duration={duration}", at(p))
            }
            Command::DeleteBeat { at: p } => format!("{id} {}", at(p)),
            Command::InsertMeasure { measure } | Command::DeleteMeasure { measure } => {
                format!("{id} measure={}", one(measure.get()))
            }
            Command::MoveMeasures { from, count, to } => format!(
                "{id} measure={} count={count} to={}",
                one(from.get()),
                one(to.get())
            ),
            Command::InsertTrack { at: track }
            | Command::DeleteTrack { track }
            | Command::DuplicateTrack { track } => format!("{id} track={}", one(track.get())),
            Command::MoveTrack { from, to } => {
                format!("{id} from={} to={}", one(from.get()), one(to.get()))
            }
            Command::SetTrackShortName { track, short_name } => format!(
                "{id} track={} short_name={}",
                one(track.get()),
                crate::parse::encode_text(short_name)
            ),
            Command::RenameTrack { track, name } => format!(
                "{id} track={} name={}",
                one(track.get()),
                crate::parse::encode_text(name)
            ),
            Command::SetTrackColor { track, color } => {
                format!("{id} track={} color={:06x}", one(track.get()), color.rgb())
            }
            Command::SetTrackSymbol { track, symbol } => {
                format!("{id} track={} symbol={}", one(track.get()), symbol.id())
            }
            Command::SetTrackInstrument { track, instrument } => {
                let instrument = instrument.id();
                format!("{id} track={} instrument={instrument}", one(track.get()))
            }
            Command::SetTrackSound { track, state } => format!(
                "{id} track={} state={}",
                one(track.get()),
                state
                    .as_deref()
                    .map_or_else(|| "none".to_owned(), crate::parse::encode_text)
            ),
            Command::SetSongSound { state } => format!(
                "{id} state={}",
                state
                    .as_deref()
                    .map_or_else(|| "none".to_owned(), crate::parse::encode_text)
            ),
            Command::AddTrackSound {
                track,
                name,
                program,
                path,
            } => format!(
                "{id} track={} name={} program={} path={}",
                one(track.get()),
                crate::parse::encode_text(name),
                program.map_or_else(|| "none".to_owned(), |program| program.to_string()),
                path.as_deref()
                    .map_or_else(|| "none".to_owned(), crate::parse::encode_text)
            ),
            Command::RenameTrackSound { track, sound, name } => format!(
                "{id} track={} sound={} name={}",
                one(track.get()),
                *sound,
                crate::parse::encode_text(name)
            ),
            Command::SetTrackSoundProgram {
                track,
                sound,
                program,
            } => format!(
                "{id} track={} sound={} program={program}",
                track.get().saturating_add(1),
                *sound
            ),
            Command::MoveTrackSound { track, sound, to } => format!(
                "{id} track={} sound={} to={}",
                track.get().saturating_add(1),
                *sound,
                *to
            ),
            Command::DeleteTrackSound { track, sound } => {
                format!(
                    "{id} track={} sound={}",
                    track.get().saturating_add(1),
                    *sound
                )
            }
            Command::SetSoundSwitch {
                track,
                measure,
                position,
                sound,
                value,
            } => format!(
                "{id} track={} measure={} position={position} sound={} value={}",
                one(track.get()),
                one(measure.get()),
                *sound,
                value
                    .as_deref()
                    .map_or_else(|| "none".to_owned(), crate::parse::encode_text)
            ),
            Command::SetMidiPoint {
                track,
                measure,
                position,
                messages,
            } => format!(
                "{id} track={} measure={} position={position} messages={}",
                one(track.get()),
                one(measure.get()),
                crate::parse::encode_text(&gscore_model::MidiMessage::list_text(messages))
            ),
            Command::RemoveMidiPoint {
                track,
                measure,
                position,
            } => format!(
                "{id} track={} measure={} position={position}",
                one(track.get()),
                one(measure.get())
            ),
            Command::RemoveSoundSwitch {
                track,
                measure,
                position,
            } => format!(
                "{id} track={} measure={} position={position}",
                one(track.get()),
                one(measure.get())
            ),
            Command::SetMixPoint {
                track,
                measure,
                position,
                target,
                value,
                gradual,
            } => format!(
                "{id} track={} measure={} position={position} target={} value={value} \
                 gradual={gradual}",
                one(track.get()),
                one(measure.get()),
                target_name(*target),
            ),
            Command::SetMasterPoint {
                measure,
                position,
                target,
                value,
                gradual,
            } => format!(
                "{id} measure={} position={position} target={} value={value} gradual={gradual}",
                one(measure.get()),
                target_name(*target),
            ),
            Command::SetPedal {
                track,
                measure,
                position,
                to,
                to_position,
                on,
            } => format!(
                "{id} track={} measure={} position={position} to={} to_position={to_position} \
                 on={on}",
                one(track.get()),
                one(measure.get()),
                one(to.get()),
            ),
            Command::SwitchMasterPoints { target, on } => {
                format!("{id} target={} on={on}", target_name(*target))
            }
            Command::RemoveMasterPoint {
                measure,
                position,
                target,
            } => format!(
                "{id} measure={} position={position} target={}",
                one(measure.get()),
                target_name(*target)
            ),
            Command::SetTempoPoint {
                measure,
                position,
                tempo,
                gradual,
            } => format!(
                "{id} measure={} position={position} tempo={tempo} gradual={gradual}",
                one(measure.get())
            ),
            Command::SetTempoLabel {
                measure,
                position,
                label,
                hidden,
            } => format!(
                "{id} measure={} position={position} label={} hidden={hidden}",
                one(measure.get()),
                crate::parse::encode_text(label)
            ),
            Command::RemoveTempoPoint { measure, position } => {
                format!("{id} measure={} position={position}", one(measure.get()))
            }
            Command::SwitchMixPoints { track, target, on } => format!(
                "{id} track={} target={} on={on}",
                one(track.get()),
                target_name(*target)
            ),
            Command::RemoveMixPoint {
                track,
                measure,
                position,
                target,
            } => format!(
                "{id} track={} measure={} position={position} target={}",
                one(track.get()),
                one(measure.get()),
                target_name(*target)
            ),
            Command::SetSongMedia { state } => format!(
                "{id} state={}",
                state
                    .as_deref()
                    .map_or_else(|| "none".to_owned(), crate::parse::encode_text)
            ),
            Command::SetTrackVolume { track, volume } => {
                format!("{id} track={} volume={volume}", one(track.get()))
            }
            Command::SetTrackPan { track, pan } => {
                format!("{id} track={} pan={pan}", one(track.get()))
            }
            Command::SetTrackReverb { track, reverb } => {
                format!("{id} track={} reverb={reverb}", one(track.get()))
            }
            Command::SetTrackChorus { track, chorus } => {
                format!("{id} track={} chorus={chorus}", one(track.get()))
            }
            Command::SetTrackStaves { track, staves } => {
                format!("{id} track={} staves={}", one(track.get()), staves.id())
            }
            Command::SetGrandStaff { track, on } => {
                format!("{id} track={} on={on}", one(track.get()))
            }
            Command::SetMasterVolume { volume } => format!("{id} volume={volume}"),
            Command::SetMasterPan { pan } => format!("{id} pan={pan}"),
            Command::SetTrackLetRing { track, on } => {
                format!("{id} track={} on={on}", one(track.get()))
            }
            Command::SetTrackMute { track, mute } => {
                format!("{id} track={} mute={mute}", one(track.get()))
            }
            Command::SetTrackSolo { track, solo } => {
                format!("{id} track={} solo={solo}", one(track.get()))
            }
            Command::SetTrackProgram { track, program } => {
                format!("{id} track={} program={program}", one(track.get()))
            }
            Command::SetTrackDrums { track, drums } => {
                format!("{id} track={} drums={drums}", one(track.get()))
            }
            Command::SetTrackCapo { track, capo } => {
                format!("{id} track={} capo={capo}", one(track.get()))
            }
            Command::SetTrackWrittenPitch {
                track,
                semitones,
                octave,
            } => format!(
                "{id} track={} semitones={semitones} octave={octave}",
                one(track.get())
            ),
            Command::SetConcertTone { on } => format!("{id} on={on}"),
            Command::SetTrackStrings { track, strings } => {
                format!("{id} track={} strings={strings}", one(track.get()))
            }
            Command::SetTrackTuning {
                track,
                strings,
                capo,
            } => {
                let strings: Vec<String> = strings.iter().map(ToString::to_string).collect();
                let strings = strings.join(",");
                format!(
                    "{id} track={} strings={strings} capo={capo}",
                    one(track.get())
                )
            }
            Command::SetTrackStringPitch {
                track,
                string,
                pitch,
            } => format!(
                "{id} track={} string={} pitch={pitch}",
                one(track.get()),
                string.get()
            ),
            Command::SetTrackTuningName { track, name } => format!(
                "{id} track={} name={}",
                one(track.get()),
                crate::parse::encode_text(name)
            ),
            Command::SetSongText { field, text } => {
                format!(
                    "{id} field={} text={}",
                    field.id(),
                    crate::parse::encode_text(text)
                )
            }
            Command::SetPageLine { kind, line } => {
                let mut said = format!("{id} line={}", kind.id());
                if let Some(text) = &line.text {
                    said.push_str(&format!(" text={}", crate::parse::encode_text(text)));
                }
                if let Some(align) = line.align {
                    said.push_str(&format!(" align={}", align.id()));
                }
                if let Some(size) = line.size {
                    said.push_str(&format!(" size={}", f32::from(size) / 10.0));
                }
                if let Some(bold) = line.bold {
                    said.push_str(&format!(" bold={bold}"));
                }
                said.push_str(&format!(" shown={}", line.shown));
                said
            }
            Command::SetPageSetup { setup } => format!(
                "{id} width={} height={} top={} right={} bottom={} left={} scale={} \
                 page_numbers={} copyright={} header={} tab_rhythm={} chord_list={} diagrams={} \
                 bar_numbers={} lyrics={} dynamics={} slide_text={} concert_tone={} \
                 standard_reading={} tab_voices={} first_indent={} line_space={}",
                setup.width_mm,
                setup.height_mm,
                setup.margins.top,
                setup.margins.right,
                setup.margins.bottom,
                setup.margins.left,
                setup.scale_percent,
                setup.page_numbers,
                setup.copyright,
                setup.running_header,
                setup.tab_rhythm,
                setup.chord_list,
                setup.diagrams,
                setup.bar_numbers.id(),
                setup.lyrics.id(),
                setup.dynamics,
                setup.slide_text,
                setup.concert_tone,
                setup.standard_reading,
                setup.tab_voices.map(gscore_model::TabRhythm::id).join(","),
                setup.first_indent_mm,
                setup.line_space_percent
            ),
            Command::SetSystemBreak {
                track,
                measure,
                kind,
            } => format!(
                "{id} track={} measure={} break={}",
                one(track.get()),
                one(measure.get()),
                crate::parse::system_break_id(*kind)
            ),
            Command::SetScoreLineBreak { measure, on } => {
                format!("{id} measure={} on={on}", one(measure.get()))
            }
            Command::SetLineRules { scope, rules } => format!(
                "{id}{}{}",
                line_scope_text(*scope),
                rules.map_or_else(|| " on=false".to_owned(), line_rules_text)
            ),
            Command::SetLineBase { scope, base } => {
                let base = match base {
                    LineBase::Auto => "auto".to_owned(),
                    LineBase::Song => "song".to_owned(),
                    LineBase::View(view) => format!("view{}", one(*view)),
                };
                format!("{id}{} base={base}", line_scope_text(*scope))
            }
            Command::SetSectionLineRules {
                scope,
                measure,
                rules,
            } => format!(
                "{id}{} measure={}{}",
                line_scope_text(*scope),
                one(measure.get()),
                line_rules_text(*rules)
            ),
            Command::SetLineBars {
                scope,
                measure,
                line,
                bars,
            } => format!(
                "{id}{} measure={} line={}{}",
                line_scope_text(*scope),
                one(measure.get()),
                one(*line),
                bars.map_or_else(String::new, |bars| format!(" bars={bars}"))
            ),
            Command::TakeFileLines { scope } => format!("{id}{}", line_scope_text(*scope)),
            Command::SetBarsPerSystem { track, bars } => format!(
                "{id} track={} bars={}",
                one(track.get()),
                bars.map_or_else(|| "auto".to_owned(), |bars| bars.to_string())
            ),
            Command::SetMeasureScale {
                track,
                staff,
                measure,
                percent,
            } => {
                let width = percent.map_or_else(|| "auto".to_owned(), |p| p.to_string());
                match track {
                    Some(track) if staff.get() > 0 => format!(
                        "{id} track={} staff={} measure={} width={width}",
                        one(track.get()),
                        // The staff is written 1-based, like a position's.
                        one(staff.get()),
                        one(measure.get())
                    ),
                    Some(track) => format!(
                        "{id} track={} measure={} width={width}",
                        one(track.get()),
                        one(measure.get())
                    ),
                    None => format!("{id} measure={} width={width}", one(measure.get())),
                }
            }
            Command::SetBeatSpacing { at: p, offset } => {
                let offset = offset.map_or_else(|| "0".to_owned(), |o| o.to_string());
                format!("{id} {} offset={offset}", at(p))
            }
            Command::MoveMark { at: p, mark, place } => {
                let string = mark
                    .string
                    .map_or_else(String::new, |string| format!(" string={}", string.get()));
                let place = match place {
                    MarkMove::To(place) => {
                        let (line, staves) = (place.line.id(), place.staves.id());
                        let end = |name: &str, (x, y): (i16, i16)| match (x, y) {
                            (0, 0) => String::new(),
                            _ => format!(" {name}={x},{y}"),
                        };
                        format!(
                            " x={} y={} line={line} staves={staves}{}{}",
                            place.x,
                            place.y,
                            end("start", place.ends.start),
                            end("end", place.ends.end)
                        )
                    }
                    MarkMove::Back(staves) => format!(" x=none staves={}", staves.id()),
                    MarkMove::BackEverywhere => " x=none".to_owned(),
                };
                format!("{id} {} mark={}{string}{place}", at(p), mark.id())
            }
            Command::SetTempo { tempo } => format!("{id} tempo={tempo}"),
            Command::SetTransposition { semitones } => format!("{id} semitones={semitones}"),
            Command::TransposeSong { semitones } => format!("{id} semitones={semitones}"),
            Command::TransposeTrack { track, semitones } => {
                format!("{id} track={} semitones={semitones}", one(track.get()))
            }
            Command::TransposeNotes { track, semitones } => match track {
                Some(track) => format!("{id} track={} semitones={semitones}", one(track.get())),
                None => format!("{id} semitones={semitones}"),
            },
            Command::TransposeTunings { track, semitones } => match track {
                Some(track) => format!("{id} track={} semitones={semitones}", one(track.get())),
                None => format!("{id} semitones={semitones}"),
            },
            Command::SetTransposeActive { active } => format!("{id} on={active}"),
            Command::SetBeatRest { at: p } => format!("{id} {}", at(p)),
            Command::PasteTie { at: p, string } => {
                format!("{id} {} string={}", at(p), string.get())
            }
            Command::SetTie { at: p, string, tie } => {
                format!("{id} {} string={} tie={tie}", at(p), string.get())
            }
            Command::SetBeatTie { at: p, tie } => format!("{id} {} tie={tie}", at(p)),
            Command::SetGraceBeat { at: p, grace } => format!("{id} {} grace={grace}", at(p)),
            Command::SetBeatText { at: p, text } => {
                format!("{id} {} text={}", at(p), crate::parse::encode_text(text))
            }
            Command::SetLyricLine {
                track,
                line,
                start,
                text,
            } => format!(
                "{id}{} line={} measure={} text={}",
                track.map_or_else(String::new, |track| format!(" track={}", one(track.get()))),
                line.saturating_add(1),
                one(start.get()),
                crate::parse::encode_text(text)
            ),
            Command::SetChordDiagram { at: p, diagram } => match diagram {
                Some(diagram) => {
                    // One fret per string in order is written as a plain list; any other
                    // shape names each fret's string, so replaying gives the same diagram.
                    let in_order = diagram
                        .frets
                        .iter()
                        .enumerate()
                        .all(|(index, (string, _))| usize::from(*string) == index);
                    let frets: Vec<String> = diagram
                        .frets
                        .iter()
                        .map(|(string, fret)| {
                            if in_order {
                                fret.to_string()
                            } else {
                                format!("{string}:{fret}")
                            }
                        })
                        .collect();
                    let default = ChordDiagram::new("");
                    let mut line = format!(
                        "{id} {} name={} base={} frets={}",
                        at(p),
                        crate::parse::encode_text(&diagram.name),
                        diagram.base_fret,
                        frets.join(",")
                    );
                    if diagram.string_count != default.string_count {
                        line.push_str(&format!(" strings={}", diagram.string_count));
                    }
                    if diagram.fret_count != default.fret_count {
                        line.push_str(&format!(" shown_frets={}", diagram.fret_count));
                    }
                    let any = !diagram.fingers.is_empty();
                    if any {
                        let hand: Vec<&str> = (0..diagram.string_count)
                            .map(|string| {
                                let finger = diagram.finger(string);
                                finger.map_or("x", |own| own.sign(gscore_model::Hand::Left))
                            })
                            .collect();
                        line.push_str(&format!(" fingers={}", hand.join(",")));
                    }
                    if diagram.show_fingers != any {
                        line.push_str(&format!(" show_fingers={}", diagram.show_fingers));
                    }
                    if diagram.hide_grid {
                        line.push_str(" show_diagram=false");
                    }
                    if diagram.hide_name {
                        line.push_str(" show_name=false");
                    }
                    line
                }
                None => format!("{id} {}", at(p)),
            },
            Command::SetDeadNote {
                at: p,
                string,
                dead,
            } => {
                format!("{id} {} string={} dead={dead}", at(p), string.get())
            }
            Command::SetDynamic { at: p, dynamic } => {
                format!("{id} {} dynamic={}", at(p), dynamic.id())
            }
            Command::SetMeasureTempo { measure, tempo } => {
                format!("{id} measure={} tempo={tempo}", one(measure.get()))
            }
            Command::SetTimeSignature {
                measure,
                numerator,
                denominator,
            }
            | Command::SetTimeSignatureHere {
                measure,
                numerator,
                denominator,
            } => format!(
                "{id} measure={} numerator={numerator} denominator={denominator}",
                one(measure.get())
            ),
            Command::SetKeySignature {
                measure,
                key,
                minor,
            } => format!(
                "{id} measure={} key={key} minor={minor}",
                one(measure.get())
            ),
            Command::SetSection {
                measure,
                title,
                color,
            } => format!(
                "{id} measure={} title={} color={:06x}",
                one(measure.get()),
                crate::parse::encode_text(title),
                color.rgb()
            ),
            Command::ClearSection { measure } => {
                format!("{id} measure={}", one(measure.get()))
            }
            Command::SetRepeat { measure, repeat } => format!(
                "{id} measure={} start={} end={} endings={}",
                one(measure.get()),
                repeat.start,
                repeat.end_repeats.unwrap_or(0),
                repeat.endings
            ),
            Command::SetDoubleBar {
                measure,
                double_bar,
            } => format!(
                "{id} measure={} double_bar={double_bar}",
                one(measure.get())
            ),
            Command::SetFeel { measure, feel } => {
                format!("{id} measure={} feel={}", one(measure.get()), feel.id())
            }
            Command::SetDirections {
                measure,
                directions,
            } => format!(
                "{id} measure={} directions={}",
                one(measure.get()),
                directions_text(directions)
            ),
            Command::SetScoreView {
                view,
                name,
                tracks,
                hide_empty_staves,
            } => format!(
                "{id} view={} name={} tracks={} hide_empty={hide_empty_staves}",
                one(*view),
                crate::parse::encode_text(name),
                view_tracks_text(tracks)
            ),
            Command::DeleteScoreView { view } => format!("{id} view={}", one(*view)),
            Command::SetMultiVoice { on } => format!("{id} on={on}"),
            Command::SetTrackVisible { track, visible } => {
                format!("{id} track={} visible={visible}", one(track.get()))
            }
            Command::SetFermata {
                measure,
                at,
                fermata,
            } => {
                let place = if *at == gscore_model::Duration::ZERO {
                    String::new()
                } else {
                    format!(" at={}/{}", at.numerator(), at.denominator())
                };
                format!(
                    "{id} measure={}{place} fermata={}",
                    one(measure.get()),
                    fermata.map_or("none", Fermata::id)
                )
            }
            Command::SetClef {
                track,
                measure,
                last,
                clef,
            } => format!(
                "{id} track={} measure={} clef={}{}",
                one(track.get()),
                one(measure.get()),
                clef.id(),
                last.map_or_else(String::new, |last| format!(" last={}", one(last.get())))
            ),
            Command::SetPickup { pickup } => format!("{id} pickup={pickup}"),
            Command::SetFreeTime { measure, free_time } => {
                format!("{id} measure={} free_time={free_time}", one(measure.get()))
            }
            Command::SetSimileMark {
                track,
                measure,
                mark,
            } => format!(
                "{id} track={} measure={} mark={}",
                one(track.get()),
                one(measure.get()),
                mark.map_or("none", SimileMark::id)
            ),
            Command::SetPalmMutes { range, filter, on }
            | Command::SetLetRings { range, filter, on } => {
                format!(
                    "{id} {} on={on}",
                    crate::palm_mutes::range_text(*range, filter)
                )
            }
            Command::Refinger {
                range,
                filter,
                area,
            } => {
                let (low, high) = area.frets;
                let strings: Vec<String> = area
                    .strings
                    .iter()
                    .map(|string| string.get().to_string())
                    .collect();
                let strings = if strings.is_empty() {
                    String::new()
                } else {
                    format!(" to_strings={}", strings.join(","))
                };
                format!(
                    "{id} {} to_frets={low}-{high}{strings}",
                    crate::palm_mutes::range_text(*range, filter)
                )
            }
            Command::MoveToVoice {
                range,
                filter,
                from,
                to,
            } => format!(
                "{id} {} from_voice={} to_voice={}",
                crate::palm_mutes::range_text(*range, filter),
                one(from.get()),
                one(to.get())
            ),
            Command::SwapVoices { range, from, to } => format!(
                "{id} {} from_voice={} to_voice={}",
                crate::palm_mutes::range_text(*range, &NoteFilter::default()),
                one(from.get()),
                one(to.get())
            ),
            Command::ClearVoices { range, voice } => format!(
                "{id} {}{}",
                crate::palm_mutes::range_text(*range, &NoteFilter::default()),
                voice.map_or_else(String::new, |voice| format!(
                    " clear_voice={}",
                    one(voice.get())
                ))
            ),
            Command::TransposePassage { range, by, parts } => {
                let range = crate::palm_mutes::range_text(*range, &NoteFilter::default());
                let by = match by {
                    TransposeBy::Semitones(semitones) => format!("semitones={semitones}"),
                    TransposeBy::Steps(steps) => format!("steps={steps}"),
                };
                let what = match parts {
                    PassageParts::Both => "",
                    PassageParts::Notes => " what=notes",
                    PassageParts::ChordNames => " what=chords",
                };
                format!("{id} {range} {by}{what}")
            }
            Command::FixBars { range } => {
                let range = crate::palm_mutes::range_text(*range, &NoteFilter::default());
                format!("{id} {range}")
            }
            Command::MoveToString {
                range,
                filter,
                step,
            } => format!(
                "{id} {} direction={}{}",
                crate::palm_mutes::range_text(*range, filter),
                if step.higher { "higher" } else { "lower" },
                if step.keep_fret { " keep=fret" } else { "" }
            ),
            Command::SetNoteEffect {
                at: p,
                string,
                effect,
            } => {
                let (effect_id, value) = crate::effect_text::note_effect_text(effect);
                format!(
                    "{id} {} string={} effect={effect_id} value={}",
                    at(p),
                    string.get(),
                    crate::parse::encode_text(&value)
                )
            }
            Command::SetHeldBend {
                at: p,
                string,
                shape,
            } => format!(
                "{id} {} string={} value={}",
                at(p),
                string.get(),
                crate::parse::encode_text(&crate::effect_text::held_bend_text(shape.as_ref()))
            ),
            Command::SetBeatEffect { at: p, effect } => {
                let (effect_id, value) = crate::effect_text::beat_effect_text(effect);
                format!(
                    "{id} {} effect={effect_id} value={}",
                    at(p),
                    crate::parse::encode_text(&value)
                )
            }
            Command::Batch { commands } => {
                let mut line = id.to_owned();
                for command in commands {
                    line.push(' ');
                    line.push_str(&crate::parse::encode_text(&command.to_line()));
                }
                line
            }
            Command::Undo | Command::Redo => id.to_owned(),
        }
    }

    /// The beat the command works on, if it works on one beat.
    pub fn position(&self) -> Option<BeatPosition> {
        match self {
            Command::SetFret { at, .. }
            | Command::ClearNote { at, .. }
            | Command::MoveNote { at, .. }
            | Command::SetDuration { at, .. }
            | Command::InsertBeat { at, .. }
            | Command::PasteBeats { at, .. }
            | Command::PasteNote { at, .. }
            | Command::SetBeatSpacing { at, .. }
            | Command::MoveMark { at, .. }
            | Command::DeleteBeat { at } => Some(*at),
            _ => None,
        }
    }

    /// The measure a measure command works on.
    pub fn measure(&self) -> Option<MeasureIndex> {
        match self {
            Command::InsertMeasure { measure } | Command::DeleteMeasure { measure } => {
                Some(*measure)
            }
            _ => None,
        }
    }

    /// This command's metadata.
    pub fn info(&self) -> &'static CommandInfo {
        match self {
            Command::SetFret { .. } => &SET_FRET,
            Command::ClearNote { .. } => &CLEAR_NOTE,
            Command::MoveNote { .. } => &crate::info::MOVE_NOTE,
            Command::SetDuration { .. } => &SET_DURATION,
            Command::InsertBeat { .. } => &INSERT_BEAT,
            Command::PasteBeats { .. } => &crate::info::PASTE_BEATS,
            Command::PasteNote { .. } => &crate::info::PASTE_NOTE,
            Command::DeleteBeat { .. } => &DELETE_BEAT,
            Command::InsertMeasure { .. } => &INSERT_MEASURE,
            Command::DeleteMeasure { .. } => &DELETE_MEASURE,
            Command::MoveMeasures { .. } => &MOVE_MEASURES,
            Command::InsertTrack { .. } => &INSERT_TRACK,
            Command::DeleteTrack { .. } => &DELETE_TRACK,
            Command::DuplicateTrack { .. } => &DUPLICATE_TRACK,
            Command::MoveTrack { .. } => &MOVE_TRACK,
            Command::RenameTrack { .. } => &RENAME_TRACK,
            Command::SetTrackShortName { .. } => &SET_TRACK_SHORT_NAME,
            Command::SetTrackColor { .. } => &SET_TRACK_COLOR,
            Command::SetTrackSymbol { .. } => &SET_TRACK_SYMBOL,
            Command::SetTrackInstrument { .. } => &crate::info::SET_TRACK_INSTRUMENT,
            Command::SetTrackSound { .. } => &SET_TRACK_SOUND,
            Command::AddTrackSound { .. } => &ADD_TRACK_SOUND,
            Command::RenameTrackSound { .. } => &RENAME_TRACK_SOUND,
            Command::SetTrackSoundProgram { .. } => &SET_TRACK_SOUND_PROGRAM,
            Command::DeleteTrackSound { .. } => &DELETE_TRACK_SOUND,
            Command::MoveTrackSound { .. } => &MOVE_TRACK_SOUND,
            Command::SetMidiPoint { .. } => &SET_MIDI_POINT,
            Command::RemoveMidiPoint { .. } => &REMOVE_MIDI_POINT,
            Command::SetSoundSwitch { .. } => &SET_SOUND_SWITCH,
            Command::RemoveSoundSwitch { .. } => &REMOVE_SOUND_SWITCH,
            Command::SetMixPoint { .. } => &SET_MIX_POINT,
            Command::SwitchMixPoints { .. } => &SWITCH_MIX_POINTS,
            Command::SetMasterPoint { .. } => &SET_MASTER_POINT,
            Command::SwitchMasterPoints { .. } => &SWITCH_MASTER_POINTS,
            Command::RemoveMasterPoint { .. } => &REMOVE_MASTER_POINT,
            Command::SetTempoPoint { .. } => &SET_TEMPO_POINT,
            Command::RemoveTempoPoint { .. } => &REMOVE_TEMPO_POINT,
            Command::SetTempoLabel { .. } => &SET_TEMPO_LABEL,
            Command::RemoveMixPoint { .. } => &REMOVE_MIX_POINT,
            Command::SetPedal { .. } => &SET_PEDAL,
            Command::SetSongSound { .. } => &SET_SONG_SOUND,
            Command::SetSongMedia { .. } => &SET_SONG_MEDIA,
            Command::SetTrackVolume { .. } => &SET_TRACK_VOLUME,
            Command::SetTrackPan { .. } => &SET_TRACK_PAN,
            Command::SetTrackReverb { .. } => &SET_TRACK_REVERB,
            Command::SetTrackChorus { .. } => &SET_TRACK_CHORUS,
            Command::SetTrackStaves { .. } => &SET_TRACK_STAVES,
            Command::SetGrandStaff { .. } => &crate::info::SET_GRAND_STAFF,
            Command::SetMasterVolume { .. } => &SET_MASTER_VOLUME,
            Command::SetMasterPan { .. } => &SET_MASTER_PAN,
            Command::SetTrackLetRing { .. } => &crate::info::SET_TRACK_LET_RING,
            Command::SetTrackMute { .. } => &SET_TRACK_MUTE,
            Command::SetTrackSolo { .. } => &SET_TRACK_SOLO,
            Command::SetTrackProgram { .. } => &SET_TRACK_PROGRAM,
            Command::SetTrackDrums { .. } => &SET_TRACK_DRUMS,
            Command::SetTrackCapo { .. } => &SET_TRACK_CAPO,
            Command::SetTrackWrittenPitch { .. } => &SET_TRACK_WRITTEN_PITCH,
            Command::SetConcertTone { .. } => &SET_CONCERT_TONE,
            Command::SetTrackStrings { .. } => &SET_TRACK_STRINGS,
            Command::SetTrackTuning { .. } => &crate::info::SET_TRACK_TUNING,
            Command::SetTrackStringPitch { .. } => &SET_TRACK_STRING_PITCH,
            Command::SetTrackTuningName { .. } => &SET_TRACK_TUNING_NAME,
            Command::SetSongText { .. } => &SET_SONG_TEXT,
            Command::SetPageSetup { .. } => &SET_PAGE_SETUP,
            Command::SetPageLine { .. } => &SET_PAGE_LINE,
            Command::SetSystemBreak { .. } => &SET_SYSTEM_BREAK,
            Command::SetBarsPerSystem { .. } => &SET_BARS_PER_SYSTEM,
            Command::SetMeasureScale { .. } => &SET_MEASURE_SCALE,
            Command::SetBeatSpacing { .. } => &SET_BEAT_SPACING,
            Command::MoveMark { .. } => &MOVE_MARK,
            Command::SetScoreLineBreak { .. } => &SET_SCORE_LINE_BREAK,
            Command::SetLineRules { .. } => &crate::info::SET_LINE_RULES,
            Command::SetLineBase { .. } => &crate::info::SET_LINE_BASE,
            Command::SetSectionLineRules { .. } => &crate::info::SET_SECTION_LINE_RULES,
            Command::SetLineBars { .. } => &crate::info::SET_LINE_BARS,
            Command::TakeFileLines { .. } => &crate::info::TAKE_FILE_LINES,
            Command::SetTempo { .. } => &SET_TEMPO,
            Command::TransposeSong { .. } => &TRANSPOSE_SONG,
            Command::SetTransposition { .. } => &SET_TRANSPOSITION,
            Command::TransposeTrack { .. } => &TRANSPOSE_TRACK,
            Command::TransposeNotes { .. } => &TRANSPOSE_NOTES,
            Command::TransposeTunings { .. } => &TRANSPOSE_TUNINGS,
            Command::SetTransposeActive { .. } => &SET_TRANSPOSE_ACTIVE,
            Command::SetBeatRest { .. } => &SET_BEAT_REST,
            Command::PasteTie { .. } => &PASTE_TIE,
            Command::SetTie { .. } => &SET_TIE,
            Command::SetBeatTie { .. } => &SET_BEAT_TIE,
            Command::SetGraceBeat { .. } => &SET_GRACE_BEAT,
            Command::SetBeatText { .. } => &SET_BEAT_TEXT,
            Command::SetLyricLine { .. } => &SET_LYRIC_LINE,
            Command::SetChordDiagram { .. } => &SET_CHORD_DIAGRAM,
            Command::SetDeadNote { .. } => &SET_DEAD_NOTE,
            Command::SetDynamic { .. } => &SET_DYNAMIC,
            Command::SetMeasureTempo { .. } => &SET_MEASURE_TEMPO,
            Command::SetTimeSignature { .. } => &SET_TIME_SIGNATURE,
            Command::SetTimeSignatureHere { .. } => &SET_TIME_SIGNATURE_HERE,
            Command::SetKeySignature { .. } => &SET_KEY_SIGNATURE,
            Command::SetSection { .. } => &SET_SECTION,
            Command::ClearSection { .. } => &CLEAR_SECTION,
            Command::SetRepeat { .. } => &SET_REPEAT,
            Command::SetDoubleBar { .. } => &SET_DOUBLE_BAR,
            Command::SetFeel { .. } => &SET_FEEL,
            Command::SetDirections { .. } => &SET_DIRECTIONS,
            Command::SetScoreView { .. } => &SET_SCORE_VIEW,
            Command::DeleteScoreView { .. } => &DELETE_SCORE_VIEW,
            Command::SetTrackVisible { .. } => &SET_TRACK_VISIBLE,
            Command::SetMultiVoice { .. } => &crate::info::SET_MULTI_VOICE,
            Command::SetFermata { .. } => &SET_FERMATA,
            Command::SetClef { .. } => &SET_CLEF,
            Command::SetPickup { .. } => &SET_PICKUP,
            Command::SetFreeTime { .. } => &SET_FREE_TIME,
            Command::SetSimileMark { .. } => &SET_SIMILE_MARK,
            Command::SetNoteEffect { .. } => &SET_NOTE_EFFECT,
            Command::SetHeldBend { .. } => &crate::info::SET_HELD_BEND,
            Command::SetPalmMutes { .. } => &SET_PALM_MUTES,
            Command::SetLetRings { .. } => &SET_LET_RINGS,
            Command::MoveToString { .. } => &crate::info::MOVE_TO_STRING,
            Command::Refinger { .. } => &crate::info::REFINGER,
            Command::TransposePassage { .. } => &crate::info::TRANSPOSE_PASSAGE,
            Command::FixBars { .. } => &crate::info::FIX_BARS,
            Command::MoveToVoice { .. } => &crate::info::MOVE_TO_VOICE,
            Command::SwapVoices { .. } => &crate::info::SWAP_VOICES,
            Command::ClearVoices { .. } => &crate::info::CLEAR_VOICES,
            Command::SetBeatEffect { .. } => &SET_BEAT_EFFECT,
            Command::Batch { .. } => &BATCH,
            Command::Undo => &UNDO,
            Command::Redo => &REDO,
        }
    }

    /// The command id (the canonical one, not an alias).
    pub fn id(&self) -> &'static str {
        self.info().id
    }

    /// The short, imperative label.
    pub fn label(&self) -> &'static str {
        self.info().label
    }

    /// The command's arguments as one human-readable line, for example
    /// `track 1, measure 2, beat 3, string 4, fret 5`. Empty for undo/redo; a batch lists
    /// how many changes it holds.
    pub fn details(&self) -> String {
        if let Command::PasteBeats { at, music } = self {
            return format!("{at}, {} beat(s)", music.beats.len());
        }
        if let Command::PasteNote { at, string, .. } = self {
            return format!("{at}, {string}");
        }
        if let Command::Batch { commands } = self {
            let labels: Vec<&str> = commands.iter().map(Command::label).collect();
            return format!("{} change(s): {}", commands.len(), labels.join(", "));
        }
        if self.is_history() {
            return String::new();
        }
        if let Command::SetTrackSound { track, state } = self {
            let track = track.get().saturating_add(1);
            return match state {
                Some(state) => format!("track {track}, sound state ({} bytes)", state.len()),
                None => format!("track {track}, sound state cleared"),
            };
        }
        if let Command::SetSongSound { state } = self {
            return match state {
                Some(state) => format!("song sound state ({} bytes)", state.len()),
                None => "song sound state cleared".to_owned(),
            };
        }
        if let Command::SetSongMedia { state } = self {
            return match state {
                Some(state) => format!("media state ({} bytes)", state.len()),
                None => "linked media cleared".to_owned(),
            };
        }
        let line = self.to_line();
        let Some((_, rest)) = line.split_once(' ') else {
            return String::new();
        };
        rest.split(' ')
            .filter(|token| !token.is_empty())
            .map(|token| match token.split_once('=') {
                Some((key, value)) => {
                    let value =
                        crate::parse::decode_text(value).unwrap_or_else(|| value.to_owned());
                    format!("{key} {value}")
                }
                None => token.to_owned(),
            })
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// True for `undo` and `redo`, which the editor handles instead of the model.
    pub fn is_history(&self) -> bool {
        matches!(self, Command::Undo | Command::Redo)
    }

    /// True for commands that add, remove, duplicate or move tracks, so every track index
    /// (and every per-track cache keyed by one) may change.
    pub fn changes_tracks(&self) -> bool {
        match self {
            Command::InsertTrack { .. }
            | Command::DeleteTrack { .. }
            | Command::DuplicateTrack { .. }
            | Command::MoveTrack { .. } => true,
            Command::Batch { commands } => commands.iter().any(Command::changes_tracks),
            _ => false,
        }
    }

    /// True for commands that may change how every measure is laid out (time and key
    /// signatures, section markers). The app then drops the layout cache.
    pub fn changes_layout(&self) -> bool {
        match self {
            Command::SetTrackStaves { .. }
            | Command::SetGrandStaff { .. }
            | Command::SetTimeSignature { .. }
            | Command::SetTimeSignatureHere { .. }
            | Command::SetKeySignature { .. }
            | Command::SetSection { .. }
            | Command::ClearSection { .. }
            | Command::SetRepeat { .. }
            | Command::SetDoubleBar { .. }
            | Command::SetFeel { .. }
            | Command::SetFermata { .. }
            | Command::SetDirections { .. }
            | Command::SetClef { .. }
            | Command::SetPickup { .. }
            | Command::SetFreeTime { .. }
            | Command::SetSimileMark { .. }
            | Command::SetLyricLine { .. }
            | Command::SetChordDiagram { .. }
            | Command::TransposeTunings { .. }
            | Command::MoveMeasures { .. } => true,
            Command::TransposePassage { parts, .. } => *parts != PassageParts::Notes,
            Command::Batch { commands } => commands.iter().any(Command::changes_layout),
            _ => false,
        }
    }

    /// True for commands that change the song somewhere else than at the cursor: its texts,
    /// a track's name, sound, mix or tuning, the page's setup, the score views. The view
    /// does not go back to the cursor for them.
    pub fn is_away_from_cursor(&self) -> bool {
        match self {
            Command::RenameTrack { .. }
            | Command::SetTrackShortName { .. }
            | Command::SetTrackColor { .. }
            | Command::SetTrackSymbol { .. }
            | Command::SetTrackInstrument { .. }
            | Command::SetTrackSound { .. }
            | Command::AddTrackSound { .. }
            | Command::RenameTrackSound { .. }
            | Command::SetTrackSoundProgram { .. }
            | Command::DeleteTrackSound { .. }
            | Command::MoveTrackSound { .. }
            | Command::SetSoundSwitch { .. }
            | Command::RemoveSoundSwitch { .. }
            | Command::SetMidiPoint { .. }
            | Command::RemoveMidiPoint { .. }
            | Command::SetMixPoint { .. }
            | Command::SwitchMixPoints { .. }
            | Command::SetMasterPoint { .. }
            | Command::SwitchMasterPoints { .. }
            | Command::RemoveMasterPoint { .. }
            | Command::SetTempoPoint { .. }
            | Command::RemoveTempoPoint { .. }
            | Command::SetTempoLabel { .. }
            | Command::RemoveMixPoint { .. }
            | Command::SetSongSound { .. }
            | Command::SetSongMedia { .. }
            | Command::SetTrackVolume { .. }
            | Command::SetTrackStaves { .. }
            | Command::SetGrandStaff { .. }
            | Command::SetMasterVolume { .. }
            | Command::SetMasterPan { .. }
            | Command::SetTrackPan { .. }
            | Command::SetTrackReverb { .. }
            | Command::SetTrackChorus { .. }
            | Command::SetTrackLetRing { .. }
            | Command::SetTrackMute { .. }
            | Command::SetTrackSolo { .. }
            | Command::SetTrackProgram { .. }
            | Command::SetTrackDrums { .. }
            | Command::SetTrackCapo { .. }
            | Command::SetTrackWrittenPitch { .. }
            | Command::SetConcertTone { .. }
            | Command::SetTrackStrings { .. }
            | Command::SetTrackTuning { .. }
            | Command::SetTrackStringPitch { .. }
            | Command::SetTrackTuningName { .. }
            | Command::SetPageSetup { .. }
            | Command::SetPageLine { .. }
            | Command::SetBarsPerSystem { .. }
            | Command::SetSongText { .. }
            | Command::SetTempo { .. }
            | Command::TransposeSong { .. }
            | Command::SetTransposition { .. }
            | Command::TransposeTrack { .. }
            | Command::TransposeTunings { .. }
            | Command::SetTransposeActive { .. }
            | Command::SetLyricLine { .. }
            | Command::SetScoreView { .. }
            | Command::DeleteScoreView { .. }
            | Command::SetTrackVisible { .. }
            | Command::SetMultiVoice { .. }
            | Command::SetMeasureScale { .. }
            | Command::SetBeatSpacing { .. }
            | Command::MoveMark { .. }
            | Command::InsertTrack { .. }
            | Command::DeleteTrack { .. }
            | Command::DuplicateTrack { .. }
            | Command::MoveTrack { .. } => true,
            Command::Batch { commands } => {
                !commands.is_empty() && commands.iter().all(Command::is_away_from_cursor)
            }
            _ => false,
        }
    }

    /// Whether undoing or redoing the command leaves the cursor where it is: it was made
    /// somewhere else, and every track is still the same one.
    pub(crate) fn keeps_cursor(&self) -> bool {
        self.is_away_from_cursor() && !self.changes_tracks()
    }

    /// The beats a design mode edit (a bar's width, a moved beat or mark) was made at, for the
    /// view to show; empty for any other command. `shown` is the staff to name for a width of
    /// the whole song.
    pub fn design_places(&self, shown: (TrackIndex, StaffIndex)) -> Vec<BeatPosition> {
        match self {
            Command::SetBeatSpacing { at, .. } | Command::MoveMark { at, .. } => vec![*at],
            Command::SetMeasureScale {
                track,
                staff,
                measure,
                ..
            } => {
                let (track, staff) = track.map_or(shown, |track| (track, *staff));
                vec![BeatPosition {
                    track,
                    staff,
                    measure: *measure,
                    voice: VoiceIndex::new(0),
                    beat: BeatIndex::new(0),
                }]
            }
            Command::Batch { commands } => commands
                .iter()
                .flat_map(|command| command.design_places(shown))
                .collect(),
            _ => Vec::new(),
        }
    }

    /// True for the master volume and pan, which change how every track sounds. Playback
    /// sends every track's new sound at once, like [`Command::changes_sound`] for one.
    pub fn changes_master(&self) -> bool {
        match self {
            Command::SetMasterVolume { .. }
            | Command::SetMasterPan { .. }
            | Command::SetMasterPoint { .. }
            | Command::SwitchMasterPoints { .. }
            | Command::RemoveMasterPoint { .. } => true,
            Command::Batch { commands } => {
                !commands.is_empty() && commands.iter().all(Command::changes_master)
            }
            _ => false,
        }
    }

    /// True for commands that change a track's sound (volume, pan, reverb, chorus,
    /// program). Playback sends these to the player at once, without rebuilding the
    /// sequence.
    pub fn changes_sound(&self) -> bool {
        matches!(
            self,
            Command::SetTrackVolume { .. }
                | Command::SetTrackPan { .. }
                | Command::SetTrackReverb { .. }
                | Command::SetTrackChorus { .. }
                | Command::SetTrackProgram { .. }
        )
    }

    /// True for mute and solo: they change only which tracks are heard. Playback leaves the
    /// others' sounding notes alone.
    pub fn changes_heard_tracks(&self) -> bool {
        match self {
            Command::SetTrackMute { .. } | Command::SetTrackSolo { .. } => true,
            Command::Batch { commands } => {
                !commands.is_empty() && commands.iter().all(Command::changes_heard_tracks)
            }
            _ => false,
        }
    }

    /// True for commands that change which notes play, how they are mapped to a channel or
    /// what pitch they sound (mute, solo, drum kit, capo, string count, tuning). Playback
    /// must rebuild the sequence for these, and can do it without stopping.
    pub fn rebuilds_playback(&self) -> bool {
        match self {
            Command::SetTrackLetRing { .. }
            | Command::SetTrackMute { .. }
            | Command::SetTrackSolo { .. }
            | Command::SetTrackDrums { .. }
            | Command::SetTrackInstrument { .. }
            | Command::SetTrackCapo { .. }
            | Command::SetTrackStrings { .. }
            | Command::SetTrackTuning { .. }
            | Command::SetTrackStringPitch { .. }
            | Command::SetTempo { .. }
            | Command::TransposeSong { .. }
            | Command::SetTransposition { .. }
            | Command::TransposeTrack { .. }
            | Command::TransposeNotes { .. }
            | Command::TransposeTunings { .. }
            | Command::SetTransposeActive { .. }
            | Command::SetMeasureTempo { .. }
            | Command::SetTempoPoint { .. }
            | Command::RemoveTempoPoint { .. }
            | Command::SetTimeSignature { .. }
            | Command::SetTimeSignatureHere { .. }
            | Command::SetNoteEffect { .. }
            | Command::PasteBeats { .. }
            | Command::SetHeldBend { .. }
            | Command::SetPedal { .. }
            | Command::SetPalmMutes { .. }
            | Command::SetLetRings { .. }
            | Command::MoveToString { .. }
            | Command::MoveNote { .. }
            | Command::Refinger { .. }
            | Command::TransposePassage { .. }
            | Command::FixBars { .. }
            | Command::MoveToVoice { .. }
            | Command::SwapVoices { .. }
            | Command::ClearVoices { .. }
            | Command::SetBeatEffect { .. }
            | Command::SetDeadNote { .. }
            | Command::SetBeatTie { .. }
            | Command::SetGraceBeat { .. }
            | Command::SetDynamic { .. }
            | Command::SetRepeat { .. }
            | Command::SetFeel { .. }
            | Command::SetFermata { .. }
            | Command::SetDirections { .. }
            | Command::SetPickup { .. }
            | Command::SetFreeTime { .. }
            | Command::AddTrackSound { .. }
            | Command::DeleteTrackSound { .. }
            | Command::MoveTrackSound { .. }
            | Command::SetSoundSwitch { .. }
            | Command::RemoveSoundSwitch { .. }
            | Command::SetMidiPoint { .. }
            | Command::RemoveMidiPoint { .. }
            // A bar with a repeat sign plays the bar before it.
            | Command::SetSimileMark { .. } => true,
            Command::Batch { commands } => commands.iter().any(Command::rebuilds_playback),
            _ => false,
        }
    }

    /// True for commands that change only how the song or a track is named or shown:
    /// playback goes on.
    pub fn changes_display_only(&self) -> bool {
        match self {
            Command::SetScoreView { .. }
            | Command::DeleteScoreView { .. }
            | Command::SetTrackVisible { .. }
            | Command::SetMultiVoice { .. }
            | Command::RenameTrack { .. }
            | Command::RenameTrackSound { .. }
            | Command::SetTrackShortName { .. }
            | Command::SetTrackColor { .. }
            | Command::SetTrackSymbol { .. }
            | Command::SetTrackWrittenPitch { .. }
            | Command::SetConcertTone { .. }
            | Command::SetSongText { .. }
            | Command::SetPageSetup { .. }
            | Command::SetPageLine { .. }
            | Command::SetSystemBreak { .. }
            | Command::SetBarsPerSystem { .. }
            | Command::SetMeasureScale { .. }
            | Command::SetBeatSpacing { .. }
            | Command::MoveMark { .. }
            | Command::SetScoreLineBreak { .. }
            | Command::SetLineRules { .. }
            | Command::SetLineBase { .. }
            | Command::SetSectionLineRules { .. }
            | Command::SetLineBars { .. }
            | Command::TakeFileLines { .. }
            | Command::SetTrackStaves { .. }
            | Command::SetSection { .. }
            | Command::ClearSection { .. }
            | Command::SetDoubleBar { .. }
            | Command::SetTempoLabel { .. }
            | Command::SetKeySignature { .. }
            | Command::SetClef { .. } => true,
            Command::Batch { commands } => commands.iter().all(Command::changes_display_only),
            _ => false,
        }
    }

    /// Where the track at `track` is once this command has run, or once it was `undone`;
    /// `None` when it is gone.
    pub fn track_after(&self, track: usize, undone: bool) -> Option<usize> {
        let added = |at: usize| {
            Some(if track >= at {
                track.saturating_add(1)
            } else {
                track
            })
        };
        let removed = |at: usize| match track.cmp(&at) {
            std::cmp::Ordering::Less => Some(track),
            std::cmp::Ordering::Equal => None,
            std::cmp::Ordering::Greater => Some(track.saturating_sub(1)),
        };
        match self {
            Command::InsertTrack { at } if undone => removed(at.get()),
            Command::InsertTrack { at } => added(at.get()),
            Command::DuplicateTrack { track } if undone => removed(track.get().saturating_add(1)),
            Command::DuplicateTrack { track } => added(track.get().saturating_add(1)),
            Command::DeleteTrack { track } if undone => added(track.get()),
            Command::DeleteTrack { track } => removed(track.get()),
            Command::MoveTrack { from, to } => {
                let (from, to) = if undone { (to, from) } else { (from, to) };
                let Some(rest) = removed(from.get()) else {
                    return Some(to.get());
                };
                Some(if rest >= to.get() {
                    rest.saturating_add(1)
                } else {
                    rest
                })
            }
            Command::Batch { commands } => {
                let step = |at: usize, command: &Command| command.track_after(at, undone);
                if undone {
                    commands.iter().rev().try_fold(track, step)
                } else {
                    commands.iter().try_fold(track, step)
                }
            }
            _ => Some(track),
        }
    }

    /// The track a sound command changes.
    pub fn mix_track(&self) -> Option<TrackIndex> {
        match self {
            Command::SetTrackVolume { track, .. }
            | Command::SetTrackPan { track, .. }
            | Command::SetTrackReverb { track, .. }
            | Command::SetTrackChorus { track, .. }
            | Command::SetTrackProgram { track, .. }
            | Command::SetTrackSoundProgram { track, .. }
            | Command::SetMixPoint { track, .. }
            | Command::SwitchMixPoints { track, .. }
            | Command::RemoveMixPoint { track, .. } => Some(*track),
            // Only a batch of nothing but sound changes on one track can be sent live.
            Command::Batch { commands } => {
                let mut track = None;
                for command in commands {
                    let candidate = command.mix_track()?;
                    if track.is_some_and(|track| track != candidate) {
                        return None;
                    }
                    track = Some(candidate);
                }
                track
            }
            _ => None,
        }
    }

    /// Whether `self` continues `previous` in the undo history: consecutive volume, pan or
    /// color changes on the same track (one slider or color-picker drag) become a single
    /// undo step.
    pub fn continues(&self, previous: &Command) -> bool {
        match (previous, self) {
            (
                Command::SetTrackVolume { track: first, .. },
                Command::SetTrackVolume { track: second, .. },
            )
            | (
                Command::SetTrackPan { track: first, .. },
                Command::SetTrackPan { track: second, .. },
            )
            | (
                Command::SetTrackReverb { track: first, .. },
                Command::SetTrackReverb { track: second, .. },
            )
            | (
                Command::SetTrackChorus { track: first, .. },
                Command::SetTrackChorus { track: second, .. },
            )
            | (
                Command::SetTrackColor { track: first, .. },
                Command::SetTrackColor { track: second, .. },
            ) => first == second,
            // A handle dragged in Guitar Pro's design mode sends many values of the same
            // column or bar; they are one undo step.
            (
                Command::SetBeatSpacing { at: first, .. },
                Command::SetBeatSpacing { at: second, .. },
            ) => first == second,
            (
                Command::MoveMark {
                    at: first,
                    mark: first_mark,
                    ..
                },
                Command::MoveMark {
                    at: second,
                    mark: second_mark,
                    ..
                },
            ) => first == second && first_mark == second_mark,
            (
                Command::SetMeasureScale {
                    track: first_track,
                    staff: first_staff,
                    measure: first_measure,
                    ..
                },
                Command::SetMeasureScale {
                    track: second_track,
                    staff: second_staff,
                    measure: second_measure,
                    ..
                },
            ) => {
                first_track == second_track
                    && first_staff == second_staff
                    && first_measure == second_measure
            }
            // A track's sound state changes continuously while a knob or slider is dragged.
            (
                Command::SetTrackSound { track: first, .. },
                Command::SetTrackSound { track: second, .. },
            ) => first == second,
            // So does the song's own (a bus's level or a knob in its window).
            (Command::SetSongSound { .. }, Command::SetSongSound { .. }) => true,
            // A sync marker drag is one undo step.
            (Command::SetSongMedia { .. }, Command::SetSongMedia { .. }) => true,
            (Command::SetMasterVolume { .. }, Command::SetMasterVolume { .. })
            | (Command::SetMasterPan { .. }, Command::SetMasterPan { .. }) => true,
            // Typing in one song field (the Song panel) is one step. Only the same field:
            // a merged step keeps the first command's undo data, which restores only the
            // field that command changed (the settings window sends a batch instead).
            (
                Command::SetSongText { field: first, .. },
                Command::SetSongText { field: second, .. },
            ) => first == second,
            // So is typing in one line of the page's header or footer.
            (
                Command::SetPageLine { kind: first, .. },
                Command::SetPageLine { kind: second, .. },
            ) => first == second,
            // Typing in the lyrics dialog (shown in the score as it is typed) is one step
            // per line.
            (
                Command::SetLyricLine {
                    track: first_track,
                    line: first,
                    ..
                },
                Command::SetLyricLine {
                    track: second_track,
                    line: second,
                    ..
                },
            ) => first == second && first_track == second_track,
            _ => false,
        }
    }

    /// Whether the command can run on `song` right now. A command that is not enabled fails
    /// when applied; this is the cheap check for menus and key bindings.
    pub fn enabled(&self, song: &Song) -> bool {
        match self {
            Command::SetFret { at, string, .. } => note_target(song, *at, *string).is_some(),
            Command::PasteNote { at, string, music } => {
                music.beats.len() == 1 && note_target(song, *at, *string).is_some()
            }
            // Whether the pitch has a place on the strings only the move itself knows.
            Command::MoveNote { .. } => self.apply(&mut song.clone()).is_ok(),
            Command::ClearNote { at, string } => note_target(song, *at, *string)
                .is_some_and(|beat| beat.notes().any(|note| note.string().ok() == Some(*string))),
            Command::SetDuration { at, .. } => song
                .beat(*at)
                .is_some_and(|beat| beat.kind() != BeatKind::Empty && !beat.is_grace()),
            Command::PasteBeats { at, music } => {
                let Some(staff) = song.staff(at.track, at.staff) else {
                    return false;
                };
                let Some(measure) = song.measure_at(*at) else {
                    return false;
                };
                music
                    .beats
                    .iter()
                    .all(|beat| beat.validate(staff.string_count()).is_ok())
                    && measure.voice(at.voice).map_or_else(
                        || at.voice.get() < 4 && at.beat.get() == 0,
                        |voice| at.beat.get() <= voice.beats().len(),
                    )
            }
            Command::InsertBeat { at, .. } => {
                // `apply` creates voice 1 of a measure that has no voices (GP7 empty
                // bars import that way), so the first beat of such a measure is editable.
                let Some(measure) = song.measure_at(*at) else {
                    return false;
                };
                let voices = measure.voices().len();
                if voices == 0 {
                    at.voice.get() == 0 && at.beat.get() == 0
                } else if let Some(voice) = measure.voice(at.voice) {
                    at.beat.get() <= voice.beats().len()
                } else {
                    // The next voice (2) may be created at its first beat.
                    at.voice.get() == voices && voices < 2 && at.beat.get() == 0
                }
            }
            Command::DeleteBeat { at } => song.beat(*at).is_some(),
            Command::InsertMeasure { measure } => {
                song.track_count() > 0 && measure.get() <= song.measure_count()
            }
            Command::DeleteMeasure { measure } => {
                song.track_count() > 0
                    && song.measure_count() > 1
                    && measure.get() < song.measure_count()
            }
            Command::MoveMeasures { from, count, to } => {
                let fits = |start: &MeasureIndex| {
                    start
                        .get()
                        .checked_add(*count)
                        .is_some_and(|end| end <= song.measure_count())
                };
                song.track_count() > 0 && *count > 0 && from != to && fits(from) && fits(to)
            }
            Command::InsertTrack { at } => {
                song.track_count() < gscore_model::MAX_TRACKS && at.get() <= song.track_count()
            }
            Command::DeleteTrack { track } => {
                song.track_count() > 1 && track.get() < song.track_count()
            }
            Command::DuplicateTrack { track } => {
                song.track_count() < gscore_model::MAX_TRACKS && track.get() < song.track_count()
            }
            Command::MoveTrack { from, to } => {
                from.get() < song.track_count() && to.get() < song.track_count() && from != to
            }
            Command::SetTrackShortName { track, short_name } => {
                track.get() < song.track_count()
                    && short_name.chars().count() <= gscore_model::MAX_SHORT_NAME_CHARS
            }
            Command::RenameTrack { track, name } => {
                track.get() < song.track_count()
                    && name.chars().count() <= gscore_model::MAX_TRACK_NAME_CHARS
            }
            Command::SetTrackColor { track, .. }
            | Command::SetTrackSymbol { track, .. }
            | Command::SetTrackInstrument { track, .. }
            | Command::SetTrackSound { track, .. }
            | Command::SetTrackVolume { track, .. }
            | Command::SetTrackPan { track, .. }
            | Command::SetTrackReverb { track, .. }
            | Command::SetTrackChorus { track, .. }
            | Command::SetTrackStaves { track, .. }
            | Command::SetGrandStaff { track, .. }
            | Command::SetTrackTuning { track, .. }
            | Command::SetTrackLetRing { track, on: false }
            | Command::SetTrackMute { track, .. }
            | Command::SetTrackSolo { track, .. }
            | Command::SetTrackDrums { track, .. } => track.get() < song.track_count(),
            Command::SetMasterVolume { volume: value } | Command::SetMasterPan { pan: value } => {
                *value <= 127
            }
            Command::SetTrackLetRing { track, on: true } => song
                .track(*track)
                .is_some_and(|track| !track.is_percussion()),
            Command::SetTrackProgram { track, program } => {
                *program <= 127 && track.get() < song.track_count()
            }
            Command::AddTrackSound { track, name, .. } => {
                track.get() < song.track_count()
                    && !name.trim().is_empty()
                    && name.chars().count() <= gscore_model::MAX_TRACK_NAME_CHARS
            }
            Command::RenameTrackSound { track, sound, name } => {
                track.get() < song.track_count()
                    && *sound >= 1
                    && *sound <= song.sound_count(*track)
                    && !name.trim().is_empty()
                    && name.chars().count() <= gscore_model::MAX_TRACK_NAME_CHARS
            }
            Command::SetTrackSoundProgram {
                track,
                sound,
                program,
            } => {
                *program <= 127
                    && track.get() < song.track_count()
                    && *sound >= 1
                    && *sound <= song.sound_count(*track)
            }
            Command::DeleteTrackSound { track, sound } => {
                track.get() < song.track_count()
                    && *sound >= 1
                    && *sound <= song.sound_count(*track)
                    && song.sound_count(*track) > 1
            }
            Command::MoveTrackSound { track, sound, to } => {
                track.get() < song.track_count()
                    && (1..=song.sound_count(*track)).contains(sound)
                    && (1..=song.sound_count(*track)).contains(to)
            }
            Command::SetSoundSwitch {
                track,
                measure,
                position,
                sound,
                ..
            } => {
                track.get() < song.track_count()
                    && measure.get() < song.measure_count()
                    && *position <= 1000
                    && *sound >= 1
                    && *sound <= song.sound_count(*track)
            }
            Command::SetMidiPoint {
                track,
                measure,
                position,
                messages,
            } => {
                track.get() < song.track_count()
                    && measure.get() < song.measure_count()
                    && *position <= 1000
                    && messages.len() <= gscore_model::MidiMessage::MOST
            }
            Command::RemoveMidiPoint {
                track,
                measure,
                position,
            } => {
                track.get() < song.track_count()
                    && measure.get() < song.measure_count()
                    && *position <= 1000
            }
            Command::RemoveSoundSwitch {
                track,
                measure,
                position,
            } => {
                track.get() < song.track_count()
                    && measure.get() < song.measure_count()
                    && *position <= 1000
            }
            Command::SetMixPoint {
                track,
                measure,
                position,
                value,
                ..
            } => {
                track.get() < song.track_count()
                    && measure.get() < song.measure_count()
                    && *position <= 1000
                    && *value <= 127
            }
            Command::SwitchMixPoints { track, .. } => track.get() < song.track_count(),
            Command::SwitchMasterPoints { .. } | Command::SetMultiVoice { .. } => true,
            Command::SetPedal {
                track,
                position,
                to,
                to_position,
                ..
            } => {
                let span = self.pedal_span();
                track.get() < song.track_count()
                    && to.get() < song.measure_count()
                    && *position <= 1000
                    && *to_position <= 1000
                    && span.is_some_and(|span| span.start.is_before(span.end))
            }
            Command::SetMasterPoint {
                measure,
                position,
                value,
                ..
            } => measure.get() < song.measure_count() && *position <= 1000 && *value <= 127,
            Command::SetTempoPoint {
                measure,
                position,
                tempo,
                ..
            } => {
                measure.get() < song.measure_count()
                    && *position <= 1000
                    && (1..=MAX_TEMPO).contains(tempo)
            }
            Command::RemoveMasterPoint {
                measure, position, ..
            }
            | Command::RemoveTempoPoint { measure, position } => {
                measure.get() < song.measure_count() && *position <= 1000
            }
            Command::SetTempoLabel {
                measure, position, ..
            } => *position <= 1000 && song.has_tempo_at(*measure, f32::from(*position) / 1000.0),
            Command::RemoveMixPoint {
                track,
                measure,
                position,
                ..
            } => {
                track.get() < song.track_count()
                    && measure.get() < song.measure_count()
                    && *position <= 1000
            }
            Command::SetTrackCapo { track, capo } => {
                *capo <= 127 && track.get() < song.track_count()
            }
            Command::SetTrackWrittenPitch {
                track,
                semitones,
                octave,
            } => song
                .check_notation_transposition(*track, *semitones, *octave)
                .is_ok(),
            Command::SetConcertTone { .. } => true,
            Command::SetTrackStrings { track, strings } => {
                song.check_track_strings(*track, *strings).is_ok()
            }
            Command::SetTrackStringPitch { track, string, .. } => song
                .track(*track)
                .is_some_and(|view| usize::from(string.get()) <= view.string_count()),
            Command::SetTrackTuningName { track, .. } => {
                song.track(*track).is_some_and(|view| !view.is_percussion())
            }
            Command::SetPickup { .. } => song.measure_count() > 0,
            Command::SetSongText { field, text } => field.check(text).is_ok(),
            Command::SetSongSound { .. } | Command::SetSongMedia { .. } => true,
            Command::SetPageSetup { setup } => setup.check().is_ok(),
            Command::SetPageLine { kind, line } => Song::check_page_line(*kind, line).is_ok(),
            Command::SetSystemBreak {
                track,
                measure,
                kind,
            } => {
                track.get() < song.track_count()
                    && measure.get() < song.measure_count()
                    && (measure.get() > 0 || *kind == SystemBreak::None)
            }
            Command::SetScoreLineBreak { measure, on } => {
                measure.get() < song.measure_count() && (measure.get() > 0 || !*on)
            }
            Command::SetLineRules { scope, rules } => {
                (*scope == LineScope::Song || song.line_views().any(|own| own == *scope))
                    && rules.is_none_or(|rules| line_rules_fit(&rules))
            }
            Command::SetLineBase { scope, base } => {
                let views = song.score_views().len();
                let there = song.line_views().any(|own| own == *scope);
                there
                    && match base {
                        LineBase::Auto | LineBase::Song => true,
                        LineBase::View(view) => {
                            let on = LineScope::View(*view);
                            *view < views && on != *scope && !song.line_bases(on).contains(scope)
                        }
                    }
            }
            Command::SetSectionLineRules {
                scope,
                measure,
                rules,
            } => song.section_line_rules(*scope, *measure).is_some() && line_rules_fit(rules),
            Command::SetLineBars {
                scope,
                measure,
                bars,
                ..
            } => {
                (*scope == LineScope::Song || song.line_views().any(|own| own == *scope))
                    && (measure.get() == 0 || song.section(*measure).is_some())
                    && bars.is_none_or(|bars| (1..=MAX_BARS_PER_SYSTEM).contains(&bars))
            }
            Command::TakeFileLines { scope } => song.file_lines(*scope).is_some(),
            Command::SetBarsPerSystem { track, bars } => {
                track.get() < song.track_count()
                    && bars.is_none_or(|bars| (1..=MAX_BARS_PER_SYSTEM).contains(&bars))
            }
            Command::SetMeasureScale {
                track,
                staff,
                measure,
                percent,
            } => {
                let inside = percent.is_none_or(|percent| (25..=400).contains(&percent));
                inside
                    && match track {
                        None => measure.get() < song.measure_count(),
                        Some(track) => song
                            .staff(*track, *staff)
                            .and_then(|view| view.measure(*measure))
                            .is_some(),
                    }
            }
            Command::SetBeatSpacing { at, offset } => {
                song.beat(*at).is_some()
                    && offset.is_none_or(|offset| (-400..=400).contains(&offset))
            }
            Command::MoveMark { at, mark, place } => {
                song.beat(*at).is_some()
                    && (!matches!(place, MarkMove::To(_)) || song.has_mark(*at, *mark))
            }
            Command::SetTempo { tempo } => (1..=MAX_TEMPO).contains(tempo),
            Command::TransposeSong { semitones } => {
                song.can_transpose(*semitones)
                    && (-gscore_model::MAX_TRANSPOSE..=gscore_model::MAX_TRANSPOSE)
                        .contains(semitones)
                    && *semitones != 0
            }
            Command::SetTransposition { semitones } => {
                song.can_transpose_to(*semitones)
                    && (-gscore_model::MAX_TRANSPOSE..=gscore_model::MAX_TRANSPOSE)
                        .contains(semitones)
            }
            Command::TransposeTrack { track, semitones } => {
                song.can_transpose_track(*track, *semitones)
            }
            Command::TransposeNotes { track, semitones } => {
                song.can_transpose_notes(*track, *semitones)
            }
            Command::TransposeTunings { track, semitones } => {
                song.can_transpose_tunings(*track, *semitones)
            }
            Command::SetTransposeActive { active } => *active != song.transpose_active(),
            Command::SetBeatRest { at } => song.beat(*at).is_some(),
            Command::SetDynamic { at, .. } => song
                .beat(*at)
                .is_some_and(|beat| beat.notes().next().is_some()),
            Command::PasteTie { at, string }
            | Command::SetTie { at, string, .. }
            | Command::SetDeadNote { at, string, .. } => song
                .beat(*at)
                .is_some_and(|beat| beat.notes().any(|note| note.string().ok() == Some(*string))),
            Command::SetBeatTie { at, .. } => song.beat_tie_state(*at).is_some(),
            Command::SetGraceBeat { at, .. } => song
                .beat(*at)
                .is_some_and(|beat| beat.kind() != BeatKind::Empty),
            Command::SetBeatText { at, text } => {
                song.beat(*at).is_some()
                    && text.chars().count() <= gscore_model::MAX_BEAT_TEXT_CHARS
            }
            Command::SetLyricLine {
                track,
                line,
                start,
                text,
            } => {
                track.is_none_or(|track| track.get() < song.track_count())
                    && *line < gscore_model::LYRIC_LINES
                    && text.chars().count() <= gscore_model::MAX_LYRIC_LINE_CHARS
                    && (text.is_empty() || start.get() < song.measure_count())
            }
            Command::SetChordDiagram { at, diagram } => {
                song.beat(*at).is_some() && diagram.as_ref().is_none_or(|d| d.validate().is_ok())
            }
            Command::SetMeasureTempo { measure, tempo } => {
                measure.get() < song.measure_count() && (1..=MAX_TEMPO).contains(tempo)
            }
            Command::SetTimeSignature {
                measure,
                numerator,
                denominator,
            }
            | Command::SetTimeSignatureHere {
                measure,
                numerator,
                denominator,
            } => {
                measure.get() < song.measure_count()
                    && TimeSignature::new(*numerator, *denominator).is_ok()
            }
            Command::SetKeySignature { measure, key, .. } => {
                measure.get() < song.measure_count() && (-7..=7).contains(key)
            }
            Command::SetSection { measure, title, .. } => {
                measure.get() < song.measure_count()
                    && title.chars().count() <= MAX_SECTION_TITLE_CHARS
            }
            Command::ClearSection { measure } => measure.get() < song.measure_count(),
            Command::SetRepeat { measure, repeat } => {
                measure.get() < song.measure_count()
                    && repeat
                        .end_repeats
                        .is_none_or(|repeats| (1..=127).contains(&repeats))
            }
            Command::SetDoubleBar { measure, .. } => measure.get() < song.measure_count(),
            Command::SetFeel { measure, .. }
            | Command::SetFermata { measure, .. }
            | Command::SetFreeTime { measure, .. } => measure.get() < song.measure_count(),
            Command::SetScoreView {
                view, name, tracks, ..
            } => {
                *view <= song.score_views().len()
                    && *view < gscore_model::MAX_SCORE_VIEWS
                    && !name.trim().is_empty()
                    && name.trim().chars().count() <= gscore_model::MAX_VIEW_NAME_CHARS
                    && !tracks.is_empty()
                    && tracks.iter().enumerate().all(|(index, entry)| {
                        entry.track.get() < song.track_count()
                            && !tracks
                                .get(..index)
                                .unwrap_or_default()
                                .iter()
                                .any(|other| other.track == entry.track)
                    })
                    && !song.score_views().iter().enumerate().any(|(index, other)| {
                        index != *view && other.name.eq_ignore_ascii_case(name.trim())
                    })
            }
            Command::DeleteScoreView { view } => *view < song.score_views().len(),
            Command::SetTrackVisible { track, visible } => {
                track.get() < song.track_count()
                    && (*visible
                        || song
                            .tracks()
                            .any(|other| other.index() != *track && other.is_visible()))
            }
            Command::SetDirections {
                measure,
                directions,
            } => {
                measure.get() < song.measure_count()
                    && directions.len() <= Direction::ALL.len()
                    && directions.iter().enumerate().all(|(index, direction)| {
                        directions
                            .get(..index)
                            .is_some_and(|before| !before.contains(direction))
                    })
            }
            Command::SetClef {
                track,
                measure,
                last,
                clef: _,
            } => {
                let count = song.measure_count();
                song.track(*track).is_some()
                    && measure.get() < count
                    && last.is_none_or(|last| last >= *measure && last.get() < count)
            }
            Command::SetSimileMark {
                track,
                measure,
                mark: _,
            } => song.track(*track).is_some() && measure.get() < song.measure_count(),
            Command::SetNoteEffect { at, string, effect } => {
                effect.validate().is_ok()
                    && song.beat(*at).is_some_and(|beat| {
                        beat.notes().any(|note| note.string().ok() == Some(*string))
                    })
            }
            Command::SetHeldBend { at, string, shape } => {
                shape.as_ref().is_none_or(|shape| shape.validate().is_ok())
                    && !song.held_note(*at, *string).is_empty()
            }
            Command::SetPalmMutes { range, filter, on } => {
                let mark = NoteMark::PalmMute;
                crate::palm_mutes::changed_count(song, *range, filter, mark, *on) > 0
            }
            Command::SetLetRings { range, filter, on } => {
                let mark = NoteMark::LetRing;
                crate::palm_mutes::changed_count(song, *range, filter, mark, *on) > 0
            }
            Command::MoveToString { .. } => self.string_move_problem(song).is_none(),
            Command::Refinger {
                range,
                filter,
                area,
            } => {
                let found = crate::strings::refingering(song, *range, filter, area);
                !found.moved().is_empty()
            }
            Command::MoveToVoice { .. }
            | Command::SwapVoices { .. }
            | Command::ClearVoices { .. } => self.voice_problem(song).is_none(),
            Command::TransposePassage { range, by, .. } => {
                by.is_valid() && !range.positions(song).is_empty()
            }
            Command::FixBars { range } => {
                let bars = crate::bar_lengths::wrong_bars(song, *range);
                bars.iter().any(gscore_model::WrongBar::can_fix)
            }
            Command::SetBeatEffect { at, effect } => {
                effect.validate().is_ok() && song.beat(*at).is_some()
            }
            // A batch is enabled when all of its parts apply, one after another.
            Command::Batch { commands } => {
                let mut edited = song.clone();
                commands.iter().all(|command| {
                    !command.is_history()
                        && command.enabled(&edited)
                        && command.apply(&mut edited).is_ok()
                })
            }
            // The editor decides; the history stack is not part of the song.
            Command::Undo | Command::Redo => true,
        }
    }

    /// Undoes a change previously returned by [`Command::apply`]. History commands
    /// (`undo`/`redo`) have no model change; the editor handles them.
    pub fn undo(&self, song: &mut Song, change: &Change) -> Result<(), ModelError> {
        song.revert(change)
    }

    /// Applies the command, returning the change to keep for undo. The model applies it to a
    /// copy first, so an error leaves the song unchanged.
    pub fn apply(&self, song: &mut Song) -> Result<Change, ModelError> {
        match self {
            // One step for the sync points too: a paste deletes notes and writes them again.
            Command::Batch { commands } => song.keep_sync_points(|song| batch(commands, song)),
            Command::SetFret { at, string, fret } => song.set_note(*at, *string, *fret),
            // The notes tied to it go too: they only held it.
            Command::MoveNote {
                at,
                string,
                semitones,
            } => song.move_note(*at, *string, *semitones),
            Command::ClearNote { at, string } => song.clear_note_and_ties(*at, *string),
            Command::SetDuration { at, duration } => song.set_duration(*at, *duration),
            Command::InsertBeat { at, duration } => song.insert_beat(*at, *duration),
            Command::PasteBeats { at, music } => song.paste_beats(*at, &music.beats),
            Command::PasteNote { at, string, music } => match &*music.beats {
                [beat] => song.paste_note(*at, *string, beat),
                _ => Err(ModelError::Invalid("not one copied note".to_owned())),
            },
            Command::DeleteBeat { at } => song.delete_beat(*at),
            Command::InsertMeasure { measure } => song.insert_measure(*measure),
            Command::DeleteMeasure { measure } => song.delete_measure(*measure),
            Command::MoveMeasures { from, count, to } => song.move_measures(*from, *count, *to),
            Command::InsertTrack { at } => song.insert_track(*at),
            Command::DeleteTrack { track } => song.delete_track(*track),
            Command::DuplicateTrack { track } => song.duplicate_track(*track),
            Command::MoveTrack { from, to } => song.move_track(*from, *to),
            Command::RenameTrack { track, name } => song.rename_track(*track, name),
            Command::SetTrackShortName { track, short_name } => {
                song.set_track_short_name(*track, short_name)
            }
            Command::SetTrackColor { track, color } => song.set_track_color(*track, *color),
            Command::SetTrackSymbol { track, symbol } => {
                song.set_track_symbol(*track, Some(*symbol))
            }
            Command::SetTrackInstrument { track, instrument } => {
                song.set_track_instrument(*track, *instrument)
            }
            Command::SetTrackSound { track, state } => {
                song.set_track_sound_state(*track, state.clone())
            }
            Command::AddTrackSound {
                track,
                name,
                program,
                path,
            } => song.add_track_sound(
                *track,
                gscore_model::SoundEntry {
                    name: name.clone(),
                    path: path.clone().unwrap_or_default(),
                    role: None,
                    program: *program,
                },
            ),
            Command::RenameTrackSound { track, sound, name } => {
                song.rename_track_sound(*track, sound.saturating_sub(1), name)
            }
            Command::SetTrackSoundProgram {
                track,
                sound,
                program,
            } => song.set_track_sound_program(*track, sound.saturating_sub(1), *program),
            Command::MoveTrackSound { track, sound, to } => {
                song.move_track_sound(*track, sound.saturating_sub(1), to.saturating_sub(1))
            }
            Command::DeleteTrackSound { track, sound } => {
                song.delete_track_sound(*track, sound.saturating_sub(1))
            }
            Command::SetSoundSwitch {
                track,
                measure,
                position,
                sound,
                value,
            } => song.set_sound_switch(
                *track,
                *measure,
                gscore_model::SoundSwitch::new(
                    f32::from(*position) / 1000.0,
                    sound.saturating_sub(1),
                    value.clone(),
                ),
            ),
            Command::SetMidiPoint {
                track,
                measure,
                position,
                messages,
            } => song.set_midi_point(
                *track,
                *measure,
                f32::from(*position) / 1000.0,
                Some(messages),
            ),
            Command::RemoveMidiPoint {
                track,
                measure,
                position,
            } => song.set_midi_point(*track, *measure, f32::from(*position) / 1000.0, None),
            Command::RemoveSoundSwitch {
                track,
                measure,
                position,
            } => song.remove_sound_switch(*track, *measure, f32::from(*position) / 1000.0),
            Command::SetMixPoint {
                track,
                measure,
                position,
                target,
                value,
                gradual,
            } => song.set_mix_point(
                *track,
                *measure,
                gscore_model::MixPoint {
                    position: f32::from(*position) / 1000.0,
                    target: *target,
                    value: *value,
                    gradual: *gradual,
                },
            ),
            Command::SetMasterPoint {
                measure,
                position,
                target,
                value,
                gradual,
            } => song.set_master_point(
                *measure,
                gscore_model::MixPoint {
                    position: f32::from(*position) / 1000.0,
                    target: *target,
                    value: *value,
                    gradual: *gradual,
                },
            ),
            Command::SetPedal { track, on, .. } => match self.pedal_span() {
                Some(span) => song.set_pedal(*track, span, *on),
                None => Err(ModelError::Invalid("not a pedal".to_owned())),
            },
            Command::SwitchMasterPoints { target, on } => song.switch_master_points(*target, *on),
            Command::RemoveMasterPoint {
                measure,
                position,
                target,
            } => song.remove_master_point(*measure, *target, f32::from(*position) / 1000.0),
            Command::SetTempoPoint {
                measure,
                position,
                tempo,
                gradual,
            } => song.set_tempo_point(*measure, f32::from(*position) / 1000.0, *tempo, *gradual),
            Command::SetTempoLabel {
                measure,
                position,
                label,
                hidden,
            } => song.set_tempo_sign(*measure, f32::from(*position) / 1000.0, label, *hidden),
            Command::RemoveTempoPoint { measure, position } => {
                song.remove_tempo_point(*measure, f32::from(*position) / 1000.0)
            }
            Command::SwitchMixPoints { track, target, on } => {
                song.switch_mix_points(*track, *target, *on)
            }
            Command::RemoveMixPoint {
                track,
                measure,
                position,
                target,
            } => song.remove_mix_point(*track, *measure, *target, f32::from(*position) / 1000.0),
            Command::SetScoreView {
                view,
                name,
                tracks,
                hide_empty_staves,
            } => {
                let mut views = song.score_views();
                let entry = gscore_model::ScoreView {
                    name: name.clone(),
                    tracks: tracks.clone(),
                    hide_empty_staves: *hide_empty_staves,
                };
                let count = views.len();
                if *view == count {
                    views.push(entry);
                } else if let Some(slot) = views.get_mut(*view) {
                    *slot = entry;
                } else {
                    return Err(ModelError::Invalid(format!(
                        "the song has {count} score view(s)"
                    )));
                }
                song.set_score_views(&views)
            }
            Command::DeleteScoreView { view } => {
                let mut views = song.score_views();
                if *view >= views.len() {
                    return Err(ModelError::Invalid(format!(
                        "the song has {} score view(s)",
                        views.len()
                    )));
                }
                let _ = views.remove(*view);
                song.set_score_views(&views)
            }
            Command::SetMultiVoice { on } => song.set_multi_voice(*on),
            Command::SetTrackVisible { track, visible } => song.set_track_visible(*track, *visible),
            Command::SetSongSound { state } => song.set_sound_state(state.clone()),
            Command::SetSongMedia { state } => song.set_media_state(state.clone()),
            Command::SetTrackVolume { track, volume } => song.set_track_volume(*track, *volume),
            Command::SetTrackPan { track, pan } => song.set_track_pan(*track, *pan),
            Command::SetTrackReverb { track, reverb } => song.set_track_reverb(*track, *reverb),
            Command::SetTrackChorus { track, chorus } => song.set_track_chorus(*track, *chorus),
            Command::SetTrackStaves { track, staves } => song.set_track_staves(*track, *staves),
            Command::SetGrandStaff { track, on } => song.set_grand_staff(*track, *on),
            Command::SetTrackTuning {
                track,
                strings,
                capo,
            } => song.set_track_tuning(*track, strings, *capo),
            Command::SetMasterVolume { volume } => song.set_master_volume(*volume),
            Command::SetMasterPan { pan } => song.set_master_pan(*pan),
            Command::SetTrackLetRing { track, on } => song.set_track_let_ring(*track, *on),
            Command::SetTrackMute { track, mute } => song.set_track_mute(*track, *mute),
            Command::SetTrackSolo { track, solo } => song.set_track_solo(*track, *solo),
            Command::SetTrackProgram { track, program } => song.set_track_program(*track, *program),
            Command::SetTrackDrums { track, drums } => song.set_track_drums(*track, *drums),
            Command::SetTrackCapo { track, capo } => song.set_track_capo(*track, *capo),
            Command::SetTrackWrittenPitch {
                track,
                semitones,
                octave,
            } => song.set_notation_transposition(*track, *semitones, *octave),
            Command::SetConcertTone { on } => {
                let setup = PageSetup {
                    concert_tone: *on,
                    ..song.page_setup()
                };
                song.set_page_setup(setup)
            }
            Command::SetTrackStrings { track, strings } => song.set_track_strings(*track, *strings),
            Command::SetTrackStringPitch {
                track,
                string,
                pitch,
            } => song.set_track_string_pitch(*track, *string, *pitch),
            Command::SetTrackTuningName { track, name } => song.set_track_tuning_name(*track, name),
            Command::SetSongText { field, text } => song.set_text(*field, text),
            Command::SetPageSetup { setup } => song.set_page_setup(*setup),
            Command::SetPageLine { kind, line } => song.set_page_line(*kind, line),
            Command::SetSystemBreak {
                track,
                measure,
                kind,
            } => song.set_system_break(*track, *measure, *kind),
            Command::SetBarsPerSystem { track, bars } => song.set_bars_per_system(*track, *bars),
            Command::SetMeasureScale {
                track,
                staff,
                measure,
                percent,
            } => {
                let scale = percent.map(|percent| f32::from(percent) / 100.0);
                let scope = match track {
                    Some(track) => ScaleScope::Staff {
                        track: *track,
                        staff: *staff,
                    },
                    None => ScaleScope::Song,
                };
                song.set_measure_scale(scope, *measure, scale)
            }
            Command::SetBeatSpacing { at, offset } => {
                let spacing = offset.map(|offset| f32::from(offset) / 100.0);
                song.set_beat_spacing(*at, spacing)
            }
            Command::MoveMark { at, mark, place } => match place {
                MarkMove::To(place) => song.set_mark_place(*at, *mark, Some(*place)),
                MarkMove::Back(staves) => song.put_mark_back(*at, *mark, *staves),
                MarkMove::BackEverywhere => song.set_mark_place(*at, *mark, None),
            },
            Command::SetScoreLineBreak { measure, on } => song.set_score_line_break(*measure, *on),
            Command::SetLineRules { scope, rules } => song.set_line_rules(*scope, *rules),
            Command::SetLineBase { scope, base } => song.set_line_base(*scope, *base),
            Command::SetSectionLineRules {
                scope,
                measure,
                rules,
            } => song.set_section_line_rules(*scope, *measure, *rules),
            Command::SetLineBars {
                scope,
                measure,
                line,
                bars,
            } => song.set_line_bars(*scope, *measure, *line, *bars),
            Command::TakeFileLines { scope } => song.take_file_lines(*scope),
            Command::SetTempo { tempo } => song.set_tempo(*tempo),
            Command::TransposeSong { semitones } => song.transpose_by(*semitones),
            Command::SetTransposition { semitones } => song.transpose_to(*semitones),
            Command::TransposeTrack { track, semitones } => {
                song.transpose_track_by(*track, *semitones)
            }
            Command::TransposeNotes { track, semitones } => {
                song.transpose_notes(*track, *semitones)
            }
            Command::TransposeTunings { track, semitones } => {
                song.transpose_tunings(*track, *semitones)
            }
            Command::SetTransposeActive { active } => song.set_transpose_active(*active),
            Command::SetBeatRest { at } => song.set_beat_rest(*at),
            Command::PasteTie { at, string } => song.paste_tie(*at, *string),
            Command::SetTie { at, string, tie } => song.set_note_tie(*at, *string, *tie),
            Command::SetBeatTie { at, tie } => song.set_beat_tie(*at, *tie),
            Command::SetGraceBeat { at, grace } => song.set_grace_beat(*at, *grace),
            Command::SetBeatText { at, text } => song.set_beat_text(*at, text),
            Command::SetLyricLine {
                track,
                line,
                start,
                text,
            } => song.set_lyric_line(
                track.unwrap_or_else(|| song.lyric_track()),
                *line,
                *start,
                text,
            ),
            Command::SetChordDiagram { at, diagram } => {
                song.set_chord_diagram(*at, diagram.as_ref())
            }
            Command::SetDeadNote { at, string, dead } => song.set_note_dead(*at, *string, *dead),
            Command::SetDynamic { at, dynamic } => song.set_dynamic(*at, *dynamic),
            Command::SetMeasureTempo { measure, tempo } => song.set_measure_tempo(*measure, *tempo),
            Command::SetTimeSignature {
                measure,
                numerator,
                denominator,
            } => song.set_time_signature(*measure, *numerator, *denominator),
            Command::SetTimeSignatureHere {
                measure,
                numerator,
                denominator,
            } => song.set_time_signature_here(*measure, *numerator, *denominator),
            Command::SetKeySignature {
                measure,
                key,
                minor,
            } => song.set_key_signature(*measure, *key, *minor),
            Command::SetSection {
                measure,
                title,
                color,
            } => song.set_section(*measure, title, *color),
            Command::ClearSection { measure } => {
                song.set_section(*measure, "", TrackColor::DEFAULT)
            }
            Command::SetRepeat { measure, repeat } => song.set_repeat(*measure, *repeat),
            Command::SetDoubleBar {
                measure,
                double_bar,
            } => song.set_double_bar(*measure, *double_bar),
            Command::SetFeel { measure, feel } => song.set_feel(*measure, *feel),
            Command::SetFermata {
                measure,
                at,
                fermata,
            } => song.set_fermata(*measure, *at, *fermata),
            Command::SetDirections {
                measure,
                directions,
            } => song.set_directions(*measure, directions),
            Command::SetClef {
                track,
                measure,
                last,
                clef,
            } => song.set_clef(*track, *measure, *last, *clef),
            Command::SetPickup { pickup } => song.set_pickup(*pickup),
            Command::SetFreeTime { measure, free_time } => song.set_free_time(*measure, *free_time),
            Command::SetSimileMark {
                track,
                measure,
                mark,
            } => song.set_simile_mark(*track, *measure, *mark),
            Command::SetNoteEffect { at, string, effect } => {
                song.set_note_effect(*at, *string, effect.clone())
            }
            Command::SetHeldBend { at, string, shape } => {
                song.set_held_bend(*at, *string, shape.as_ref())
            }
            Command::SetPalmMutes { range, filter, on } => {
                crate::palm_mutes::set_marks(song, *range, filter, NoteMark::PalmMute, *on)
            }
            Command::SetLetRings { range, filter, on } => {
                crate::palm_mutes::set_marks(song, *range, filter, NoteMark::LetRing, *on)
            }
            Command::MoveToString {
                range,
                filter,
                step,
            } => {
                let notes = crate::palm_mutes::places(song, *range, filter);
                song.move_to_string(&notes, *step)
            }
            Command::Refinger {
                range,
                filter,
                area,
            } => {
                let notes = crate::palm_mutes::places(song, *range, filter);
                song.refinger(&notes, area.clone())
            }
            Command::MoveToVoice {
                range,
                filter,
                from,
                to,
            } => {
                let notes = crate::voices::notes(song, *range, filter, *from);
                song.move_to_voice(&notes, *to)
            }
            Command::SwapVoices { range, from, to } => {
                crate::voices::swap(song, *range, *from, *to)
            }
            Command::ClearVoices { range, voice } => crate::voices::clear(song, *range, *voice),
            Command::TransposePassage { range, by, parts } => {
                song.transpose_passage(&range.positions(song), *by, *parts)
            }
            Command::FixBars { range } => {
                song.fix_bars(&crate::bar_lengths::wrong_bars(song, *range))
            }
            Command::SetBeatEffect { at, effect } => song.set_beat_effect(*at, effect.clone()),
            Command::Undo | Command::Redo => Err(ModelError::Invalid(
                "undo and redo are handled by the editor".to_owned(),
            )),
        }
    }
}

/// The beat at `at`, if it exists and the track has `string`. Both must hold before a note
/// can be set or cleared.
fn note_target(song: &Song, at: BeatPosition, string: StringNumber) -> Option<BeatView<'_>> {
    let track = song.staff(at.track, at.staff)?;
    if usize::from(string.get()) > track.string_count() {
        return None;
    }
    // Grace notes are ornaments, not notes to edit on their own.
    song.beat(at).filter(|beat| !beat.is_grace())
}

/// Applies `commands` in order as one change; if one fails, none is.
fn batch(commands: &[Command], song: &mut Song) -> Result<Change, ModelError> {
    let mut changes = Vec::with_capacity(commands.len());
    for command in commands {
        match command.apply(song) {
            Ok(change) => changes.push(change),
            Err(error) => {
                // Undo the parts already applied, newest first.
                for change in changes.iter().rev() {
                    let _ = song.revert(change);
                }
                return Err(error);
            }
        }
    }
    Ok(Change::batch(changes))
}

/// Where [`Command::MoveMark`] moves a mark. A place is for the staves it was made with; the
/// first two leave those for other staves alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkMove {
    /// To this place.
    To(gscore_model::MarkPlace),
    /// Back where the layout has it with these staves shown.
    Back(TrackStaves),
    /// Back whatever staves are shown.
    BackEverywhere,
}

/// One entry of what changed a song, as the recovery journal records it: a command, and
/// whether it was merged into the undo step before it (the next part of a slider drag).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recorded {
    /// The command (including `undo` and `redo`).
    pub command: Command,
    /// Whether it continued the undo step before it instead of starting its own.
    pub merged: bool,
}

/// What a merged entry's line starts with.
const MERGED: &str = "merge ";

impl Recorded {
    /// The entry as one line: the command's line, after `merge ` if it was merged.
    pub fn to_line(&self) -> String {
        if self.merged {
            format!("{MERGED}{}", self.command.to_line())
        } else {
            self.command.to_line()
        }
    }

    /// Reads a line written by [`Recorded::to_line`]. `Ok(None)` for a blank line.
    pub fn parse(line: &str) -> Result<Option<Recorded>, crate::ParseError> {
        let (merged, line) = match line.strip_prefix(MERGED) {
            Some(rest) => (true, rest),
            None => (false, line),
        };
        Ok(crate::parse_line(line)?.map(|command| Recorded { command, merged }))
    }
}

impl From<Command> for Recorded {
    fn from(command: Command) -> Self {
        Recorded {
            command,
            merged: false,
        }
    }
}

/// A measure's signs as the command language writes them: ids joined by commas, or `none`.
pub(crate) fn directions_text(directions: &[Direction]) -> String {
    if directions.is_empty() {
        return "none".to_owned();
    }
    directions
        .iter()
        .map(|direction| direction.id())
        .collect::<Vec<_>>()
        .join(",")
}

/// A view's tracks for the command line: `3:tab,1:both` (1-based tracks, staves by id).
fn view_tracks_text(tracks: &[ViewTrack]) -> String {
    tracks
        .iter()
        .map(|entry| {
            format!(
                "{}:{}",
                entry.track.get().saturating_add(1),
                entry.staves.id()
            )
        })
        .collect::<Vec<_>>()
        .join(",")
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn parsed(line: &str) -> Command {
        crate::parse_line(line).unwrap().unwrap()
    }

    #[test]
    fn details_name_the_arguments_in_plain_words() {
        let command = parsed("set_fret track=2 measure=3 voice=1 beat=4 string=5 fret=7");
        assert_eq!(
            command.details(),
            "track 2, measure 3, voice 1, beat 4, string 5, fret 7"
        );
        let text = parsed("set_song_text field=title text=%%New%20Title");
        assert!(
            text.details().contains("text New Title"),
            "{}",
            text.details()
        );
        assert!(Command::Undo.details().is_empty());
    }
}
