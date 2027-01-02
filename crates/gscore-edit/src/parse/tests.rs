//! Tests for the command-line parser.

use super::*;
use gscore_model::{
    AccentKind, BeatEffect, BeatIndex, BendKind, BendPoint, BendShape, Clef, Dynamic, Finger,
    Grace, GraceSpeed, Harmonic, HarmonicKind, NoteEffect, SimileMark, StrokeDirection,
    WhammyShape,
};

fn at(track: usize, measure: usize, voice: usize, beat: usize) -> BeatPosition {
    BeatPosition {
        staff: StaffIndex::new(0),
        track: TrackIndex::new(track),
        measure: MeasureIndex::new(measure),
        voice: VoiceIndex::new(voice),
        beat: BeatIndex::new(beat),
    }
}

fn value(text: &str) -> NoteValue {
    NoteValue::parse(text).unwrap()
}

#[test]
fn page_commands_take_guitar_pros_defaults_and_aliases() {
    assert_eq!(
        parse_line("set_page_setup width=297 height=210").unwrap(),
        Some(Command::SetPageSetup {
            setup: PageSetup::default().turned(),
        })
    );
    assert_eq!(
        parse_line("set_line_break track=2 measure=5 break=line").unwrap(),
        Some(Command::SetSystemBreak {
            track: TrackIndex::new(1),
            measure: MeasureIndex::new(4),
            kind: SystemBreak::Line,
        })
    );
    assert_eq!(
        parse_line("set_bars_per_line bars=auto").unwrap(),
        Some(Command::SetBarsPerSystem {
            track: TrackIndex::new(0),
            bars: None,
        })
    );
}

