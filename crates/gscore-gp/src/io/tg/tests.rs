//! GuitarScore regression tests for the TuxGuitar reader (synthetic files only; the real
//! ones in TuxGuitar's repository are LGPL and are not committed here).

#![allow(clippy::unwrap_used)]

use std::io::Write as _;

use crate::io::Song;
use crate::model::*;

const VERSION: &str = "TuxGuitar_file_format 2.0";

fn zip_with(xml: &str, version: &str, extra: bool) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    zip.start_file("version.txt", options).unwrap();
    zip.write_all(version.as_bytes()).unwrap();
    zip.start_file("content.xml", options).unwrap();
    zip.write_all(xml.as_bytes()).unwrap();
    if extra {
        zip.start_file("unexpected", options).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn content(song: &str) -> String {
    format!(
        "<TuxGuitarFile><TGVersion major=\"2\" minor=\"0\" revision=\"0\"/><TGSong>\
         <name>TG Song</name><artist>TG Artist</artist><album>TG Album</album>\
         <author>TG Author</author><copyright>TG Copyright</copyright>\
         <writer>TG Writer</writer><transcriber>TG Transcriber</transcriber>\
         <comments>line one\nline two</comments>\
         <TGChannel><id>1</id><bank>128</bank><program>0</program><volume>127</volume>\
         <balance>64</balance><name>Drums</name></TGChannel>\
         <TGChannel><id>2</id><bank>0</bank><program>25</program><volume>100</volume>\
         <balance>60</balance><name>Guitar</name></TGChannel>\
         <TGMeasureHeader><timeSignature numerator=\"4\" denominator=\"4\"/>\
         <tempo>90</tempo><repeatOpen/><repeatClose>2</repeatClose></TGMeasureHeader>\
         <TGMeasureHeader><timeSignature numerator=\"3\" denominator=\"4\"/>\
         <tempo base=\"8\">120</tempo><marker R=\"255\" G=\"128\" B=\"0\">Chorus</marker>\
         <tripletFeel>eighth</tripletFeel><lineBreak/></TGMeasureHeader>\
         {song}</TGSong></TuxGuitarFile>"
    )
}

fn guitar_track() -> &'static str {
    "<TGTrack maxFret=\"24\"><name>Guitar</name><channelId>2</channelId>\
     <offset>2</offset><color B=\"0\" G=\"255\" R=\"0\"/>\
     <TGString>64</TGString><TGString>59</TGString><TGString>55</TGString>\
     <TGString>50</TGString><TGString>45</TGString><TGString>40</TGString>\
     <TGLyric from=\"1\">la la</TGLyric>\
     <TGMeasure><clef>treble</clef><keySignature>1</keySignature>\
     <TGBeat><preciseStart>2882880</preciseStart>\
     <stroke direction=\"down\" value=\"8\"/>\
     <chord><name>C</name><firstFret>1</firstFret><string>0</string><string>1</string>\
     <string>2</string><string>0</string><string>3</string><string/></chord>\
     <voice empty=\"false\">\
     <duration value=\"8\" dotted=\"dotted\"><divisionType enters=\"3\" times=\"2\"/></duration>\
     <note string=\"2\" value=\"5\" velocity=\"110\"><vibrato/><palmMute/>\
     <bend><point position=\"0\" value=\"0\"/><point position=\"6\" value=\"4\"/>\
     <point position=\"12\" value=\"4\"/></bend>\
     <trill fret=\"7\" duration=\"32\"/></note>\
     <note string=\"1\" value=\"0\" velocity=\"95\"><slide/><hammer/><grace fret=\"3\" \
     duration=\"16\" dynamic=\"80\" transition=\"hammer\" onBeat=\"true\"/>\
     <tremoloBar><point position=\"0\" value=\"0\"/><point position=\"6\" value=\"6\"/>\
     <point position=\"12\" value=\"0\"/></tremoloBar></note>\
     <note string=\"6\" value=\"3\"><fadeIn/><letRing/><harmonic type=\"artificial\" \
     data=\"12\"/></note>\
     </voice><voice empty=\"true\"><duration value=\"4\"/></voice></TGBeat></TGMeasure>\
     <TGMeasure><TGBeat><voice empty=\"true\"><duration value=\"1\"/></voice></TGBeat>\
     </TGMeasure></TGTrack>"
}

