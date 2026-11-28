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
