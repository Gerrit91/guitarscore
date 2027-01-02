//! GuitarScore regression tests for GPIF elements that a save used to lose or that made a
//! file impossible to open (see docs/guitarpro.md): a `<Name>` between staff properties,
//! empty channel elements, a fractional note string, the bar's octave sign, placeholder
//! beats, unresolved chord references, stem directions, timers, MIDI settings and a pickup
//! bar.

use crate::io::Song;
use crate::io::gpif::{Gpif, MidiConnection};
use crate::io::gpif_import::SongGpifOps;

fn read(xml: &str) -> Gpif {
    quick_xml::de::from_str(xml).expect("test GPIF parses")
}

#[test]
fn a_name_between_properties_does_not_break_the_staff() {
    // Guitar Pro 8 writes `<Name>` before a last `<Property>`; the derived list used to
    // report a duplicate `Property` field and the whole file could not be opened.
    let xml = "<Properties>\
        <Property name=\"CapoFret\"><Fret>0</Fret></Property>\
        <Name><![CDATA[Standard]]></Name>\
        <Property name=\"TuningFlat\"><Enable /></Property></Properties>";
    let wrapper: crate::io::gpif::StaffPropertiesWrapper =
        quick_xml::de::from_str(xml).expect("staff properties parse");
    assert_eq!(wrapper.properties.len(), 2);
    assert_eq!(wrapper.name.as_deref(), Some("Standard"));
}

#[test]
fn an_empty_channel_element_is_no_channel() {
    let connection: MidiConnection = quick_xml::de::from_str(
        "<MidiConnection><Port>0</Port><PrimaryChannel/><SecondaryChannel/></MidiConnection>",
    )
    .expect("empty channel elements parse");
    assert_eq!(connection.port, Some(0));
    assert_eq!(connection.primary_channel, None);
    assert_eq!(connection.secondary_channel, None);
}

#[test]
fn a_fractional_note_string_is_truncated() {
    let property: crate::io::gpif::Property =
        quick_xml::de::from_str("<Property name=\"String\"><String>-2.5</String></Property>")
            .expect("fractional string parses");
    assert_eq!(property.string, Some(-2));
    let empty: crate::io::gpif::Property =
        quick_xml::de::from_str("<Property name=\"String\"><String/></Property>")
            .expect("empty string parses");
    assert_eq!(empty.string, None);
}

fn fidelity_xml() -> &'static str {
    "<GPIF><Score><Title>Fidelity</Title></Score>\
        <MasterTrack><Anacrusis /><Tracks>0</Tracks></MasterTrack>\
        <Tracks><Track id=\"0\"><Name>Guitar</Name>\
        <MIDISettings><Port>2</Port><PrimaryChannel>3</PrimaryChannel>\
        <SecondaryChannel>4</SecondaryChannel><ForeOneChannelPerString>false</ForeOneChannelPerString>\
        </MIDISettings>\
        <Staves><Staff><Properties>\
        <Property name=\"CapoFret\"><Fret>0</Fret></Property>\
        <Name><![CDATA[Standard]]></Name>\
        <Property name=\"Tuning\"><Pitches>40 45 50 55 59 64</Pitches></Property>\
        </Properties></Staff></Staves></Track></Tracks>\
        <MasterBars><MasterBar><Time>4/4</Time><Bars>0</Bars></MasterBar></MasterBars>\
        <Bars><Bar id=\"0\"><Clef>G2</Clef><Ottavia>8va</Ottavia><Voices>0 -1 -1 -1</Voices></Bar></Bars>\
        <Voices><Voice id=\"0\"><Beats>0</Beats></Voice></Voices>\
        <Beats><Beat id=\"0\"><Notes>0</Notes><Dynamic>MF</Dynamic>\
        <PlaceHolder /><Chord>0</Chord><Timer>1</Timer>\
        <TransposedPitchStemOrientation>Downward</TransposedPitchStemOrientation>\
        <TransposedPitchStemOrientationUserDefined />\
        <UserTransposedPitchStemOrientation>Upward</UserTransposedPitchStemOrientation>\
        <ConcertPitchStemOrientation>Undefined</ConcertPitchStemOrientation>\
        <Rhythm ref=\"0\"/></Beat></Beats>\
        <Notes><Note id=\"0\"><Properties>\
        <Property name=\"Fret\"><Fret>5</Fret></Property>\
        <Property name=\"String\"><String>0</String></Property>\
        </Properties></Note></Notes>\
        <Rhythms><Rhythm id=\"0\"><NoteValue>4</NoteValue></Rhythm></Rhythms></GPIF>"
}