#[test]
fn parses_every_command_and_fills_defaults() {
    let cases = [
        (
            "set_fret track=2 measure=3 beat=4 string=6 fret=5",
            Command::SetFret {
                at: at(1, 2, 0, 3),
                string: StringNumber::new(6).unwrap(),
                fret: Fret::new(5).unwrap(),
            },
        ),
        (
            "enter_fret measure=3 beat=4 string=6 fret=5",
            Command::SetFret {
                at: at(0, 2, 0, 3),
                string: StringNumber::new(6).unwrap(),
                fret: Fret::new(5).unwrap(),
            },
        ),
        (
            "move_note track=1 measure=1 voice=2 beat=1 string=3 semitones=-2",
            Command::MoveNote {
                at: at(0, 0, 1, 0),
                string: StringNumber::new(3).unwrap(),
                semitones: -2,
            },
        ),
        (
            "clear_note track=1 measure=1 voice=2 beat=1 string=3",
            Command::ClearNote {
                at: at(0, 0, 1, 0),
                string: StringNumber::new(3).unwrap(),
            },
        ),
        (
            "set_duration measure=2 beat=1 duration=1/8.",
            Command::SetDuration {
                at: at(0, 1, 0, 0),
                duration: value("1/8."),
            },
        ),
        (
            "insert_beat measure=2 beat=3 duration=1/16..",
            Command::InsertBeat {
                at: at(0, 1, 0, 2),
                duration: value("1/16.."),
            },
        ),
        (
            "delete_beat measure=2 beat=3",
            Command::DeleteBeat { at: at(0, 1, 0, 2) },
        ),
        (
            "insert_measure measure=4",
            Command::InsertMeasure {
                measure: MeasureIndex::new(3),
            },
        ),
        (
            "delete_measure measure=4",
            Command::DeleteMeasure {
                measure: MeasureIndex::new(3),
            },
        ),
        (
            "insert_track",
            Command::InsertTrack {
                at: TrackIndex::new(0),
            },
        ),
        (
            "insert_track track=3",
            Command::InsertTrack {
                at: TrackIndex::new(2),
            },
        ),
        (
            "delete_track track=2",
            Command::DeleteTrack {
                track: TrackIndex::new(1),
            },
        ),
        (
            "move_measures measure=5 count=3 to=1",
            Command::MoveMeasures {
                from: MeasureIndex::new(4),
                count: 3,
                to: MeasureIndex::new(0),
            },
        ),
        (
            "duplicate_track",
            Command::DuplicateTrack {
                track: TrackIndex::new(0),
            },
        ),
        (
            "move_track from=1 to=3",
            Command::MoveTrack {
                from: TrackIndex::new(0),
                to: TrackIndex::new(2),
            },
        ),
        (
            "rename_track track=2 name=Lead",
            Command::RenameTrack {
                track: TrackIndex::new(1),
                name: "Lead".to_owned(),
            },
        ),
        (
            "set_track_color track=2 color=0x00ff00",
            Command::SetTrackColor {
                track: TrackIndex::new(1),
                color: gscore_model::TrackColor::new(0x00FF00),
            },
        ),
        (
            "set_track_symbol track=2 symbol=banjo",
            Command::SetTrackSymbol {
                track: TrackIndex::new(1),
                symbol: gscore_model::InstrumentSymbol::Banjo,
            },
        ),
        (
            "set_track_instrument track=2 instrument=trumpet",
            Command::SetTrackInstrument {
                track: TrackIndex::new(1),
                instrument: gscore_model::InstrumentSymbol::Trumpet,
            },
        ),
        (
            "set_track_staves track=2 staves=tab",
            Command::SetTrackStaves {
                track: TrackIndex::new(1),
                staves: TrackStaves::TAB_ONLY,
            },
        ),
        (
            "set_master_volume volume=64",
            Command::SetMasterVolume { volume: 64 },
        ),
        ("set_master_pan pan=0", Command::SetMasterPan { pan: 0 }),
        (
            "set_track_volume track=2 volume=30",
            Command::SetTrackVolume {
                track: TrackIndex::new(1),
                volume: 30,
            },
        ),
        (
            "set_track_pan pan=64",
            Command::SetTrackPan {
                track: TrackIndex::new(0),
                pan: 64,
            },
        ),
        (
            "set_track_reverb track=2 reverb=40",
            Command::SetTrackReverb {
                track: TrackIndex::new(1),
                reverb: 40,
            },
        ),
        (
            "set_track_chorus chorus=0",
            Command::SetTrackChorus {
                track: TrackIndex::new(0),
                chorus: 0,
            },
        ),
        (
            "set_track_mute track=2 mute=true",
            Command::SetTrackMute {
                track: TrackIndex::new(1),
                mute: true,
            },
        ),
        (
            "set_track_solo solo=yes",
            Command::SetTrackSolo {
                track: TrackIndex::new(0),
                solo: true,
            },
        ),
        (
            "set_track_program track=2 program=29",
            Command::SetTrackProgram {
                track: TrackIndex::new(1),
                program: 29,
            },
        ),
        (
            "set_track_drums drums=true",
            Command::SetTrackDrums {
                track: TrackIndex::new(0),
                drums: true,
            },
        ),
        (
            "set_track_capo track=2 capo=3",
            Command::SetTrackCapo {
                track: TrackIndex::new(1),
                capo: 3,
            },
        ),
        (
            "set_track_strings track=2 strings=7",
            Command::SetTrackStrings {
                track: TrackIndex::new(1),
                strings: 7,
            },
        ),
        (
            "set_track_string_pitch track=2 string=6 pitch=E2",
            Command::SetTrackStringPitch {
                track: TrackIndex::new(1),
                string: StringNumber::new(6).unwrap(),
                pitch: Pitch::parse("E2").unwrap(),
            },
        ),
        (
            "set_track_string_pitch string=1 pitch=60",
            Command::SetTrackStringPitch {
                track: TrackIndex::new(0),
                string: StringNumber::new(1).unwrap(),
                pitch: Pitch::parse("60").unwrap(),
            },
        ),
        (
            "set_song_text field=title text=Hello",
            Command::SetSongText {
                field: SongTextField::Title,
                text: "Hello".to_owned(),
            },
        ),
        ("set_tempo tempo=140", Command::SetTempo { tempo: 140 }),
        (
            "set_beat_rest measure=2 beat=3",
            Command::SetBeatRest { at: at(0, 1, 0, 2) },
        ),
        (
            "set_dynamic measure=2 beat=3 dynamic=mp",
            Command::SetDynamic {
                at: at(0, 1, 0, 2),
                dynamic: Dynamic::Mp,
            },
        ),
        (
            "set_dead_note measure=2 beat=3 string=4 dead=yes",
            Command::SetDeadNote {
                at: at(0, 1, 0, 2),
                string: StringNumber::new(4).unwrap(),
                dead: true,
            },
        ),
        (
            "set_tie measure=2 beat=3 string=4 tie=yes",
            Command::SetTie {
                at: at(0, 1, 0, 2),
                string: StringNumber::new(4).unwrap(),
                tie: true,
            },
        ),
        (
            "set_measure_tempo measure=3 tempo=90",
            Command::SetMeasureTempo {
                measure: MeasureIndex::new(2),
                tempo: 90,
            },
        ),
        (
            "set_time_signature measure=3 numerator=6 denominator=8",
            Command::SetTimeSignature {
                measure: MeasureIndex::new(2),
                numerator: 6,
                denominator: 8,
            },
        ),
        (
            "set_time_signature_here measure=3 numerator=6 denominator=8",
            Command::SetTimeSignatureHere {
                measure: MeasureIndex::new(2),
                numerator: 6,
                denominator: 8,
            },
        ),
        (
            "set_key_signature measure=3 key=-2 minor=false",
            Command::SetKeySignature {
                measure: MeasureIndex::new(2),
                key: -2,
                minor: false,
            },
        ),
        (
            "set_section measure=3 title=Intro",
            Command::SetSection {
                measure: MeasureIndex::new(2),
                title: "Intro".to_owned(),
                color: gscore_model::Section::DEFAULT_COLOR,
            },
        ),
        (
            "clear_section measure=3",
            Command::ClearSection {
                measure: MeasureIndex::new(2),
            },
        ),
        (
            "set_repeat measure=3 start=true end=2 endings=1",
            Command::SetRepeat {
                measure: MeasureIndex::new(2),
                repeat: Repeat {
                    start: true,
                    end_repeats: Some(2),
                    endings: 1,
                },
            },
        ),
        (
            "set_double_bar measure=3 double_bar=true",
            Command::SetDoubleBar {
                measure: MeasureIndex::new(2),
                double_bar: true,
            },
        ),
        (
            "set_feel measure=3 feel=eighth",
            Command::SetFeel {
                measure: MeasureIndex::new(2),
                feel: Feel::Eighth,
            },
        ),
        (
            "set_directions measure=2 directions=da_coda,segno",
            Command::SetDirections {
                measure: MeasureIndex::new(1),
                directions: vec![Direction::Segno, Direction::DaCoda],
            },
        ),
        (
            "set_score_view view=2 name=Strings tracks=3:tab,1:both hide_empty=true",
            Command::SetScoreView {
                view: 1,
                name: "Strings".to_owned(),
                tracks: vec![
                    ViewTrack {
                        track: TrackIndex::new(2),
                        staves: TrackStaves::TAB_ONLY,
                    },
                    ViewTrack {
                        track: TrackIndex::new(0),
                        staves: TrackStaves::NOTATION_AND_TAB,
                    },
                ],
                hide_empty_staves: true,
            },
        ),
        (
            "set_score_view view=1 name=Drums tracks=9:notation",
            Command::SetScoreView {
                view: 0,
                name: "Drums".to_owned(),
                tracks: vec![ViewTrack {
                    track: TrackIndex::new(8),
                    staves: TrackStaves::NOTATION_ONLY,
                }],
                hide_empty_staves: false,
            },
        ),
        (
            "delete_score_view view=3",
            Command::DeleteScoreView { view: 2 },
        ),
        (
            "set_track_visible track=2 visible=false",
            Command::SetTrackVisible {
                track: TrackIndex::new(1),
                visible: false,
            },
        ),
        (
            "set_directions measure=2 directions=none",
            Command::SetDirections {
                measure: MeasureIndex::new(1),
                directions: Vec::new(),
            },
        ),
        (
            "set_fermata measure=3 fermata=long",
            Command::SetFermata {
                measure: MeasureIndex::new(2),
                at: gscore_model::Duration::ZERO,
                fermata: Some(Fermata::Long),
            },
        ),
        (
            "set_fermata measure=3 at=3/4 fermata=short",
            Command::SetFermata {
                measure: MeasureIndex::new(2),
                at: gscore_model::Duration::new(3, 4).unwrap(),
                fermata: Some(Fermata::Short),
            },
        ),
        (
            "set_note_effect measure=1 beat=1 string=1 effect=hammer value=true",
            Command::SetNoteEffect {
                at: at(0, 0, 0, 0),
                string: StringNumber::new(1).unwrap(),
                effect: NoteEffect::Hammer(true),
            },
        ),
        (
            "set_note_effect measure=1 beat=1 string=1 effect=accent value=heavy",
            Command::SetNoteEffect {
                at: at(0, 0, 0, 0),
                string: StringNumber::new(1).unwrap(),
                effect: NoteEffect::Accent(Some(AccentKind::Heavy)),
            },
        ),
        (
            "set_beat_effect measure=1 beat=1 effect=pick_stroke value=down",
            Command::SetBeatEffect {
                at: at(0, 0, 0, 0),
                effect: BeatEffect::PickStroke(Some(StrokeDirection::Down)),
            },
        ),
        (
            "batch",
            Command::Batch {
                commands: Vec::new(),
            },
        ),
        ("undo", Command::Undo),
        ("redo", Command::Redo),
    ];
    for (line, expected) in cases {
        assert_eq!(parse_line(line).unwrap(), Some(expected), "{line}");
    }
}

