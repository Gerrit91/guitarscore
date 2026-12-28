//! Writing a song as MusicXML 4.0 (`score-partwise`), which other notation programs read.
//!
//! Every track is a part. A track shown as notation and tablature becomes two staves with the
//! same notes, as MusicXML's own guitar examples and other programs write it; strings and
//! frets are on the tab staff. A guitar's pitches are the ones that sound; its clef says that it
//! is written an octave higher. A transposing instrument's are the ones written for it, with
//! `<transpose>` beside them.
//!
//! What MusicXML has no sign for is left out: rhythm slashes, page layout, tones, automation
//! of volume and pan, and media.

mod bar;
mod beams;
mod harmony;
mod links;
mod note;
mod timing;
mod xml;

use std::collections::BTreeSet;

use gscore_model::{
    InstrumentKind, ModelError, PageSetup, Song, TrackIndex, TrackView, drum_key, drum_name,
};

use crate::error::IoError;
use bar::{Bars, Staff};
use links::StaffLinks;
use timing::Divisions;
use xml::Xml;

const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
    <!DOCTYPE score-partwise PUBLIC \"-//Recordare//DTD MusicXML 4.0 Partwise//EN\" \
    \"http://www.musicxml.org/dtds/partwise.dtd\">\n";

/// The song as a MusicXML file (`.musicxml`), with every track.
pub fn export_musicxml(song: &Song) -> Result<Vec<u8>, IoError> {
    if song.track_count() == 0 || song.measure_count() == 0 {
        return Err(IoError::UnsupportedFormat(
            "a song without tracks or bars has no score to write".to_owned(),
        ));
    }
    let mut song = song.clone();
    // Older files keep the words by bar; they are written by beat.
    song.synchronize_lyrics();
    // Each part as its instrument reads it, whatever the page shows: that says both.
    let written = PageSetup {
        concert_tone: false,
        standard_reading: false,
        ..song.page_setup()
    };
    let _ = song.set_page_setup(written).map_err(IoError::InvalidSong)?;
    write(&song).map_err(IoError::InvalidSong)
}

fn write(song: &Song) -> Result<Vec<u8>, ModelError> {
    let mut xml = Xml::default();
    xml.raw(HEAD);
    xml.open("score-partwise", &[("version", &"4.0")]);
    titles(&mut xml, song);
    xml.open("part-list", &[]);
    for track in song.tracks() {
        part_head(&mut xml, song, &track);
    }
    xml.close();
    let divisions = Divisions::of(song)?;
    for track in song.tracks() {
        let part = track.index().get().saturating_add(1);
        xml.open("part", &[("id", &format!("P{part}"))]);
        let views: Vec<TrackView<'_>> = track.all_staves().map(|staff| staff.view()).collect();
        let links: Vec<StaffLinks> = views
            .iter()
            .map(|view| StaffLinks::read(song, view))
            .collect::<Result<_, ModelError>>()?;
        let staves = staves(&views, &links)?;
        Bars::new(song, divisions, part, &staves).write(&mut xml)?;
        xml.close();
    }
    Ok(xml.finish().into_bytes())
}

/// How far a part's instrument sounds from the notes in the file: semitones and octaves. A
/// guitar's octave is in its clef.
fn transposition(view: &TrackView<'_>) -> (i32, i32) {
    let (chromatic, octave) = view.notation_transposition();
    if view.is_percussion() {
        (0, 0)
    } else if view.instrument_kind() == InstrumentKind::Strings {
        (chromatic, octave.saturating_add(1))
    } else {
        (chromatic, octave)
    }
}

/// The staves a part is written on: each staff's notation, its tab below.
fn staves<'a>(
    views: &'a [TrackView<'a>],
    links: &'a [StaffLinks],
) -> Result<Vec<Staff<'a>>, ModelError> {
    let mut staves = Vec::new();
    for (view, links) in views.iter().zip(links) {
        let shown = view.staves();
        let tuning = view.tuning()?.filter(|_| !view.is_percussion());
        let tab = tuning.filter(|_| shown.tablature());
        let notation = tab.is_none() || shown.notation() || shown.slash();
        let strings = view.instrument_kind() == InstrumentKind::Strings;
        if notation {
            staves.push(Staff {
                view,
                links,
                tuning: None,
                strings: strings && tab.is_none(),
                first: true,
            });
        }
        if tab.is_some() {
            staves.push(Staff {
                view,
                links,
                tuning: tab,
                strings: true,
                first: !notation,
            });
        }
    }
    Ok(staves)
}