/// Reads the GPIF through a `.gp` archive, as a real file is read (which is where the
/// elements kept verbatim are captured).
fn read_through_archive(xml: &str) -> Song {
    use std::io::Write as _;

    let mut archive = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    archive
        .start_file("Content/score.gpif", options)
        .expect("start");
    archive.write_all(xml.as_bytes()).expect("write");
    let bytes = archive.finish().expect("finish").into_inner();
    let mut song = Song::default();
    song.read_gp(&bytes).expect("read the archive");
    song
}

#[test]
fn kept_gpif_elements_survive_a_save() {
    let song = read_through_archive(fidelity_xml());
    let bytes = song.write_gp().expect("write");
    let reread = crate::io::gpx::read_gp_with_audio(&bytes)
        .expect("read the written file")
        .0;

    assert!(reread.master_track.anacrusis.is_some(), "pickup bar");
    assert_eq!(
        reread.bars.bars[0].ottavia.as_deref(),
        Some("8va"),
        "the bar's octave sign"
    );
    let beat = &reread.beats.beats[0];
    assert!(beat.placeholder.is_some(), "placeholder beat");
    assert_eq!(beat.timer.as_deref(), Some("1"), "timer");
    assert_eq!(beat.chord.as_deref(), Some("0"), "unresolved chord");
    assert_eq!(
        beat.transposed_stem_orientation.as_deref(),
        Some("Downward"),
        "stem direction"
    );
    assert!(beat.transposed_stem_orientation_user_defined.is_some());
    assert_eq!(
        beat.user_transposed_stem_orientation.as_deref(),
        Some("Upward")
    );
    assert_eq!(beat.concert_stem_orientation.as_deref(), Some("Undefined"));
    let track = &reread.tracks.tracks[0];
    let settings = track
        .midi_settings
        .as_ref()
        .expect("MIDI settings are written back");
    assert_eq!(settings.port, Some(2));
    assert_eq!(settings.primary_channel, Some(3));
    assert_eq!(settings.secondary_channel, Some(4));

    // And the song reads the same values back.
    let mut again = Song::default();
    again.read_gp(&bytes).expect("reread the song");
    assert!(again.anacrusis);
    assert_eq!(
        again.tracks[0].measures[0].clef_ottava.as_deref(),
        Some("8va")
    );
    assert!(
        again.tracks[0].measures[0].voices[0].beats[0]
            .kept
            .placeholder
    );
}

#[test]
fn the_backing_track_audio_is_written_back() {
    let mut song = Song::default();
    song.read_gpif(&read(fidelity_xml()));
    song.backing_track_audio = Some(vec![1, 2, 3, 4]);
    song.backing_track_audio_path = Some("Content/Assets/track.ogg".to_owned());
    let bytes = song.write_gp().expect("write");
    let reread = crate::io::gpx::read_gp_with_audio(&bytes).expect("read the written file");
    let (path, audio) = reread.1.expect("the audio asset is in the archive");
    assert_eq!(path, "Content/Assets/track.ogg");
    assert_eq!(audio, vec![1, 2, 3, 4]);
}