#[test]
fn blank_and_comment_lines_are_ignored() {
    for line in ["", "   ", "\t", "# a comment", "  # indented"] {
        assert_eq!(parse_line(line), Ok(None), "{line:?}");
    }
    assert!(
        parse_line("set_fret measure=1 beat=1 string=1 fret=1 # done").is_ok(),
        "trailing comments are ignored"
    );
}

#[test]
fn bad_lines_are_errors_with_useful_messages() {
    let cases = [
        ("bogus", "unknown command"),
        (
            "set_fret measure=1 beat=1 string=1 fret=1 extra=2",
            "unknown parameter",
        ),
        (
            "set_fret measure=1 measure=2 beat=1 string=1 fret=1",
            "given twice",
        ),
        ("set_fret measure=1 beat=1 string=1", "missing parameter"),
        (
            "set_score_view view=1 name=A tracks=0:tab",
            "as 3:tab,1:both",
        ),
        (
            "set_score_view view=1 name=A tracks=1:violin",
            "as 3:tab,1:both",
        ),
        (
            "set_score_view view=1 name=A tracks=1:tab hide_empty=maybe",
            "true or false",
        ),
        (
            "set_fret measure=1 beat=1 string=1 fret=128",
            "fret from 0 to 127",
        ),
        (
            "set_fret measure=1 beat=1 string=0 fret=1",
            "string number from 1 up",
        ),
        ("set_fret measure=0 beat=1 string=1 fret=1", "1-based"),
        ("set_fret measure=-1 beat=1 string=1 fret=1", "1-based"),
        ("set_fret measure=NaN beat=1 string=1 fret=1", "1-based"),
        ("set_duration measure=1 beat=1 duration=1/3", "note length"),
        (
            "set_fret measure=1 beat=1 string=1 fret=1 oops",
            "key=value",
        ),
        ("set_fret measure=1 beat=1 string=1 fret=", "key=value"),
        ("move_track from=1", "missing parameter"),
        ("rename_track track=1", "missing parameter"),
        ("set_track_volume volume=128", "0 to 127"),
        ("set_track_pan pan=abc", "0 to 127"),
        ("set_track_reverb reverb=200", "0 to 127"),
        ("set_track_chorus", "missing parameter"),
        (
            "set_track_staves staves=bogus",
            "both, tab, notation, tab+slash, notation+slash, both+slash or slash",
        ),
        ("set_track_staves", "missing parameter"),
        ("set_master_volume volume=128", "0 to 127"),
        ("set_master_pan", "missing parameter"),
        ("set_track_mute mute=maybe", "true or false"),
        ("set_track_color color=zzz", "rrggbb"),
        ("set_track_color color=1000000", "rrggbb"),
        ("set_track_program program=128", "0 to 127"),
        ("set_track_capo capo=-1", "0 to 127"),
        ("set_track_written_pitch semitones=-2 octave=x", "-3 to 3"),
        ("set_track_strings strings=13", "1 to 12"),
        ("set_track_strings strings=0", "1 to 12"),
        ("set_track_string_pitch string=1 pitch=H2", "note name"),
        ("set_track_string_pitch string=1 pitch=C-2", "note name"),
        ("set_song_text field=bogus text=x", "title"),
        ("set_song_text field=title", "missing parameter"),
        ("set_page_setup width=20", "70 to 1000"),
        ("set_page_setup scale=500", "50 to 200"),
        ("set_page_setup left=150 right=150", "40 mm"),
        ("set_page_setup width=a4", "millimetres"),
        ("set_page_line line=footer", "running_header"),
        ("set_page_line line=title size=3.9", "4 to 72"),
        ("set_page_line line=title size=big", "4 to 72"),
        (
            "set_page_line line=title align=middle",
            "left, center or right",
        ),
        ("set_page_setup header=perhaps", "true or false"),
        (
            "set_system_break measure=3 break=column",
            "line, page or none",
        ),
        ("set_system_break break=line", "missing parameter"),
        ("set_bars_per_system bars=0", "1 to 32, or auto"),
        ("set_line_rules bars=0", "1 to 32, or auto"),
        ("set_line_rules start=here", "flow, line or page"),
        ("set_line_rules last=x", "auto, stretch, join or short"),
        ("set_line_rules for=track0", "a track (track1)"),
        ("set_bars_per_system bars=40", "1 to 32, or auto"),
        ("set_tempo tempo=0", "1 to 1000"),
        ("set_tempo tempo=1001", "1 to 1000"),
        ("set_tempo tempo=fast", "1 to 1000"),
        (
            "set_time_signature measure=1 numerator=0 denominator=4",
            "1 to 64",
        ),
        (
            "set_time_signature measure=1 numerator=4 denominator=5",
            "note value",
        ),
        ("set_key_signature measure=1 key=8 minor=false", "-7 to 7"),
        ("set_section measure=1 title=", "key=value"),
        ("batch %%notACloser", "unknown command"),
        (
            "set_note_effect measure=1 beat=1 string=1 effect=bogus value=x",
            "note effect",
        ),
        (
            "set_note_effect measure=1 beat=1 string=1 effect=bend value=up:13:0",
            "note effect",
        ),
        (
            "set_beat_effect measure=1 beat=1 effect=whammy value=0:0,0:1",
            "beat effect",
        ),
        (
            "set_note_effect measure=1 beat=1 string=1 effect=grace value=5:quick:before",
            "note effect",
        ),
        (
            "set_note_effect measure=1 beat=1 string=1 effect=grace value=200:normal:before",
            "note effect",
        ),
    ];
    for (line, expected) in cases {
        let error = parse_line(line).unwrap_err().to_string();
        assert!(error.contains(expected), "{line}: {error}");
    }
}