fn titles(xml: &mut Xml, song: &Song) {
    if !song.album().is_empty() {
        xml.open("work", &[]);
        xml.leaf("work-title", song.album());
        xml.close();
    }
    if !song.title().is_empty() {
        xml.leaf("movement-title", song.title());
    }
    xml.open("identification", &[]);
    let creators = [
        ("composer", song.composer()),
        ("lyricist", song.lyricist()),
        ("artist", song.artist()),
        ("transcriber", song.tab_author()),
    ];
    for (kind, name) in creators.iter().filter(|(_, name)| !name.is_empty()) {
        xml.leaf_with("creator", &[("type", kind)], name);
    }
    if !song.copyright().is_empty() {
        xml.leaf("rights", song.copyright());
    }
    xml.open("encoding", &[]);
    xml.leaf("software", "GuitarScore");
    xml.close();
    if !song.subtitle().is_empty() {
        xml.open("miscellaneous", &[]);
        xml.leaf_with(
            "miscellaneous-field",
            &[("name", &"subtitle")],
            song.subtitle(),
        );
        xml.close();
    }
    xml.close();
}

/// A part's name and how it sounds. A drum kit has an instrument for each drum it plays.
fn part_head(xml: &mut Xml, song: &Song, track: &TrackView<'_>) {
    let index = track.index();
    let part = index.get().saturating_add(1);
    let id = format!("P{part}");
    xml.open("score-part", &[("id", &id)]);
    xml.leaf("part-name", track.name());
    if !track.short_name().is_empty() {
        xml.leaf("part-abbreviation", track.short_name());
    }
    let sound = song.track_sound(index);
    // Percent, and degrees to the left and right.
    let volume = sound.map_or(80.0, |sound| f64::from(sound.volume) / 1.27);
    let pan = sound.map_or(0.0, |sound| (f64::from(sound.pan) - 64.0) / 64.0 * 90.0);
    // Precise enough for MIDI's 128 steps.
    let (volume, pan) = (
        (volume * 10.0).round() / 10.0,
        pan.round().clamp(-90.0, 90.0),
    );
    let program = sound.map_or(1, |sound| u16::from(sound.program).saturating_add(1));
    if track.is_percussion() {
        let drums = drums(track);
        for key in &drums {
            xml.open("score-instrument", &[("id", &note::drum_id(part, *key))]);
            xml.leaf("instrument-name", drum_name(*key));
            xml.close();
        }
        for key in &drums {
            xml.open("midi-instrument", &[("id", &note::drum_id(part, *key))]);
            xml.leaf("midi-channel", 10);
            xml.leaf("midi-program", program);
            xml.leaf("midi-unpitched", u16::from(*key).saturating_add(1));
            xml.leaf("volume", volume);
            xml.leaf("pan", pan);
            xml.close();
        }
    } else {
        let instrument = format!("{id}-I1");
        xml.open("score-instrument", &[("id", &instrument)]);
        xml.leaf(
            "instrument-name",
            track.instrument_name().unwrap_or(track.name()),
        );
        xml.close();
        xml.open("midi-instrument", &[("id", &instrument)]);
        xml.leaf("midi-channel", channel(index));
        xml.leaf("midi-program", program);
        xml.leaf("volume", volume);
        xml.leaf("pan", pan);
        xml.close();
    }
    xml.close();
}

/// The MIDI channel of a track, from 1: one each while they last, never the drums' 10.
fn channel(track: TrackIndex) -> usize {
    let channel = track.get().checked_rem(15).unwrap_or(0);
    channel.saturating_add(if channel < 9 { 1 } else { 2 })
}

/// The General MIDI keys a drum track plays.
fn drums(track: &TrackView<'_>) -> BTreeSet<u8> {
    let mut keys = BTreeSet::new();
    for staff in track.all_staves() {
        for bar in staff.measures() {
            for beat in bar.voices().flat_map(|voice| voice.beats()) {
                for note in beat.notes() {
                    let grace = note.grace().map(|grace| grace.fret);
                    let own = note.fret().ok();
                    keys.extend(own.into_iter().chain(grace).map(|key| drum_key(key.get())));
                }
            }
        }
    }
    keys
}