#[test]
fn backing_track_sync_settings_are_read_and_kept() {
    let xml = fidelity_xml().replace(
        "</GPIF>",
        "<BackingTrack><Enabled>false</Enabled><FramePadding>-22050</FramePadding></BackingTrack></GPIF>",
    );
    let song = read_through_archive(&xml);
    assert_eq!(song.backing_track_enabled, Some(false));
    assert_eq!(song.backing_track_frame_padding, -22_050);

    let bytes = song.write_gp().expect("write");
    let mut again = Song::default();
    again.read_gp(&bytes).expect("reread");
    assert_eq!(again.backing_track_enabled, Some(false));
    assert_eq!(again.backing_track_frame_padding, -22_050);
}

#[test]
fn a_hostile_asset_path_is_not_written() {
    let mut song = Song::default();
    song.read_gpif(&read(fidelity_xml()));
    song.backing_track_audio = Some(vec![1]);
    song.backing_track_audio_path = Some("Content/Assets/../../evil".to_owned());
    let bytes = song.write_gp().expect("write");
    assert!(
        crate::io::gpx::read_gp_with_audio(&bytes)
            .expect("read")
            .1
            .is_none()
    );
}

#[test]
fn an_unknown_element_among_properties_is_passed_over() {
    // The order-tolerant reader must not refuse a file for a child it does not know (the
    // derived reader it replaced ignored such children).
    let xml = "<Properties>\
        <Property name=\"CapoFret\"><Fret>2</Fret></Property>\
        <Future version=\"9\"><Deep><Deeper>1</Deeper></Deep></Future>\
        <Name><![CDATA[Drop D]]></Name>\
        <Property name=\"TuningFlat\"><Enable /></Property></Properties>";
    let wrapper: crate::io::gpif::StaffPropertiesWrapper =
        quick_xml::de::from_str(xml).expect("properties with an unknown child parse");
    assert_eq!(wrapper.properties.len(), 2);
    assert_eq!(wrapper.name.as_deref(), Some("Drop D"));
}

/// The fidelity score with a four-point bend on its note and a four-point whammy on its
/// beat, as a GP3-5 file brings them, written as GPIF by our own save.
fn shapes_written() -> String {
    use crate::io::gpif_export::SongGpifExportOps as _;
    use crate::model::{BendEffect, BendPoint, BendType};
    let point = |position, value| BendPoint {
        position,
        value,
        vibrato: false,
    };
    let mut song = read_through_archive(fidelity_xml());
    let beat = &mut song.tracks[0].measures[0].voices[0].beats[0];
    beat.notes[0].effect.bend = Some(BendEffect {
        kind: BendType::BendRelease,
        points: vec![point(0, 0), point(3, 4), point(6, 4), point(12, 0)],
        ..BendEffect::default()
    });
    beat.effect.tremolo_bar = Some(BendEffect {
        kind: BendType::Dip,
        points: vec![point(0, 0), point(4, -2), point(8, -4), point(12, 0)],
        ..BendEffect::default()
    });
    song.write_gpif_xml().expect("write")
}

#[test]
fn a_many_point_bend_and_whammy_survive_our_own_save() {
    let song = read_through_archive(&shapes_written());
    let beat = &song.tracks[0].measures[0].voices[0].beats[0];
    let bend = beat.notes[0].effect.bend.as_ref().expect("the bend");
    assert_eq!(bend.points.len(), 4, "all four points, not GPIF's three");
    let whammy = beat.effect.tremolo_bar.as_ref().expect("the whammy");
    assert_eq!(whammy.points.len(), 4);
}