fn read_song(xml: &str) -> Song {
    let bytes = zip_with(xml, VERSION, false);
    let mut song = Song::default();
    song.read_tg(&bytes).unwrap();
    song
}

#[test]
fn reads_the_song_headers_tracks_and_measures() {
    let song = read_song(&content(guitar_track()));
    assert_eq!(song.name, "TG Song");
    assert_eq!(song.artist, "TG Artist");
    assert_eq!(song.album, "TG Album");
    assert_eq!(song.author, "TG Author");
    assert_eq!(song.copyright, "TG Copyright");
    assert_eq!(song.writer, "TG Writer");
    assert_eq!(song.transcriber, "TG Transcriber");
    assert_eq!(song.comments, "line one\nline two");
    assert_eq!(song.tempo, 90);

    // Channels and their drums.
    assert_eq!(song.channels.len(), 2);
    assert_eq!(song.channels[0].bank, 128);
    assert_eq!(song.channels[1].instrument, 25);

    // Measure headers: the signature and tempo carry on; repeats are jumps back.
    assert_eq!(song.measure_headers.len(), 2);
    assert_eq!(song.measure_headers[0].time_signature.numerator, 4);
    assert!(song.measure_headers[0].repeat_open);
    assert_eq!(song.measure_headers[0].repeat_close, 1);
    assert_eq!(song.measure_headers[1].time_signature.numerator, 3);
    // 120 eighth notes a minute are 60 quarters.
    assert_eq!(song.measure_headers[1].tempo, 60);
    assert_eq!(song.measure_headers[1].triplet_feel, TripletFeel::Eighth);
    let marker = song.measure_headers[1].marker.as_ref().unwrap();
    assert_eq!(marker.title, "Chorus");
    assert_eq!(marker.color, 0x00_FF_80_00);

    // One track, its tuning as written (string 1 is the highest), capo and color.
    assert_eq!(song.tracks.len(), 1);
    let track = &song.tracks[0];
    assert_eq!(track.name, "Guitar");
    assert_eq!(track.channel_index, 1);
    assert_eq!(track.offset, 2);
    assert_eq!(track.color, 0x00_00_FF_00);
    assert_eq!(track.strings.len(), 6);
    assert_eq!(track.strings[0], (1, 64));
    assert_eq!(track.strings[5], (6, 40));
    assert!(!track.percussion_track);
    assert_eq!(track.measures.len(), 2);
    assert_eq!(track.measures[0].clef, MeasureClef::Treble);
    assert_eq!(track.measures[0].key_signature.key, 1);
    assert_eq!(track.measures[1].line_break, LineBreak::Break);
    // Lyrics are kept on the track and in the song.
    assert_eq!(track.gpif_lyrics, vec![(0, 1, "la la".to_owned())]);
    assert_eq!(song.lyrics.lines, vec![(0, 1, "la la".to_owned())]);
}