#[test]
fn ids_may_be_repeated_in_scripts_with_their_own_errors() {
    // The parser is stateless: every line starts fresh.
    assert!(parse_line("set_fret measure=1 beat=1 string=1 fret=1").is_ok());
    assert!(parse_line("set_fret measure=1 beat=1 string=1 fret=1").is_ok());
    assert!(parse_line("not_a_command").is_err());
}

#[test]
fn every_command_writes_a_line_that_parses_back_to_it() {
    let at = |track, measure, voice, beat| BeatPosition {
        staff: StaffIndex::new(0),
        track: TrackIndex::new(track),
        measure: MeasureIndex::new(measure),
        voice: VoiceIndex::new(voice),
        beat: BeatIndex::new(beat),
    };
    let string = StringNumber::new(3).unwrap();
    let durations = ["1/4", "1/8.", "1/16..", "1/8*3:2", "1/1", "1/128.*5:4"];
    let mut commands = vec![
        Command::SetFret {
            at: at(2, 40, 1, 7),
            string,
            fret: Fret::new(127).unwrap(),
        },
        Command::ClearNote {
            at: at(0, 0, 0, 0),
            string,
        },
        Command::MoveNote {
            at: at(0, 0, 0, 0),
            string,
            semitones: 1,
        },
        Command::PasteBeats {
            at: at(0, 9, 0, 3),
            music: crate::PastedBeats::new(
                &[gscore_model::CopiedBeat::from_view(
                    &gscore_model::testing::one_measure()
                        .unwrap()
                        .beat(at(0, 0, 0, 0))
                        .unwrap(),
                )],
                true,
            )
            .unwrap(),
        },
        Command::PasteNote {
            at: at(0, 9, 0, 3),
            string,
            music: crate::PastedBeats::new(
                &[gscore_model::CopiedBeat::of_note(
                    &gscore_model::testing::song_with_notes(&[(
                        4,
                        &[gscore_model::testing::TestNote::new(1, 5)],
                    )])
                    .unwrap()
                    .beat(at(0, 0, 0, 0))
                    .unwrap(),
                    StringNumber::new(1).unwrap(),
                )
                .unwrap()],
                true,
            )
            .unwrap(),
        },
        Command::DeleteBeat { at: at(0, 9, 0, 3) },
        Command::InsertMeasure {
            measure: MeasureIndex::new(0),
        },
        Command::DeleteMeasure {
            measure: MeasureIndex::new(499),
        },
        Command::MoveMeasures {
            from: MeasureIndex::new(7),
            count: 2,
            to: MeasureIndex::new(1),
        },
        Command::Undo,
        Command::Redo,
    ];
    let track = TrackIndex::new(2);
    commands.extend([
        Command::InsertTrack { at: track },
        Command::DeleteTrack { track },
        Command::DuplicateTrack { track },
        Command::MoveTrack {
            from: TrackIndex::new(0),
            to: TrackIndex::new(5),
        },
        Command::SetTrackColor {
            track,
            color: gscore_model::TrackColor::new(0x00_0a_bc),
        },
        Command::SetTrackSymbol {
            track,
            symbol: gscore_model::InstrumentSymbol::Saxophone,
        },
        Command::SetTrackVolume { track, volume: 127 },
        Command::SetTrackPan { track, pan: 0 },
        Command::SetTrackReverb { track, reverb: 127 },
        Command::SetTrackChorus { track, chorus: 5 },
        Command::SetTrackStaves {
            track,
            staves: TrackStaves::NOTATION_ONLY,
        },
        Command::SetMasterVolume { volume: 90 },
        Command::SetMasterPan { pan: 127 },
        Command::SetTrackMute { track, mute: true },
        Command::SetTrackSolo { track, solo: false },
        Command::SetTrackProgram {
            track,
            program: 127,
        },
        Command::SetTrackInstrument {
            track,
            instrument: gscore_model::InstrumentSymbol::Harp,
        },
        Command::SetTrackDrums { track, drums: true },
        Command::SetTrackCapo { track, capo: 5 },
        Command::SetTrackStrings { track, strings: 8 },
        Command::SetTrackTuningName {
            track: TrackIndex::new(1),
            name: "Low & slow".to_owned(),
        },
        Command::SetTrackTuningName {
            track: TrackIndex::new(0),
            name: String::new(),
        },
        Command::SetTrackStringPitch {
            track,
            string,
            pitch: Pitch::parse("C#4").unwrap(),
        },
        Command::SetSongText {
            field: SongTextField::Title,
            text: "A title with spaces, # and\nnew lines – Ü".to_owned(),
        },
        Command::SetTempo { tempo: 140 },
        Command::SetPageSetup {
            setup: PageSetup {
                width_mm: 279,
                height_mm: 216,
                margins: gscore_model::Margins {
                    top: 20,
                    right: 12,
                    bottom: 18,
                    left: 11,
                },
                scale_percent: 85,
                page_numbers: false,
                copyright: true,
                running_header: true,
                tab_rhythm: true,
                chord_list: true,
                diagrams: false,
                bar_numbers: gscore_model::BarNumbers::EachLine,
                lyrics: gscore_model::LyricPlace::Hidden,
                dynamics: false,
                slide_text: false,
                concert_tone: true,
                standard_reading: true,
                tab_voices: [
                    gscore_model::TabRhythm::Above,
                    gscore_model::TabRhythm::Below,
                    gscore_model::TabRhythm::Hidden,
                    gscore_model::TabRhythm::Below,
                ],
                first_indent_mm: 15,
                line_space_percent: 60,
            },
        },
        Command::SetTrackWrittenPitch {
            track,
            semitones: -9,
            octave: 1,
        },
        Command::SetTrackLetRing {
            track: TrackIndex::new(1),
            on: true,
        },
        Command::SetGrandStaff {
            track: TrackIndex::new(1),
            on: true,
        },
        Command::SetTrackTuning {
            track: TrackIndex::new(1),
            strings: [28, 33, 38, 43]
                .map(|own| Pitch::new(own).unwrap())
                .to_vec(),
            capo: 2,
        },
        Command::SetConcertTone { on: true },
        Command::SetPageLine {
            kind: PageLineKind::Copyright,
            line: PageLine {
                text: Some("%COPYRIGHT% & more\nAll rights".to_owned()),
                align: Some(PageAlign::Left),
                size: Some(75),
                bold: Some(true),
                shown: false,
            },
        },
        Command::SetPageLine {
            kind: PageLineKind::LaterPageNumber,
            line: PageLine {
                text: None,
                align: None,
                size: None,
                bold: None,
                shown: true,
            },
        },
        Command::SetSystemBreak {
            track,
            measure: MeasureIndex::new(4),
            kind: SystemBreak::Page,
        },
        Command::SetBarsPerSystem {
            track,
            bars: Some(4),
        },
        Command::SetScoreLineBreak {
            measure: MeasureIndex::new(4),
            on: true,
        },
        Command::SetScoreLineBreak {
            measure: MeasureIndex::new(2),
            on: false,
        },
        Command::SetBarsPerSystem { track, bars: None },
        Command::SetLineRules {
            scope: LineScope::View(0),
            rules: None,
        },
        Command::SetLineRules {
            scope: LineScope::View(2),
            rules: Some(LineRules::default()),
        },
        Command::SetLineRules {
            scope: LineScope::Song,
            rules: Some(LineRules {
                bars: Some(gscore_model::LineBars::Number(4)),
                even_grid: Some(true),
                start: Some(gscore_model::SectionStart::Page),
                last: Some(gscore_model::LastLine::Join),
            }),
        },
        Command::SetLineBase {
            scope: LineScope::Track(track),
            base: LineBase::Song,
        },
        Command::SetLineBase {
            scope: LineScope::View(2),
            base: LineBase::View(0),
        },
        Command::SetLineBase {
            scope: LineScope::View(2),
            base: LineBase::Auto,
        },
        Command::SetSectionLineRules {
            scope: LineScope::Track(track),
            measure: MeasureIndex::new(4),
            rules: LineRules {
                bars: Some(gscore_model::LineBars::Auto),
                even_grid: Some(false),
                start: Some(gscore_model::SectionStart::FlowsOn),
                last: Some(gscore_model::LastLine::Short),
            },
        },
        Command::SetLineBars {
            scope: LineScope::View(1),
            measure: MeasureIndex::new(4),
            line: 2,
            bars: Some(5),
        },
        Command::SetLineBars {
            scope: LineScope::Song,
            measure: MeasureIndex::new(0),
            line: 0,
            bars: None,
        },
        Command::TakeFileLines {
            scope: LineScope::Track(track),
        },
        Command::SetBeatRest { at: at(0, 1, 0, 2) },
        Command::PasteTie {
            at: at(0, 2, 0, 3),
            string,
        },
        Command::SetTie {
            at: at(0, 2, 0, 3),
            string,
            tie: true,
        },
        Command::SetBeatTie {
            at: at(0, 2, 0, 3),
            tie: true,
        },
        Command::SetGraceBeat {
            at: at(0, 2, 0, 3),
            grace: true,
        },
        Command::SetBeatText {
            at: at(0, 2, 0, 3),
            text: "let ring".to_owned(),
        },
        Command::SetLyricLine {
            track: Some(TrackIndex::new(2)),
            line: 1,
            start: MeasureIndex::new(1),
            text: "love-ly words".to_owned(),
        },
        Command::SetChordDiagram {
            at: at(0, 2, 0, 3),
            diagram: Some(gscore_model::ChordDiagram {
                name: "C".to_owned(),
                string_count: 6,
                fret_count: 5,
                base_fret: 0,
                frets: vec![(0, -1), (1, 3), (2, 2), (3, 0), (4, 1), (5, 0)],
                fingers: vec![(1, Finger::Ring), (2, Finger::Middle), (4, Finger::Index)],
                show_fingers: true,
                hide_grid: false,
                hide_name: false,
            }),
        },
        // A seven-string diagram showing six frets, and one with frets on some strings only
        // (the journal must replay both exactly).
        Command::SetChordDiagram {
            at: at(0, 2, 0, 3),
            diagram: Some(gscore_model::ChordDiagram {
                name: "B5".to_owned(),
                string_count: 7,
                fret_count: 6,
                base_fret: 2,
                frets: vec![(0, 2), (1, 4), (2, 4), (3, -1), (4, -1), (5, -1), (6, -1)],
                fingers: vec![(0, Finger::Thumb), (2, Finger::Little)],
                show_fingers: false,
                hide_grid: true,
                hide_name: false,
            }),
        },
        Command::SetChordDiagram {
            at: at(0, 2, 0, 3),
            diagram: Some(gscore_model::ChordDiagram {
                name: "E5".to_owned(),
                string_count: 6,
                fret_count: 5,
                base_fret: 0,
                frets: vec![(0, 0), (1, 2), (5, 0)],
                fingers: Vec::new(),
                show_fingers: false,
                hide_grid: false,
                hide_name: true,
            }),
        },
        Command::SetDeadNote {
            at: at(0, 2, 0, 3),
            string,
            dead: true,
        },
        Command::SetDynamic {
            at: at(0, 2, 0, 3),
            dynamic: Dynamic::Fff,
        },
        Command::SetMeasureTempo {
            measure: MeasureIndex::new(7),
            tempo: 96,
        },
        Command::SetTimeSignature {
            measure: MeasureIndex::new(2),
            numerator: 7,
            denominator: 8,
        },
        Command::SetTimeSignatureHere {
            measure: MeasureIndex::new(4),
            numerator: 5,
            denominator: 4,
        },
        Command::SetKeySignature {
            measure: MeasureIndex::new(3),
            key: -3,
            minor: true,
        },
        Command::SetSection {
            measure: MeasureIndex::new(1),
            title: "Chorus – loud #2".to_owned(),
            color: gscore_model::TrackColor::new(0x00_11_22),
        },
        Command::ClearSection {
            measure: MeasureIndex::new(4),
        },
        Command::Batch {
            commands: vec![
                Command::SetBeatRest { at: at(0, 0, 0, 0) },
                Command::SetTempo { tempo: 100 },
                Command::Batch {
                    commands: vec![Command::SetMeasureTempo {
                        measure: MeasureIndex::new(0),
                        tempo: 110,
                    }],
                },
            ],
        },
        Command::SetNoteEffect {
            at: at(0, 1, 0, 1),
            string,
            effect: NoteEffect::Bend(Some(
                BendShape::new(
                    BendKind::Up,
                    vec![
                        BendPoint {
                            position: 0,
                            value: 0,
                        },
                        BendPoint {
                            position: 6,
                            value: 4,
                        },
                        BendPoint {
                            position: 12,
                            value: 0,
                        },
                    ],
                )
                .unwrap(),
            )),
        },
        Command::SetNoteEffect {
            at: at(0, 1, 0, 1),
            string,
            effect: NoteEffect::Harmonic(Some(Harmonic {
                kind: HarmonicKind::Artificial,
                node: Some(19),
            })),
        },
        Command::SetNoteEffect {
            at: at(0, 1, 0, 1),
            string,
            effect: NoteEffect::Grace(Some(Grace {
                fret: Fret::new(7).unwrap(),
                speed: GraceSpeed::Slow,
                on_beat: true,
                dead: true,
                hammer: true,
            })),
        },
        Command::SetNoteEffect {
            at: at(0, 1, 0, 1),
            string,
            effect: NoteEffect::Grace(Some(Grace::before(Fret::new(0).unwrap()))),
        },
        Command::SetNoteEffect {
            at: at(0, 1, 0, 1),
            string,
            effect: NoteEffect::Grace(None),
        },
        Command::SetHeldBend {
            at: at(0, 1, 0, 1),
            string,
            shape: Some(BendShape::up(4).unwrap()),
        },
        Command::SetHeldBend {
            at: at(0, 1, 0, 1),
            string,
            shape: None,
        },
        Command::SetBeatEffect {
            at: at(0, 2, 0, 0),
            effect: BeatEffect::Whammy(Some(
                WhammyShape::new(vec![
                    BendPoint {
                        position: 0,
                        value: 0,
                    },
                    BendPoint {
                        position: 6,
                        value: -4,
                    },
                    BendPoint {
                        position: 12,
                        value: 0,
                    },
                ])
                .unwrap(),
            )),
        },
        Command::SetRepeat {
            measure: MeasureIndex::new(1),
            repeat: Repeat {
                start: true,
                end_repeats: Some(2),
                endings: 1,
            },
        },
        Command::SetDoubleBar {
            measure: MeasureIndex::new(1),
            double_bar: true,
        },
        Command::SetFeel {
            measure: MeasureIndex::new(1),
            feel: Feel::DottedEighth,
        },
        Command::SetFermata {
            measure: MeasureIndex::new(1),
            at: gscore_model::Duration::ZERO,
            fermata: Some(Fermata::VeryLong),
        },
        Command::SetFermata {
            measure: MeasureIndex::new(1),
            at: gscore_model::Duration::new(1, 2).unwrap(),
            fermata: Some(Fermata::Short),
        },
        Command::SetDirections {
            measure: MeasureIndex::new(1),
            directions: vec![Direction::Fine, Direction::DaCapoAlFine],
        },
        // A view's name may hold anything a plain command line could not.
        Command::SetScoreView {
            view: 3,
            name: "Strings & winds = 1, \"tutti\"".to_owned(),
            tracks: TrackStaves::ALL
                .into_iter()
                .zip(0..)
                .map(|(staves, track)| ViewTrack {
                    track: TrackIndex::new(track),
                    staves,
                })
                .collect(),
            hide_empty_staves: true,
        },
        Command::DeleteScoreView { view: 0 },
        Command::SetTrackShortName {
            track: TrackIndex::new(2),
            short_name: "vln. 1".to_owned(),
        },
        Command::SetTrackShortName {
            track: TrackIndex::new(0),
            short_name: String::new(),
        },
        Command::SetTrackVisible {
            track: TrackIndex::new(4),
            visible: true,
        },
        Command::SetMultiVoice { on: true },
        Command::SetClef {
            track: TrackIndex::new(1),
            measure: MeasureIndex::new(2),
            last: None,
            clef: Clef::Tenor,
        },
        Command::SetClef {
            track: TrackIndex::new(0),
            measure: MeasureIndex::new(0),
            last: Some(MeasureIndex::new(3)),
            clef: Clef::Bass,
        },
        Command::SetPickup { pickup: true },
        Command::SetFreeTime {
            measure: MeasureIndex::new(2),
            free_time: true,
        },
        Command::SetSimileMark {
            track: TrackIndex::new(0),
            measure: MeasureIndex::new(1),
            mark: Some(SimileMark::FirstOfDouble),
        },
    ]);
    // Names a plain command line could not hold: empty, spaces, the comment sign, `=`,
    // `%`, line breaks, non-ASCII, and what looks like the encoding's own marker.
    for name in [
        "",
        "Lead guitar #2",
        "a=b c",
        "100% fuzz",
        "two\nlines\ttab",
        "Gitarre – Ü 🎸",
        "%%41",
        "plain",
    ] {
        commands.push(Command::RenameTrack {
            track,
            name: name.to_owned(),
        });
    }
    for text in durations {
        let duration: NoteValue = text.parse().unwrap();
        commands.push(Command::SetDuration {
            at: at(0, 1, 0, 2),
            duration,
        });
        commands.push(Command::InsertBeat {
            at: at(1, 0, 1, 0),
            duration,
        });
    }
    // The app's opaque payload travels byte for byte, including none and odd text.
    for state in [
        None,
        Some(String::new()),
        Some(r#"{"comp_send":96}"#.to_owned()),
        Some("a=b c % ü\n\ttab".to_owned()),
        Some("none".to_owned()),
    ] {
        commands.push(Command::SetTrackSound { track, state });
    }
    // The song's own payload does too.
    for state in [
        None,
        Some(String::new()),
        Some(r#"{"buses":{"reverb":{"level":96}}}"#.to_owned()),
        Some("none".to_owned()),
    ] {
        commands.push(Command::SetSongSound { state });
    }
    for state in [
        None,
        Some(String::new()),
        Some(r#"{"source":"recording.wav","points":[]}"#.to_owned()),
        Some("none".to_owned()),
    ] {
        commands.push(Command::SetSongMedia { state });
    }
    // Palm mutes over bars of every track or one, and over a run of beats (backwards
    // too), with and without a string and fret filter.
    let spot = |measure: usize, beat: usize| BeatSpot {
        measure: MeasureIndex::new(measure),
        beat: BeatIndex::new(beat),
    };
    for (range, filter) in [
        (
            Selection::Measures {
                anchor: MeasureIndex::new(0),
                focus: MeasureIndex::new(7),
                track: None,
            },
            NoteFilter::default(),
        ),
        (
            Selection::Measures {
                anchor: MeasureIndex::new(9),
                focus: MeasureIndex::new(4),
                track: Some(track),
            },
            NoteFilter::new(
                [StringNumber::new(6).unwrap(), StringNumber::new(5).unwrap()],
                0,
                3,
            ),
        ),
        (
            Selection::Beats {
                track,
                staff: StaffIndex::new(1),
                voice: VoiceIndex::new(1),
                anchor: spot(3, 2),
                focus: spot(2, 0),
            },
            NoteFilter::new([], 5, 5),
        ),
        (
            Selection::Measures {
                anchor: MeasureIndex::new(0),
                focus: MeasureIndex::new(3),
                track: Some(track),
            },
            NoteFilter::new([StringNumber::new(6).unwrap()], 0, 0).single_notes(true),
        ),
    ] {
        for on in [true, false] {
            commands.push(Command::SetPalmMutes {
                range,
                filter: filter.clone(),
                on,
            });
            commands.push(Command::SetLetRings {
                range,
                filter: filter.clone(),
                on,
            });
            commands.push(Command::FixBars { range });
            for (by, parts) in [
                (TransposeBy::Steps(2), PassageParts::Both),
                (TransposeBy::Steps(-7), PassageParts::Notes),
                (TransposeBy::Semitones(-3), PassageParts::ChordNames),
            ] {
                commands.push(Command::TransposePassage { range, by, parts });
            }
            let (from, to) = (VoiceIndex::new(1), VoiceIndex::new(3));
            commands.push(Command::SwapVoices { range, from, to });
            commands.push(Command::ClearVoices {
                range,
                voice: on.then_some(from),
            });
            commands.push(Command::MoveToVoice {
                range,
                filter: filter.clone(),
                from,
                to,
            });
            commands.push(Command::Refinger {
                range,
                filter: filter.clone(),
                area: gscore_model::NeckArea {
                    frets: if on { (5, 9) } else { (0, 0) },
                    strings: [2, 1]
                        .into_iter()
                        .filter(|_| on)
                        .map(|string| StringNumber::new(string).unwrap())
                        .collect(),
                },
            });
            for keep_fret in [false, true] {
                commands.push(Command::MoveToString {
                    range,
                    filter: filter.clone(),
                    step: gscore_model::StringStep {
                        higher: on,
                        keep_fret,
                    },
                });
            }
        }
    }
    // Transposing: the song, a track, the notes (whole song and one track) and the switch.
    for semitones in [-12, -5, -1, 1, 7, 12] {
        commands.push(Command::TransposeSong { semitones });
        commands.push(Command::TransposeTrack { track, semitones });
    }
    commands.push(Command::TransposeNotes {
        track: None,
        semitones: 12,
    });
    commands.push(Command::TransposeNotes {
        track: Some(track),
        semitones: -7,
    });
    commands.push(Command::TransposeTunings {
        track: None,
        semitones: -1,
    });
    commands.push(Command::TransposeTunings {
        track: Some(track),
        semitones: 2,
    });
    for active in [true, false] {
        commands.push(Command::SetTransposeActive { active });
    }
    for semitones in [-12, -3, 0, 5, 12] {
        commands.push(Command::SetTransposition { semitones });
    }
    // Guitar Pro's design mode: a bar's width (song-wide and one staff's own) and a moved
    // beat column, back to its natural place included.
    for (track, staff, percent) in [
        (None, 0, Some(150)),
        (Some(track), 0, Some(25)),
        (Some(track), 1, Some(400)),
        (Some(track), 0, None),
        (None, 0, None),
    ] {
        commands.push(Command::SetMeasureScale {
            track,
            staff: StaffIndex::new(staff),
            measure: MeasureIndex::new(4),
            percent,
        });
    }
    // An offset of zero is the natural place: the model keeps it as none.
    for offset in [None, Some(1), Some(-400), Some(400)] {
        commands.push(Command::SetBeatSpacing {
            at: at(1, 3, 0, 2),
            offset,
        });
    }
    for (id, string, place) in [
        ("hammer", Some(3), Some((-120, -250, StaffLine::TabTop))),
        ("slide", Some(1), None),
        ("text", None, Some((0, 30_000, StaffLine::NotationBottom))),
    ] {
        commands.push(Command::MoveMark {
            at: at(1, 3, 0, 2),
            mark: BeatMark {
                kind: BeatMark::kind_of(id).unwrap(),
                string: string.map(|string| StringNumber::new(string).unwrap()),
            },
            place: place.map_or(MarkMove::Back(TrackStaves::TAB_ONLY), |(x, y, line)| {
                MarkMove::To(MarkPlace {
                    x,
                    y,
                    line,
                    staves: TrackStaves::NOTATION_AND_TAB,
                    ends: MarkEnds::default(),
                })
            }),
        });
    }
    commands.push(Command::MoveMark {
        at: at(1, 3, 0, 2),
        mark: BeatMark {
            kind: gscore_model::MarkKind::PalmMute,
            string: None,
        },
        place: MarkMove::To(MarkPlace {
            x: 0,
            y: 250,
            line: StaffLine::TabBottom,
            staves: TrackStaves::TAB_ONLY,
            ends: MarkEnds {
                start: (0, 0),
                end: (-120, 35),
            },
        }),
    });
    commands.push(Command::MoveMark {
        at: at(1, 3, 0, 2),
        mark: BeatMark {
            kind: gscore_model::MarkKind::Dynamic,
            string: None,
        },
        place: MarkMove::BackEverywhere,
    });
    // Every command id is covered.
    commands.push(Command::AddTrackSound {
        track,
        name: "Clean".to_owned(),
        program: Some(27),
        path: Some("Stringed/Clean".to_owned()),
    });
    commands.push(Command::RenameTrackSound {
        track,
        sound: 2,
        name: "Lead".to_owned(),
    });
    commands.push(Command::SetTrackSoundProgram {
        track,
        sound: 2,
        program: 30,
    });
    commands.push(Command::MoveTrackSound {
        track,
        sound: 2,
        to: 1,
    });
    commands.push(Command::DeleteTrackSound { track, sound: 2 });
    commands.push(Command::SetSoundSwitch {
        track,
        measure: MeasureIndex::new(1),
        position: 500,
        sound: 2,
        value: Some("Stringed/Lead".to_owned()),
    });
    commands.push(Command::SetMidiPoint {
        track,
        measure: MeasureIndex::new(1),
        position: 500,
        messages: vec![
            gscore_model::MidiMessage::new(1, gscore_model::MidiAction::Control(0, 1)),
            gscore_model::MidiMessage::new(1, gscore_model::MidiAction::Program(12)),
        ],
    });
    commands.push(Command::RemoveMidiPoint {
        track,
        measure: MeasureIndex::new(1),
        position: 500,
    });
    commands.push(Command::RemoveSoundSwitch {
        track,
        measure: MeasureIndex::new(1),
        position: 500,
    });
    commands.push(Command::SetMixPoint {
        track,
        measure: MeasureIndex::new(1),
        position: 500,
        target: gscore_model::MixTarget::Pan,
        value: 20,
        gradual: true,
    });
    let (measure, position) = (MeasureIndex::new(2), 250);
    commands.push(Command::SetMasterPoint {
        measure,
        position,
        target: gscore_model::MixTarget::Volume,
        value: 90,
        gradual: true,
    });
    commands.push(Command::SwitchMasterPoints {
        target: gscore_model::MixTarget::Volume,
        on: false,
    });
    commands.push(Command::RemoveMasterPoint {
        measure,
        position,
        target: gscore_model::MixTarget::Pan,
    });
    commands.push(Command::SetTempoPoint {
        measure,
        position,
        tempo: 97,
        gradual: true,
    });
    commands.push(Command::SetTempoLabel {
        measure,
        position,
        label: "poco rit.".to_owned(),
        hidden: true,
    });
    commands.push(Command::RemoveTempoPoint { measure, position });
    commands.push(Command::SwitchMixPoints {
        track,
        target: gscore_model::MixTarget::Pan,
        on: false,
    });
    commands.push(Command::RemoveMixPoint {
        track,
        measure: MeasureIndex::new(1),
        position: 500,
        target: gscore_model::MixTarget::Volume,
    });
    commands.push(Command::SetPedal {
        track,
        measure: MeasureIndex::new(1),
        position: 250,
        to: MeasureIndex::new(2),
        to_position: 500,
        on: true,
    });
    for info in crate::COMMANDS {
        assert!(
            commands.iter().any(|c| c.info().id == info.id),
            "{} has no round-trip case",
            info.id
        );
    }
    for command in commands {
        let line = command.to_line();
        assert!(!line.contains('\n'), "one line: {line}");
        assert_eq!(parse_line(&line).unwrap(), Some(command.clone()), "{line}");
        // A recorded entry keeps whether it was merged into the step before.
        for merged in [false, true] {
            let entry = crate::Recorded {
                command: command.clone(),
                merged,
            };
            assert_eq!(
                crate::Recorded::parse(&entry.to_line()).unwrap(),
                Some(entry),
                "{line}"
            );
        }
    }
    // Hand-written names stay as written; a broken escape is an error, not a guess.
    assert_eq!(
        parse_line("rename_track name=Bass%20VI").unwrap(),
        Some(Command::RenameTrack {
            track: TrackIndex::new(0),
            name: "Bass%20VI".to_owned()
        })
    );
    assert!(
        parse_line("rename_track name=%%%4").is_err(),
        "an incomplete escape"
    );
    assert!(parse_line("rename_track name=%%%FF").is_err(), "not UTF-8");
}

fn typed(line: &str, selection: Option<Selection>) -> Result<String, ParseError> {
    let cursor = Cursor {
        track: TrackIndex::new(1),
        staff: StaffIndex::new(0),
        measure: MeasureIndex::new(4),
        voice: VoiceIndex::new(0),
        beat: BeatIndex::new(2),
        string: 3,
    };
    parse_line_at(line, cursor, selection).map(|command| command.unwrap().to_line())
}

#[test]
fn a_line_typed_at_the_cursor_needs_no_places_and_no_names() {
    for (short, full) in [
        (
            "set_fret 12",
            "set_fret track=2 measure=5 voice=1 beat=3 string=3 fret=12",
        ),
        (
            "set_fret 12 string=1 measure=9",
            "set_fret track=2 measure=9 voice=1 beat=3 string=1 fret=12",
        ),
        (
            "set_note_effect vibrato wide",
            "set_note_effect track=2 measure=5 voice=1 beat=3 string=3 effect=vibrato value=wide",
        ),
        (
            "set_time_signature 7/8",
            "set_time_signature measure=5 numerator=7 denominator=8",
        ),
        ("delete_measure", "delete_measure measure=5"),
        ("delete_measure 7", "delete_measure measure=7"),
        ("set_track_capo 2", "set_track_capo track=2 capo=2"),
        (
            "set_track_written_pitch -2",
            "set_track_written_pitch track=2 semitones=-2 octave=0",
        ),
        ("concert_tone true", "set_concert_tone on=true"),
        ("transpose_notes 2 track=all", "transpose_notes semitones=2"),
        (
            "set_double_bar off",
            "set_double_bar measure=5 double_bar=false",
        ),
    ] {
        let full = parse_line(full).unwrap().unwrap().to_line();
        assert_eq!(typed(short, None).unwrap(), full, "{short}");
    }
    let Ok(Some(Command::SetSection { title, .. })) = parse_line_at(
        "set_section title=Verse 2 a=b",
        Cursor::start(TrackIndex::new(0)),
        None,
    ) else {
        panic!("a title may have spaces");
    };
    assert_eq!(title, "Verse 2 a=b");
}

#[test]
fn a_range_typed_at_the_cursor_is_the_selection() {
    let selection = Selection::Measures {
        anchor: MeasureIndex::new(7),
        focus: MeasureIndex::new(5),
        track: Some(TrackIndex::new(1)),
    };
    let palm = |line: &str| parse_line(line).unwrap().unwrap().to_line();
    assert_eq!(
        typed("set_palm_mutes on=true", Some(selection)).unwrap(),
        palm("set_palm_mutes track=2 from=6 to=8 on=true")
    );
    assert_eq!(
        typed("set_palm_mutes on=true from=3 track=all", None).unwrap(),
        palm("set_palm_mutes from=3 to=3 on=true")
    );
}

#[test]
fn a_line_typed_at_the_cursor_says_what_is_wrong() {
    assert!(matches!(
        typed("set_fret", None),
        Err(ParseError::MissingParameter {
            parameter: "fret",
            ..
        })
    ));
    assert!(matches!(
        typed("set_fret 3 loud=1", None),
        Err(ParseError::BadValue { .. })
    ));
    assert!(matches!(
        typed("set_fret loud=1", None),
        Err(ParseError::UnknownParameter { .. })
    ));
    assert!(matches!(
        typed("set_beat_rest now", None),
        Err(ParseError::Syntax { .. })
    ));
}