#[test]
fn a_bend_or_whammy_changed_in_guitar_pro_wins_over_our_copy() {
    // Guitar Pro may keep properties it does not know; when the user then changes the bend
    // there, its three points no longer match the ones our copy was written beside.
    let edited = shapes_written()
        .replacen(
            "<Property name=\"BendDestinationValue\"><Float>0.000000</Float>",
            "<Property name=\"BendDestinationValue\"><Float>50.000000</Float>",
            1,
        )
        .replacen(
            "destinationValue=\"0.000000\"",
            "destinationValue=\"-50.000000\"",
            1,
        );
    assert_ne!(edited, shapes_written(), "the test edits the file");
    let song = read_through_archive(&edited);
    let beat = &song.tracks[0].measures[0].voices[0].beats[0];
    let bend = beat.notes[0].effect.bend.as_ref().expect("the bend");
    assert_eq!(
        bend.points.last().map(|point| point.value),
        Some(2),
        "Guitar Pro's bend, ending a semitone up"
    );
    let whammy = beat.effect.tremolo_bar.as_ref().expect("the whammy");
    assert_eq!(whammy.points.last().map(|point| point.value), Some(-2));
}

#[test]
fn an_edited_tempo_change_inside_a_bar_is_saved_with_its_edit() {
    // Two tempo changes inside a 4/4 bar of quarter rests: one where the third beat starts
    // (half way), one where no beat starts. The first goes on its beat and is the song's
    // from then on; only the second is kept with its exact position.
    use crate::io::gpif_export::SongGpifExportOps as _;
    let xml = "<GPIF><Score><Title>Tempi</Title></Score>\
        <MasterTrack><Tracks>0</Tracks><Automations>\
        <Automation><Type>Tempo</Type><Bar>0</Bar><Position>0</Position><Value>120 2</Value></Automation>\
        <Automation><Type>Tempo</Type><Bar>0</Bar><Position>0.5</Position><Value>90 2</Value></Automation>\
        <Automation><Type>Tempo</Type><Bar>0</Bar><Position>0.6</Position><Value>80 2</Value></Automation>\
        </Automations></MasterTrack>\
        <Tracks><Track id=\"0\"><Name>Guitar</Name><Staves><Staff><Properties>\
        <Property name=\"Tuning\"><Pitches>40 45 50 55 59 64</Pitches></Property>\
        </Properties></Staff></Staves></Track></Tracks>\
        <MasterBars><MasterBar><Time>4/4</Time><Bars>0</Bars></MasterBar></MasterBars>\
        <Bars><Bar id=\"0\"><Clef>G2</Clef><Voices>0 -1 -1 -1</Voices></Bar></Bars>\
        <Voices><Voice id=\"0\"><Beats>0 1 2 3</Beats></Voice></Voices>\
        <Beats><Beat id=\"0\"><Rhythm ref=\"0\"/></Beat><Beat id=\"1\"><Rhythm ref=\"0\"/></Beat>\
        <Beat id=\"2\"><Rhythm ref=\"0\"/></Beat><Beat id=\"3\"><Rhythm ref=\"0\"/></Beat></Beats>\
        <Notes></Notes><Rhythms><Rhythm id=\"0\"><NoteValue>Quarter</NoteValue></Rhythm></Rhythms></GPIF>";
    let mut song = read_through_archive(xml);
    assert_eq!(
        song.measure_headers[0].mid_tempos,
        vec![(0.6, 80, false)],
        "only the change no beat takes is kept verbatim"
    );
    let beat = &mut song.tracks[0].measures[0].voices[0].beats[2];
    let tempo = beat
        .effect
        .mix_table_change
        .as_mut()
        .and_then(|mix| mix.tempo.as_mut())
        .expect("the change on the third beat");
    assert_eq!(tempo.value, 90);
    tempo.value = 100;
    let written = song.write_gpif_xml().expect("write");
    assert!(
        written.contains("<Value>100 2</Value>"),
        "the edit is saved"
    );
    assert!(
        !written.contains("<Value>90 2</Value>"),
        "the old value is not"
    );
    assert!(
        written.contains("<Value>80 2</Value>"),
        "the kept change is written back"
    );
}