#[test]
fn reads_notes_chords_and_their_effects() {
    let song = read_song(&content(guitar_track()));
    let measure = &song.tracks[0].measures[0];
    assert_eq!(measure.voices.len(), 2);
    let beat = &measure.voices[0].beats[0];
    assert_eq!(beat.status, BeatStatus::Normal);
    assert_eq!(beat.duration.value, 8);
    assert!(beat.duration.dotted);
    assert_eq!(beat.duration.tuplet_enters, 3);
    assert_eq!(beat.duration.tuplet_times, 2);
    assert_eq!(beat.effect.stroke.direction, BeatStrokeDirection::Down);
    assert_eq!(beat.text, "");
    let chord = beat.chord_diagram.as_ref().unwrap();
    assert_eq!(chord.name, "C");
    assert_eq!(chord.base_fret, 1);
    assert_eq!(chord.frets.len(), 6);
    // TG lists the highest string first; the model's string 0 is the lowest.
    assert_eq!(chord.frets[0], (5, 0));
    // The last TG string is empty, which is a muted string in the model.
    assert_eq!(chord.frets[5], (0, -1));

    let vibrato = &beat.notes[0];
    assert_eq!((vibrato.string, vibrato.value), (2, 5));
    assert_eq!(vibrato.velocity, 110);
    assert!(vibrato.effect.vibrato);
    assert!(vibrato.effect.palm_mute);
    let bend = vibrato.effect.bend.as_ref().unwrap();
    assert_eq!(bend.kind, BendType::Bend);
    assert_eq!(
        bend.points.iter().map(|p| p.value).collect::<Vec<_>>(),
        [0, 4, 4]
    );
    let trill = vibrato.effect.trill.as_ref().unwrap();
    assert_eq!(trill.fret, 7);
    assert_eq!(trill.duration.value, 32);

    let slide = &beat.notes[1];
    assert_eq!(slide.effect.slides, [SlideType::ShiftSlideTo]);
    assert!(slide.effect.hammer);
    let grace = slide.effect.grace.as_ref().unwrap();
    assert_eq!(grace.fret, 3);
    assert_eq!(grace.velocity, 80);
    assert!(grace.is_on_beat);
    assert_eq!(grace.transition, GraceEffectTransition::Hammer);
    let whammy = beat.effect.tremolo_bar.as_ref().unwrap();
    assert_eq!(
        whammy.points.iter().map(|p| p.value).collect::<Vec<_>>(),
        [0, 12, 0]
    );

    let harmonic = &beat.notes[2];
    assert!(beat.effect.fade_in);
    assert!(harmonic.effect.let_ring);
    let harmonic = harmonic.effect.harmonic.as_ref().unwrap();
    assert_eq!(harmonic.kind, HarmonicType::Artificial);
    assert_eq!(harmonic.fret, Some(12));

    // The second voice is an empty beat with its own length.
    assert_eq!(measure.voices[1].beats.len(), 1);
    assert_eq!(measure.voices[1].beats[0].status, BeatStatus::Rest);
    assert_eq!(measure.voices[1].beats[0].duration.value, 4);
}

#[test]
fn percussion_channels_mark_their_tracks() {
    let xml = content(
        "<TGTrack><name>Drums</name><channelId>1</channelId><TGString>47</TGString>\
         <TGMeasure><TGBeat><voice empty=\"true\"><duration value=\"4\"/></voice>\
         </TGBeat></TGMeasure></TGTrack>",
    );
    let song = read_song(&xml);
    assert!(song.tracks[0].percussion_track);
}

#[test]
fn a_raw_content_xml_is_read() {
    let xml = content(guitar_track());
    let mut song = Song::default();
    song.read_tg(xml.as_bytes()).unwrap();
    assert_eq!(song.name, "TG Song");
    assert_eq!(song.tracks.len(), 1);
}

#[test]
fn incompatible_or_malformed_files_are_errors_not_panics() {
    let xml = content(guitar_track());
    // Another major version.
    for version in [
        "TuxGuitar_file_format 3.0",
        "TuxGuitar_file_format 1.0",
        "not a version",
        "",
    ] {
        let bytes = zip_with(&xml, version, false);
        let mut song = Song::default();
        assert!(song.read_tg(&bytes).is_err(), "{version:?}");
    }
    // An extra archive entry (TuxGuitar's own invalid-content files).
    let bytes = zip_with(&xml, VERSION, true);
    let mut song = Song::default();
    assert!(song.read_tg(&bytes).is_err());
    // A valid archive whose XML is not a TuxGuitar file.
    let bytes = zip_with("<DummyNode/>", VERSION, false);
    let mut song = Song::default();
    assert!(song.read_tg(&bytes).is_err());
    // Garbage, truncated archives and arbitrary bytes.
    for bytes in [
        &b""[..],
        b"PK\x03\x04",
        b"PK\x03\x04garbage",
        b"<?xml version=\"1.0\"?><TuxGuitarFile><TGSong>",
        b"not a TuxGuitar file",
    ] {
        let mut song = Song::default();
        assert!(song.read_tg(bytes).is_err(), "{bytes:?}");
    }
}

#[test]
fn a_compatible_minor_version_is_read() {
    let xml = content(guitar_track());
    let bytes = zip_with(&xml, "TuxGuitar_file_format 2.1", false);
    let mut song = Song::default();
    song.read_tg(&bytes).unwrap();
    assert_eq!(song.tracks.len(), 1);
}
