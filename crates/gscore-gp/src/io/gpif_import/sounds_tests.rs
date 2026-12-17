//! Guitar Pro's own RSE sound choice (`<Sounds>` and `<AudioEngineState>`) survives a
//! load-save cycle. GuitarScore does not edit these parts yet, so they are kept verbatim.

use crate::io::Song;
use crate::io::gpif_export::SongGpifExportOps;

/// A Guitar Pro 7 file with RSE sounds, embedded at build time (the crate does no file IO).
const STAFF: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../testdata/basic/staff.gp"
));

fn staff() -> Song {
    let mut song = Song::default();
    song.read_gp(STAFF).expect("reads");
    song
}

/// The verbatim elements of every track, in order.
fn kept(song: &Song) -> Vec<(Option<String>, Option<String>, Option<String>)> {
    song.tracks
        .iter()
        .map(|track| {
            (
                track.gpif_sounds.clone(),
                track.gpif_audio_engine.clone(),
                track.gpif_channel_strip.clone(),
            )
        })
        .collect()
}

#[test]
fn guitar_pro_7_sounds_are_read() {
    let song = staff();
    let sounds: Vec<&str> = song
        .tracks
        .iter()
        .filter_map(|track| track.gpif_sounds.as_deref())
        .collect();
    assert!(!sounds.is_empty(), "the file has an RSE sound");
    assert!(
        sounds
            .iter()
            .any(|sounds| sounds.contains("Stringed/Electric Guitars")),
        "{sounds:?}"
    );
    // The whole element, including the parts GuitarScore does not understand.
    assert!(
        sounds
            .iter()
            .any(|sounds| sounds.contains("<SoundbankPatch>"))
    );
    assert!(
        song.tracks
            .iter()
            .any(|track| track.gpif_audio_engine.as_deref()
                == Some("<AudioEngineState>RSE</AudioEngineState>"))
    );
}

#[test]
fn a_sounds_element_with_a_label_of_its_own_is_kept_whole() {
    let mut song = staff();
    let own = "<Sounds><Sound><Name>Drum Kit</Name>\
        <Label><![CDATA[Drum Kit]]></Label><Path>Drums/Drums/Drumkit</Path>\
        <Role>User</Role><MIDI><LSB>0</LSB><MSB>0</MSB><Program>0</Program></MIDI>\
        <RSE><SoundbankPatch>Drumkit-Master</SoundbankPatch></RSE></Sound></Sounds>";
    let Some(track) = song.tracks.first_mut() else {
        panic!("the file has a track");
    };
    track.gpif_sounds = Some(own.to_owned());
    track.sound_entries.clear();
    track.percussion_track = true;
    let bytes = song.write_gp().expect("writes");
    let mut back = Song::default();
    back.read_gp(&bytes).expect("reads back");
    let kept = back
        .tracks
        .first()
        .and_then(|track| track.gpif_sounds.as_deref());
    assert_eq!(kept, Some(own), "the file's own sound is not regenerated");
    let xml = back.write_gpif_xml().expect("writes the XML");
    assert!(!xml.contains("000 Drum Kit"), "its own label is kept");
}

#[test]
fn guitar_pro_7_sounds_survive_saving() {
    let song = staff();
    let before = kept(&song);
    let bytes = song.write_gp().expect("writes");
    let mut back = Song::default();
    back.read_gp(&bytes).expect("reads back");
    assert_eq!(kept(&back), before);
    // The written XML holds the element exactly once per track that had one.
    let xml = back.write_gpif_xml().expect("writes the XML");
    let expected = before
        .iter()
        .filter(|(sounds, _, _)| sounds.is_some())
        .count();
    assert_eq!(xml.matches("<Sounds>").count(), expected);
    // Every track's whole channel strip survives, not only its volume and pan.
    for (_, _, strip) in &before {
        if let Some(strip) = strip {
            assert!(xml.contains(strip), "{strip} missing");
        }
    }
    assert_eq!(
        before
            .iter()
            .filter(|(_, _, strip)| strip.is_some())
            .count(),
        before.len(),
        "every GP7 track has a channel strip"
    );
}