#[test]
fn a_midi_number_beyond_i32_leaves_the_note_readable() {
    // Guitar Pro 7.6 writes 2^31 as a note's MIDI number when it has none; the whole file
    // could not be opened.
    let properties: crate::io::gpif::NoteProperties = quick_xml::de::from_str(
        "<Properties>\
            <Property name=\"Fret\"><Fret>2</Fret></Property>\
            <Property name=\"Midi\"><Number>2147483648</Number></Property>\
            <Property name=\"String\"><String>3</String></Property></Properties>",
    )
    .expect("the note's properties parse");
    assert_eq!(properties.properties.len(), 3);
    assert_eq!(properties.properties[0].fret, Some(2));
    assert_eq!(properties.properties[1].number, None);
}

/// A tempo that counts another note than a quarter is played in quarters and written back
/// as it was, on the first bar, on a beat and on a later bar; an edited one counts quarters.
#[test]
fn a_tempo_keeps_the_note_it_counts() {
    use crate::io::gpif_export::SongGpifExportOps as _;
    let tempo = |bar: u8, at: &str, value: &str| {
        format!(
            "<Automation><Type>Tempo</Type><Bar>{bar}</Bar><Position>{at}</Position>\
             <Value>{value}</Value></Automation>"
        )
    };
    let tempos = [
        tempo(0, "0", "80 3"),
        tempo(0, "0.5", "200 1"),
        tempo(1, "0", "60.5 4"),
    ]
    .concat();
    let xml = format!(
        "<GPIF><Score><Title>Tempi</Title></Score>\
        <MasterTrack><Tracks>0</Tracks><Automations>{tempos}</Automations></MasterTrack>\
        <Tracks><Track id=\"0\"><Name>Guitar</Name><Staves><Staff><Properties>\
        <Property name=\"Tuning\"><Pitches>40 45 50 55 59 64</Pitches></Property>\
        </Properties></Staff></Staves></Track></Tracks>\
        <MasterBars><MasterBar><Time>2/4</Time><Bars>0</Bars></MasterBar>\
        <MasterBar><Time>2/4</Time><Bars>0</Bars></MasterBar></MasterBars>\
        <Bars><Bar id=\"0\"><Clef>G2</Clef><Voices>0 -1 -1 -1</Voices></Bar></Bars>\
        <Voices><Voice id=\"0\"><Beats>0 1</Beats></Voice></Voices>\
        <Beats><Beat id=\"0\"><Rhythm ref=\"0\"/></Beat>\
        <Beat id=\"1\"><Rhythm ref=\"0\"/></Beat></Beats><Notes></Notes>\
        <Rhythms><Rhythm id=\"0\"><NoteValue>Quarter</NoteValue></Rhythm></Rhythms></GPIF>"
    );
    let mut song = read_through_archive(&xml);
    let played: Vec<i32> = song
        .tempo_points()
        .iter()
        .map(|point| point.tempo)
        .collect();
    assert_eq!(played, [120, 100, 121]);
    let written = song.write_gpif_xml().unwrap();
    for value in ["80 3", "200 1", "60.5 4"] {
        let value = format!("<Value>{value}</Value>");
        assert_eq!(written.matches(&value).count(), 1, "{value}");
    }
    song.measure_headers[1].tempo = 90;
    let written = song.write_gpif_xml().unwrap();
    assert!(written.contains("<Value>90 2</Value>") && !written.contains("60.5"));
}

/// Two settings of a track that GP5 has too.
#[test]
fn let_ring_throughout_and_brush_survive_a_save() {
    use crate::model::{Measure, MeasureHeader, Song, Track};
    let track = Track {
        measures: vec![Measure::default()],
        ..Track::default()
    };
    let mut song = Song {
        measure_headers: vec![MeasureHeader::default()],
        channels: vec![Default::default(); 64],
        tracks: vec![track; 2],
        ..Song::default()
    };
    song.tracks[0].settings.auto_let_ring = true;
    song.tracks[0].settings.auto_brush = true;
    let check = |read: &Song| {
        let set = |track: &Track| (track.settings.auto_let_ring, track.settings.auto_brush);
        assert_eq!(set(&read.tracks[0]), (true, true));
        assert_eq!(set(&read.tracks[1]), (false, false));
    };
    let mut gp7 = Song::default();
    gp7.read_gp(&song.write_gp().unwrap()).unwrap();
    check(&gp7);
    // And once more, from what was read, and to GP5.
    let mut again = Song::default();
    again.read_gp(&gp7.write_gp().unwrap()).unwrap();
    check(&again);
    let mut gp5 = Song::default();
    gp5.read_gp5(&gp7.write((5, 1, 0), None).unwrap()).unwrap();
    check(&gp5);
}

/// How GP7 spells a transposed key stays while the bar has the key it was read with.
#[test]
fn a_keys_spelling_survives_a_save() {
    use crate::model::{Measure, MeasureHeader, Song, Track};
    let mut song = Song {
        measure_headers: vec![MeasureHeader::default(); 3],
        channels: vec![Default::default(); 64],
        tracks: vec![Track {
            measures: vec![Measure::default(); 3],
            ..Track::default()
        }],
        ..Song::default()
    };
    song.measure_headers[0].key_as_sharps = Some((0, false));
    song.measure_headers[1].key_as_sharps = Some((0, true));
    // Read with another key than the bar has now.
    song.measure_headers[2].key_as_sharps = Some((3, true));
    let mut gp7 = Song::default();
    gp7.read_gp(&song.write_gp().unwrap()).unwrap();
    let headers = gp7.measure_headers.iter();
    let spelled: Vec<_> = headers.map(|header| header.key_as_sharps).collect();
    assert_eq!(spelled, [Some((0, false)), Some((0, true)), None]);
}

/// Guitar Pro counts a diagram's frets from its base fret, and says what of it is shown.
#[test]
fn a_diagram_up_the_neck_has_its_frets() {
    use crate::model::{ChordDiagram, Measure, MeasureHeader, Song, Track};
    let item = |attributes: &str, frets: &str| {
        format!(
            "<Property name=\"DiagramCollection\"><Items><Item id=\"0\" name=\"D\">\
             <Diagram stringCount=\"6\" fretCount=\"5\" {attributes}>{frets}\
             <Property name=\"ShowName\" type=\"bool\" value=\"true\"/>\
             <Property name=\"ShowDiagram\" type=\"bool\" value=\"false\"/></Diagram></Item>\
             </Items></Property>"
        )
    };
    let read = |library: &str| -> ChordDiagram {
        let property: crate::io::gpif::Property = quick_xml::de::from_str(library).unwrap();
        let item = property.items.unwrap().items.remove(0);
        let diagram = item.diagram.unwrap();
        let (base_fret, frets) = super::diagram_frets(&diagram);
        ChordDiagram {
            base_fret,
            frets,
            ..ChordDiagram::default()
        }
    };
    let frets = "<Fret string=\"0\" fret=\"0\"/><Fret string=\"4\" fret=\"3\"/>";
    let own = read(&item("baseFret=\"4\" barsStates=\"1 1 1 1 1\"", frets));
    assert_eq!((own.base_fret, own.frets), (5, vec![(0, 0), (4, 7)]));
    // At the nut both are the same.
    let nut = read(&item("baseFret=\"0\" barsStates=\"1 1 1 1 1\"", frets));
    assert_eq!((nut.base_fret, nut.frets), (0, vec![(0, 0), (4, 3)]));
    // As GuitarScore wrote them once: the first fret shown, and frets from the nut.
    let older = "<Fret string=\"3\" fret=\"5\"/><Fret string=\"4\" fret=\"7\"/>";
    let older = read(&item("baseFret=\"5\"", older));
    assert_eq!((older.base_fret, older.frets), (5, vec![(3, 5), (4, 7)]));

    let raised = ChordDiagram {
        name: "D".to_owned(),
        string_count: 6,
        fret_count: 5,
        base_fret: 5,
        frets: vec![(0, 0), (4, 7), (5, 5)],
        hide_grid: true,
        ..ChordDiagram::default()
    };
    // One that holds a fret below the first it shows starts there.
    let low = ChordDiagram {
        name: "E".to_owned(),
        frets: vec![(0, 3), (1, 6)],
        hide_grid: false,
        hide_name: true,
        ..raised.clone()
    };
    for (diagram, first) in [(raised, 5), (low, 3)] {
        let mut song = Song {
            measure_headers: vec![MeasureHeader::default()],
            channels: vec![Default::default(); 64],
            tracks: vec![Track {
                measures: vec![Measure::default()],
                ..Track::default()
            }],
            ..Song::default()
        };
        let beat = crate::model::Beat {
            chord_diagram: Some(diagram.clone()),
            ..Default::default()
        };
        let voice = crate::model::Voice {
            beats: vec![beat],
            ..Default::default()
        };
        song.tracks[0].measures[0].voices = vec![voice];
        let mut again = Song::default();
        again.read_gp(&song.write_gp().unwrap()).unwrap();
        let read = &again.tracks[0].measures[0].voices[0].beats[0].chord_diagram;
        let expected = ChordDiagram {
            base_fret: first,
            ..diagram
        };
        assert_eq!(read.as_ref(), Some(&expected));
    }
}

#[test]
fn a_new_backing_track_is_written_where_guitar_pro_8_reads_it() {
    let mut song = Song::default();
    song.read_gpif(&read(fidelity_xml()));
    let track = crate::NewBackingTrack {
        audio: vec![1, 2, 3],
        name: "take ]]> 1.mp3".to_owned(),
        extension: "MP3".to_owned(),
        enabled: true,
        muted: false,
        soloed: true,
        frame_padding: -22_050,
    };
    song.set_backing_track(track.clone());
    let bytes = song.write_gp().expect("write");
    let mut again = Song::default();
    again.read_gp(&bytes).expect("reread");
    assert_eq!(again.backing_track_audio.as_deref(), Some(&[1, 2, 3][..]));
    assert_eq!(
        again.backing_track_audio_path,
        song.backing_track_audio_path
    );
    let path = again
        .backing_track_audio_path
        .as_deref()
        .unwrap_or_default();
    let name = path.strip_prefix("Content/Assets/").expect("an asset");
    assert!(name.len() == 40 && name.ends_with(".mp3"), "{name}");
    assert_eq!(again.backing_track_enabled, Some(true));
    assert_eq!(again.backing_track_frame_padding, -22_050);
    // Guitar Pro 8's order: the backing track right after the master track, then the
    // audio tracks.
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(&bytes)).expect("a zip");
    let mut gpif = String::new();
    let _ = std::io::Read::read_to_string(
        &mut archive.by_name("Content/score.gpif").expect("the score"),
        &mut gpif,
    )
    .expect("text");
    let at = |name: &str| gpif.find(name).unwrap_or_else(|| panic!("no {name}"));
    assert_eq!(
        at("</MasterTrack>") + "</MasterTrack>".len(),
        at("<BackingTrack>")
    );
    assert!(at("</BackingTrack>") < at("<AudioTracks"));
    assert!(gpif.contains("<PlaybackState>Solo</PlaybackState>"));
    assert!(gpif.contains("<![CDATA[take  1.mp3]]>"));
    // An extension that is none cannot lead out of the folder.
    song.set_backing_track(crate::NewBackingTrack {
        extension: "../x".to_owned(),
        ..track
    });
    let path = song.backing_track_audio_path.as_deref().unwrap_or_default();
    assert!(!path.contains(".."), "{path}");
    song.remove_backing_track();
    let bytes = song.write_gp().expect("write");
    let mut again = Song::default();
    again.read_gp(&bytes).expect("reread");
    assert!(again.backing_track_audio.is_none() && again.gpif_assets.is_none());
}
