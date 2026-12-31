//! Repeat counts between GPIF (plays) and the model (repeats).

use super::SongGpifExportOps;
use crate::io::Song;

/// A plain repeat (one jump back) is `count="2"` in GPIF, which counts plays; reading
/// it back gives one repeat again. Both directions used to pass the number through,
/// so GP7 repeats played once too often and GP5 <-> GP7 conversion shifted the count.
#[test]
fn repeat_counts_convert_between_repeats_and_plays() {
    let mut song = Song::default();
    song.tracks.push(Default::default());
    for index in 0..2 {
        let header = crate::model::MeasureHeader {
            number: index + 1,
            ..Default::default()
        };
        song.measure_headers.push(header);
        song.tracks[0].measures.push(crate::model::Measure {
            header_index: usize::from(index),
            ..Default::default()
        });
    }
    song.measure_headers[0].repeat_open = true;
    song.measure_headers[1].repeat_close = 1;

    let xml = song.write_gpif_xml().expect("written");
    assert!(xml.contains("end=\"true\" count=\"2\""), "{xml}");

    let bytes = song.write_gp().expect("written");
    let mut reread = Song::default();
    reread.read_gp(&bytes).expect("read back");
    assert!(reread.measure_headers[0].repeat_open);
    assert_eq!(reread.measure_headers[1].repeat_close, 1);
}

/// Every feel survives a GP7 round trip through GPIF's `<TripletFeel>`.
#[test]
fn feels_round_trip_through_gpif() {
    let mut song = Song::default();
    song.tracks.push(Default::default());
    let feels = [
        crate::model::TripletFeel::DottedEighth,
        crate::model::TripletFeel::Eighth,
        crate::model::TripletFeel::ScottishSixteenth,
        crate::model::TripletFeel::None,
    ];
    for index in 0..4 {
        let header = crate::model::MeasureHeader {
            number: index + 1,
            ..Default::default()
        };
        song.measure_headers.push(header);
        song.tracks[0].measures.push(crate::model::Measure {
            header_index: usize::from(index),
            ..Default::default()
        });
    }
    for (header, feel) in song.measure_headers.iter_mut().zip(&feels) {
        header.triplet_feel = feel.clone();
    }

    let xml = song.write_gpif_xml().expect("written");
    assert!(
        xml.contains("<TripletFeel>Dotted8th</TripletFeel>"),
        "{xml}"
    );
    assert!(
        xml.contains("<TripletFeel>Triplet8th</TripletFeel>"),
        "{xml}"
    );
    assert_eq!(
        xml.matches("<TripletFeel>").count(),
        3,
        "straight writes none"
    );

    let bytes = song.write_gp().expect("written");
    let mut reread = Song::default();
    reread.read_gp(&bytes).expect("read back");
    let reread_feels: Vec<_> = reread
        .measure_headers
        .iter()
        .map(|header| header.triplet_feel.clone())
        .collect();
    assert_eq!(reread_feels, feels);
}

/// A song of `count` empty 4/4 measures on one track.
fn empty_song(count: u16) -> Song {
    let mut song = Song::default();
    song.tracks.push(Default::default());
    for (index, number) in (0..count).zip(1..) {
        song.measure_headers.push(crate::model::MeasureHeader {
            number,
            ..Default::default()
        });
        song.tracks[0].measures.push(crate::model::Measure {
            header_index: usize::from(index),
            ..Default::default()
        });
    }
    song
}

/// A bar may hold several navigation signs; codas, segnos and fine are `<Target>`s and
/// D.C./D.S./to coda `<Jump>`s. Every sign used to be written as a jump, and only one sign
/// per bar was kept (two targets made the file fail to open).
#[test]
fn several_directions_in_one_bar_round_trip_through_gpif() {
    use crate::model::DirectionSign as D;
    let mut song = empty_song(3);
    song.measure_headers[0].directions = vec![D::Segno, D::Coda];
    song.measure_headers[1].directions = vec![D::Fine, D::DaCoda];
    song.measure_headers[2].directions = vec![D::DaSegnoAlCoda];

    let xml = song.write_gpif_xml().expect("written");
    assert!(
        xml.contains("<Directions><Target>Segno</Target><Target>Coda</Target></Directions>"),
        "{xml}"
    );
    assert!(
        xml.contains("<Directions><Target>Fine</Target><Jump>DaCoda</Jump></Directions>"),
        "{xml}"
    );

    let bytes = song.write_gp().expect("written");
    let mut reread = Song::default();
    reread.read_gp(&bytes).expect("read back");
    let read: Vec<_> = reread
        .measure_headers
        .iter()
        .map(|header| header.directions.clone())
        .collect();
    assert_eq!(
        read,
        [
            vec![D::Segno, D::Coda],
            vec![D::Fine, D::DaCoda],
            vec![D::DaSegnoAlCoda]
        ]
    );
}

/// GP5 stores where each sign is; two signs at one measure are both read back.
#[test]
fn several_directions_in_one_measure_round_trip_through_gp5() {
    use crate::model::DirectionSign as D;
    let mut song = empty_song(2);
    song.measure_headers[1].directions = vec![D::Segno, D::Fine, D::DaCapoAlFine];
    let bytes = song.write((5, 1, 0), None).expect("written");
    let mut reread = Song::default();
    reread.read_gp5(&bytes).expect("read back");
    assert!(reread.measure_headers[0].directions.is_empty());
    assert_eq!(
        reread.measure_headers[1].directions,
        [D::Segno, D::Fine, D::DaCapoAlFine]
    );
}

/// The first beat of the first track.
fn first_beat(song: &mut Song) -> &mut crate::model::Beat {
    song.tracks[0].measures[0].voices[0]
        .beats
        .first_mut()
        .expect("a beat")
}

/// What a beat holds that nothing uses yet (hairpin, wah, variation, a held or flat
/// whammy, a rasgueado's pattern, a golpe, a slash, a barre) and a section's letter survive a GP7 round trip.
#[test]
fn kept_beat_elements_and_section_letters_round_trip_through_gpif() {
    let mut song = Song::default();
    song.read_gp(include_bytes!(
        "../../../../../testdata/basic/note_lengths.gp"
    ))
    .expect("read");
    let kept = crate::model::GpifBeatKept {
        hairpin: Some("Crescendo".to_owned()),
        wah: Some("Open".to_owned()),
        variation: Some("2".to_owned()),
        whammy_extend: true,
        flat_whammy: true,
        rasgueado: Some("amii_1".to_owned()),
        rest_dynamic: None,
        golpe: Some("Thumb".to_owned()),
        slashed: true,
        barre_fret: Some(5),
        barre_string: Some(1),
        ..Default::default()
    };
    first_beat(&mut song).kept = kept.clone();
    first_beat(&mut song).effect.has_rasgueado = true;
    song.measure_headers[0].marker = Some(crate::model::Marker {
        title: "Intro".to_owned(),
        letter: Some("A".to_owned()),
        ..Default::default()
    });

    let bytes = song.write_gp().expect("written");
    let mut reread = Song::default();
    reread.read_gp(&bytes).expect("read back");
    assert_eq!(first_beat(&mut reread).kept, kept);
    let marker = reread.measure_headers[0]
        .marker
        .clone()
        .expect("the section");
    assert_eq!(
        (marker.title.as_str(), marker.letter.as_deref()),
        ("Intro", Some("A"))
    );
}

/// A tempo change inside a bar (a written ritardando) survives a GP7 round trip on its
/// beat, and one at a bar's very end becomes the next bar's tempo.
#[test]
fn tempo_changes_inside_a_bar_round_trip_through_gpif() {
    use crate::io::gpif_import::tempo::{beat_tempo, mid_bar_tempos};
    let mut song = Song::default();
    song.read_gp(include_bytes!(
        "../../../../../testdata/basic/note_lengths.gp"
    ))
    .expect("read");
    // The second bar holds several beats: the second one changes the tempo.
    let beats = &mut song.tracks[0].measures[1].voices[0].beats;
    assert!(beats.len() > 1, "the bar has several beats");
    beats[1].effect.mix_table_change = Some(crate::model::MixTableChange {
        tempo: Some(crate::model::MixTableItem {
            value: 93,
            ..Default::default()
        }),
        ..Default::default()
    });
    let written = mid_bar_tempos(&song);
    assert_eq!(written.len(), 1, "{written:?}");

    let bytes = song.write_gp().expect("written");
    let mut reread = Song::default();
    reread.read_gp(&bytes).expect("read back");
    let beats = &reread.tracks[0].measures[1].voices[0].beats;
    assert_eq!(beat_tempo(&beats[1]), Some(93));
    assert_eq!(beat_tempo(&beats[0]), None);
    assert_eq!(mid_bar_tempos(&reread), written);
}

/// Typed lyrics on a track that is not the song's lyric track (backing vocals) survive a
/// GP7 round trip on that track.
#[test]
fn other_tracks_typed_lyrics_round_trip_through_gpif() {
    let mut song = Song::default();
    song.read_gp(include_bytes!(
        "../../../../../testdata/basic/multi_staff.gp"
    ))
    .expect("read");
    song.lyrics.track_choice = 0;
    song.lyrics.lines = vec![(0, 1, "la la".to_owned())];
    song.tracks[1].gpif_lyrics = vec![(0, 3, "oh oh".to_owned()), (1, 5, "yeah".to_owned())];

    let bytes = song.write_gp().expect("written");
    let mut reread = Song::default();
    reread.read_gp(&bytes).expect("read back");
    assert_eq!(reread.lyrics.track_choice, 0);
    assert_eq!(reread.lyrics.lines, vec![(0, 1, "la la".to_owned())]);
    assert_eq!(reread.tracks[1].gpif_lyrics, song.tracks[1].gpif_lyrics);
}

/// A track's sound changing during the song (Guitar Pro's `Sound` automations) survives a
/// GP7 round trip on its bar, and the bar-0 sound every file writes is kept as well (as a
/// switch to the track's own sound, which it names).
#[test]
fn track_sound_changes_round_trip_through_gpif() {
    use crate::model::SoundChange;
    let mut song = Song::default();
    song.read_gp(include_bytes!(
        "../../../../../testdata/basic/note_lengths.gp"
    ))
    .expect("read");
    let opening = &song.tracks[0].measures[0].sound_switches;
    assert_eq!(
        opening
            .iter()
            .map(|switch| (switch.position, switch.sound))
            .collect::<Vec<_>>(),
        vec![(0.0, 0)],
        "the file starts with its own sound"
    );
    song.tracks[0].measures[1].sound_changes = vec![SoundChange {
        position: 0.5,
        value: "Stringed/Electric Guitars/Clean Guitar;Clean;Factory".to_owned(),
    }];

    let bytes = song.write_gp().expect("written");
    let mut reread = Song::default();
    reread.read_gp(&bytes).expect("read back");
    assert_eq!(
        reread.tracks[0].measures[0].sound_switches,
        song.tracks[0].measures[0].sound_switches
    );
    assert_eq!(
        reread.tracks[0].measures[1].sound_changes,
        song.tracks[0].measures[1].sound_changes
    );
}

/// A track's sounds and the switches between them survive a GP7 round trip.
#[test]
fn track_sounds_and_switches_round_trip_through_gpif() {
    use crate::model::{SoundEntry, SoundSwitch};
    let mut song = Song::default();
    song.read_gp(include_bytes!(
        "../../../../../testdata/basic/note_lengths.gp"
    ))
    .expect("read");
    // As Guitar Pro writes them: `<Path>` is the bare path, a `Sound` automation names
    // the sound as `path;name;role`. Two sounds may share a path.
    let distortion = "Stringed/Electric Guitars/Distortion Guitar";
    song.tracks[0].sound_entries = vec![
        SoundEntry {
            name: "Clean".to_owned(),
            path: distortion.to_owned(),
            role: Some("Factory".to_owned()),
            program: Some(27),
            ..SoundEntry::default()
        },
        SoundEntry {
            name: "Rhythm".to_owned(),
            path: distortion.to_owned(),
            role: Some("Factory".to_owned()),
            program: Some(30),
            ..SoundEntry::default()
        },
    ];
    song.tracks[0].measures[1].sound_switches = vec![SoundSwitch {
        position: 0.5,
        sound: 1,
        value: Some(format!("{distortion};Rhythm;Factory")),
    }];

    let bytes = song.write_gp().expect("written");
    let mut reread = Song::default();
    reread.read_gp(&bytes).expect("read back");
    assert_eq!(reread.tracks[0].sound_entries, song.tracks[0].sound_entries);
    assert_eq!(
        reread.tracks[0].measures[1].sound_switches,
        song.tracks[0].measures[1].sound_switches
    );
    // A switch is written once: not also kept as a raw change that a save repeats.
    assert!(reread.tracks[0].measures[1].sound_changes.is_empty());
    // Deleting it and saving again leaves it out.
    reread.tracks[0].measures[1].sound_switches.clear();
    let bytes = reread.write_gp().expect("written again");
    let mut third = Song::default();
    third.read_gp(&bytes).expect("read again");
    assert!(third.tracks[0].measures[1].sound_switches.is_empty());
    assert!(third.tracks[0].measures[1].sound_changes.is_empty());
}

/// Guitar Pro's own files name a switch's sound as `path;name;role`: reading one finds the
/// sound it names.
#[test]
fn a_guitar_pro_sound_automation_names_its_sound_by_path_and_name() {
    use crate::model::{SoundEntry, sound_of_automation};
    let path = "Stringed/Electric Guitars/Distortion Guitar";
    let entries = [
        SoundEntry {
            name: "Distortion".to_owned(),
            path: path.to_owned(),
            role: Some("Factory".to_owned()),
            program: Some(30),
            ..SoundEntry::default()
        },
        SoundEntry {
            name: "Rhythm".to_owned(),
            path: path.to_owned(),
            role: Some("Factory".to_owned()),
            program: Some(30),
            ..SoundEntry::default()
        },
    ];
    assert_eq!(
        sound_of_automation(&entries, &format!("{path};Rhythm;Factory")),
        Some(1)
    );
    assert_eq!(
        sound_of_automation(&entries, &format!("{path};Distortion;Factory")),
        Some(0)
    );
    // A sound with a path is never named by its program alone.
    assert_eq!(sound_of_automation(&entries, "Midi/30"), None);
    let added = SoundEntry {
        name: "Lead".to_owned(),
        program: Some(29),
        ..SoundEntry::default()
    };
    let with_added = [entries[0].clone(), added];
    assert_eq!(sound_of_automation(&with_added, "Midi/29"), Some(1));
    assert_eq!(
        entries[1].automation_value(),
        format!("{path};Rhythm;Factory")
    );
}

/// A sound added in GuitarScore has no path and often the first one's program: the change
/// to it was written as `Midi/<program>`, which named nothing once the file was read.
#[test]
fn a_change_to_an_added_sound_round_trips_and_is_found_in_older_saves() {
    use crate::model::{SoundEntry, SoundSwitch, sound_of_automation};
    let mut song = Song::default();
    song.read_gp(include_bytes!(
        "../../../../../testdata/basic/note_lengths.gp"
    ))
    .expect("read");
    let program = song.tracks[0].sound_entries[0].program;
    song.tracks[0].sound_entries.push(SoundEntry {
        name: "Lead".to_owned(),
        program,
        ..SoundEntry::default()
    });
    song.tracks[0].measures[1].sound_switches = vec![SoundSwitch {
        position: 0.5,
        sound: 1,
        value: None,
    }];
    let mut reread = Song::default();
    reread
        .read_gp(&song.write_gp().expect("written"))
        .expect("read back");
    let track = &reread.tracks[0];
    let switches = &track.measures[1].sound_switches;
    assert_eq!(switches.len(), 1);
    assert_eq!((switches[0].position, switches[0].sound), (0.5, 1));
    assert!(track.measures[1].sound_changes.is_empty());

    let old = format!("Midi/{}", program.expect("a program"));
    let mut entries = track.sound_entries.clone();
    assert_eq!(sound_of_automation(&entries, &old), Some(1));
    entries.push(entries[1].clone());
    assert_eq!(sound_of_automation(&entries, &old), None, "either of two");
}

/// One `<Sound>` as Guitar Pro writes it, with a patch and an effect of its own (`own`).
fn file_sound(name: &str, label: &str, own: &str) -> String {
    format!(
        "<Sound><Name><![CDATA[{name}]]></Name><Label><![CDATA[{label}]]></Label>\
         <Path>Stringed/Electric Guitars/Distortion Guitar</Path><Role>Factory</Role>\
         <MIDI><LSB>0</LSB><MSB>0</MSB><Program>30</Program></MIDI>\
         <RSE><SoundbankPatch>{own}-Patch</SoundbankPatch>\
         <Pickups><OverloudPosition>2</OverloudPosition><Volumes>1 1</Volumes></Pickups>\
         <EffectChain><Effect id=\"{own}\"><Parameters>0.51 0.17</Parameters></Effect>\
         <Effect /></EffectChain></RSE></Sound>"
    )
}

/// A song read from a file whose first track has `sounds`.
fn song_with_sounds(sounds: &[String]) -> Song {
    let mut song = Song::default();
    song.read_gp(include_bytes!(
        "../../../../../testdata/basic/note_lengths.gp"
    ))
    .expect("read");
    song.tracks[0].gpif_sounds = Some(format!("<Sounds>{}</Sounds>", sounds.concat()));
    song.tracks[0].sound_entries.clear();
    reread(&song)
}

/// `song` saved and read again.
fn reread(song: &Song) -> Song {
    let mut back = Song::default();
    back.read_gp(&song.write_gp().expect("written"))
        .expect("read back");
    back
}

/// The first track's `<Sounds>` after a save.
fn saved_sounds(song: &Song) -> String {
    let sounds = reread(song).tracks[0].gpif_sounds.clone();
    sounds.expect("the track has sounds")
}

fn all_sounds(sounds: &[String]) -> String {
    format!("<Sounds>{}</Sounds>", sounds.concat())
}

/// Renaming a sound wrote its `<Sound>` anew: its patch, pickups and effects were lost.
#[test]
fn a_renamed_sound_keeps_everything_but_its_name() {
    use crate::model::SoundSwitch;
    let clean = file_sound("Clean", "Clean", "A");
    let mut song = song_with_sounds(&[clean.clone(), file_sound("Rhythm", "My label", "B")]);
    song.tracks[0].measures[1].sound_switches = vec![SoundSwitch {
        position: 0.5,
        sound: 1,
        value: Some("Stringed/Electric Guitars/Distortion Guitar;Rhythm;Factory".to_owned()),
    }];
    song.tracks[0].sound_entries[1].rename("Lead & <b> ]]> é".to_owned());

    // A label of its own stays; the other sound is as it was.
    let written = "Lead & <b> ]]]]><![CDATA[> é";
    assert_eq!(
        saved_sounds(&song),
        all_sounds(&[clean, file_sound(written, "My label", "B")])
    );
    // The change to it says its new name.
    let xml = song.write_gpif_xml().expect("written");
    assert!(!xml.contains("Guitar;Rhythm;"), "{xml}");
    let back = reread(&song);
    assert_eq!(back.tracks[0].sound_entries, song.tracks[0].sound_entries);
    let switches = &back.tracks[0].measures[1].sound_switches;
    assert_eq!(switches.len(), 1);
    assert_eq!(switches[0].sound, 1);
    assert_eq!(
        switches[0].value.as_deref(),
        Some("Stringed/Electric Guitars/Distortion Guitar;Lead & <b> ]]> é;Factory")
    );

    // A label that said the old name says the new one; a name taken back is the file's.
    song.tracks[0].sound_entries[0].rename("Warm".to_owned());
    song.tracks[0].sound_entries[1].rename("Rhythm".to_owned());
    assert_eq!(
        saved_sounds(&song),
        all_sounds(&[
            file_sound("Warm", "Warm", "A"),
            file_sound("Rhythm", "My label", "B")
        ])
    );
}

/// Sounds that differ in nothing but their name keep their own data when one is renamed,
/// also after a move or a delete, or when they change names with each other.
#[test]
fn a_renamed_sound_is_told_from_others_of_the_same_instrument() {
    let named = |name: &str, own: &str| file_sound(name, name, own);
    let song = song_with_sounds(&[named("One", "A"), named("Two", "B")]);

    for renamed in 0..2 {
        let mut song = song.clone();
        song.tracks[0].sound_entries[renamed].rename("New".to_owned());
        let mut names = ["One", "Two"];
        names[renamed] = "New";
        let expected = all_sounds(&[named(names[0], "A"), named(names[1], "B")]);
        assert_eq!(saved_sounds(&song), expected);
        song.tracks[0].sound_entries.reverse();
        let expected = all_sounds(&[named(names[1], "B"), named(names[0], "A")]);
        assert_eq!(saved_sounds(&song), expected);
    }

    let mut swapped = song.clone();
    let entries = &mut swapped.tracks[0].sound_entries;
    entries[0].rename("Other".to_owned());
    entries[1].rename("One".to_owned());
    entries[0].rename("Two".to_owned());
    let expected = all_sounds(&[named("Two", "A"), named("One", "B")]);
    assert_eq!(saved_sounds(&swapped), expected);

    let mut deleted = song;
    deleted.tracks[0].sound_entries.remove(0);
    deleted.tracks[0].sound_entries[0].rename("New".to_owned());
    assert_eq!(saved_sounds(&deleted), all_sounds(&[named("New", "B")]));

    // Two of one name: the place decides.
    let mut twins = song_with_sounds(&[named("One", "A"), named("One", "B")]);
    twins.tracks[0].sound_entries[1].rename("New".to_owned());
    let expected = all_sounds(&[named("One", "A"), named("New", "B")]);
    assert_eq!(saved_sounds(&twins), expected);
}

/// A new sound gets nothing of a deleted one with its instrument, nor of a renamed one whose
/// old name it takes; a renamed sound with another program is written anew.
#[test]
fn an_added_sound_does_not_inherit_a_deleted_or_renamed_ones_data() {
    use crate::model::SoundEntry;
    let named = |name: &str, own: &str| file_sound(name, name, own);
    let song = song_with_sounds(&[named("One", "A"), named("Two", "B")]);
    let added = |name: &str| SoundEntry {
        name: name.to_owned(),
        ..song.tracks[0].sound_entries[1].clone()
    };

    let mut replaced = song.clone();
    replaced.tracks[0].sound_entries[1] = added("Lead");
    let sounds = saved_sounds(&replaced);
    assert!(sounds.contains(&named("One", "A")), "{sounds}");
    assert!(sounds.contains("<![CDATA[Lead]]>"), "{sounds}");
    assert!(!sounds.contains("B-Patch"), "{sounds}");
    // Nor when it is renamed itself.
    replaced.tracks[0].sound_entries[1].rename("Solo".to_owned());
    assert!(!saved_sounds(&replaced).contains("B-Patch"));

    let mut taken = song.clone();
    taken.tracks[0].sound_entries[1].rename("New".to_owned());
    taken.tracks[0].sound_entries.insert(0, added("Two"));
    let sounds = saved_sounds(&taken);
    let kept = [named("One", "A"), named("New", "B")].concat();
    assert!(sounds.ends_with(&format!("{kept}</Sounds>")), "{sounds}");
    assert_eq!(sounds.matches("B-Patch").count(), 1, "{sounds}");

    let mut reprogrammed = song.clone();
    reprogrammed.tracks[0].sound_entries[1].rename("New".to_owned());
    reprogrammed.tracks[0].sound_entries[1].program = Some(27);
    let sounds = saved_sounds(&reprogrammed);
    assert!(sounds.contains("<![CDATA[New]]>"), "{sounds}");
    assert!(!sounds.contains("B-Patch"), "{sounds}");
}

/// The page header and footer templates, the words-and-music credit, Guitar Pro 8's audio
/// track list and its score views survive a GP7 round trip.
#[test]
fn song_templates_and_raw_sections_round_trip_through_gpif() {
    let mut song = Song::default();
    song.read_gp(include_bytes!(
        "../../../../../testdata/basic/note_lengths.gp"
    ))
    .expect("read");
    assert!(
        song.gpif_audio_tracks.is_some(),
        "the file has audio tracks"
    );
    song.words_and_music = "Words & Music".to_owned();
    song.first_page_header = "<html><body>%TITLE%</body></html>".to_owned();
    song.first_page_footer = "<html><body>Page %page%</body></html>".to_owned();
    song.page_header = "<html><body>%ARTIST%</body></html>".to_owned();
    song.page_footer = "<html><body>Page %page%/%pages%</body></html>".to_owned();
    song.gpif_score_views =
        Some("<ScoreViews><ScoreView id=\"1\"/><ScoreView id=\"2\"/></ScoreViews>".to_owned());

    let bytes = song.write_gp().expect("written");
    let mut reread = Song::default();
    reread.read_gp(&bytes).expect("read back");
    assert_eq!(reread.words_and_music, song.words_and_music);
    assert_eq!(reread.first_page_header, song.first_page_header);
    assert_eq!(reread.first_page_footer, song.first_page_footer);
    assert_eq!(reread.page_header, song.page_header);
    assert_eq!(reread.page_footer, song.page_footer);
    assert_eq!(reread.gpif_score_views, song.gpif_score_views);
    assert_eq!(reread.gpif_audio_tracks, song.gpif_audio_tracks);
}

/// Guitar Pro's master effect chain is written back, including its bypassed automations;
/// a master volume change later in the song stays, and the bar-0 value follows the model.
#[test]
fn master_effects_and_volume_changes_round_trip_through_gpif() {
    use crate::model::MasterAutomation;
    let mut song = Song::default();
    song.read_gp(include_bytes!(
        "../../../../../testdata/basic/note_lengths.gp"
    ))
    .expect("read");
    assert!(
        !song.gpif_master_effects.is_empty(),
        "the file has master effects"
    );
    let Some(volume_pan) = song
        .gpif_master_effects
        .iter_mut()
        .find(|effect| effect.id == crate::io::gpif_import::MASTER_VOLUME_PAN)
    else {
        panic!("the file has a volume-and-pan effect");
    };
    volume_pan.bypassed_automations = Some("DSPParam_00".to_owned());
    volume_pan.automations.push(MasterAutomation {
        automation_type: "DSPParam_00".to_owned(),
        linear: false,
        bar: 0,
        position: 0.0,
        visible: true,
        text: None,
        value: "0.9".to_owned(),
    });
    volume_pan.automations.push(MasterAutomation {
        automation_type: "DSPParam_00".to_owned(),
        linear: false,
        bar: 2,
        position: 0.0,
        visible: true,
        text: None,
        value: "0.4".to_owned(),
    });
    // A change to the model's master volume must reach the written parameters.
    song.master_volume_pan = Some((0.25, 0.5));

    let bytes = song.write_gp().expect("written");
    let mut reread = Song::default();
    reread.read_gp(&bytes).expect("read back");
    assert_eq!(reread.master_volume_pan, Some((0.25, 0.5)));
    let effect = reread
        .gpif_master_effects
        .iter()
        .find(|effect| effect.id == crate::io::gpif_import::MASTER_VOLUME_PAN)
        .expect("the effect is written");
    assert_eq!(effect.bypassed_automations.as_deref(), Some("DSPParam_00"));
    let later = effect
        .automations
        .iter()
        .find(|automation| automation.bar == 2)
        .expect("the mid-song change is written");
    assert_eq!(later.value, "0.4");
    let start = effect
        .automations
        .iter()
        .find(|automation| automation.bar == 0 && automation.automation_type == "DSPParam_00")
        .expect("the starting volume is written");
    assert_eq!(start.value, "0.25");
}

/// An empty `<SystemsLayout>` (a track laid out by Guitar Pro's default) survives, and so
/// does the tempo's name on the bar-0 automation.
#[test]
fn empty_systems_layout_and_tempo_text_round_trip_through_gpif() {
    let mut song = Song::default();
    song.read_gp(include_bytes!(
        "../../../../../testdata/basic/note_lengths.gp"
    ))
    .expect("read");
    song.tracks[0].gpif_systems_layout = Some(String::new());
    song.tracks[0].gpif_systems_default = Some("3".to_owned());
    for measure in &mut song.tracks[0].measures {
        measure.line_break = crate::model::LineBreak::None;
    }
    song.gpif_tempo_text = Some("Allegro".to_owned());

    let bytes = song.write_gp().expect("written");
    let mut reread = Song::default();
    reread.read_gp(&bytes).expect("read back");
    assert_eq!(reread.tracks[0].gpif_systems_layout.as_deref(), Some(""));
    assert_eq!(reread.tracks[0].gpif_systems_default.as_deref(), Some("3"));
    assert_eq!(reread.gpif_tempo_text.as_deref(), Some("Allegro"));
}

/// A note's own tie origin marker, its Guitar Pro properties, a fermata's length and a
/// tempo at the very end of a bar survive a GP7 round trip.
#[test]
fn note_tie_origin_properties_and_bar_marks_round_trip_through_gpif() {
    use crate::model::{NoteType, XProperty};
    let mut song = Song::default();
    song.read_gp(include_bytes!(
        "../../../../../testdata/basic/note_lengths.gp"
    ))
    .expect("read");
    let note = &mut song.tracks[0].measures[0].voices[0].beats[0].notes[0];
    note.kind = NoteType::Normal;
    note.tie_origin = true;
    note.x_properties = vec![XProperty {
        id: "688062467".to_owned(),
        kind: "Int".to_owned(),
        value: "129".to_owned(),
    }];
    song.measure_headers[0].fermatas =
        vec![("Medium".to_owned(), "0/1".to_owned(), "0.5".to_owned())];
    song.measure_headers[0].end_tempos = vec![(1.0, 220)];

    let bytes = song.write_gp().expect("written");
    let mut reread = Song::default();
    reread.read_gp(&bytes).expect("read back");
    let note = &reread.tracks[0].measures[0].voices[0].beats[0].notes[0];
    assert!(note.tie_origin, "the file's own tie origin is kept");
    assert_eq!(
        note.x_properties,
        song.tracks[0].measures[0].voices[0].beats[0].notes[0].x_properties
    );
    assert_eq!(
        reread.measure_headers[0].fermatas,
        song.measure_headers[0].fermatas
    );
    assert_eq!(
        reread.measure_headers[1].tempo, 220,
        "the next bar takes the end tempo"
    );
}

/// A `Bended` marker with no movement is written back (a zero bend), while the model
/// treats it as no bend for playback and drawing.
#[test]
fn a_flat_bend_marker_round_trips_through_gpif() {
    use crate::model::{BendEffect, BendPoint, BendType};
    let mut song = Song::default();
    song.read_gp(include_bytes!(
        "../../../../../testdata/basic/note_lengths.gp"
    ))
    .expect("read");
    let note = &mut song.tracks[0].measures[0].voices[0].beats[0].notes[0];
    note.effect.bend = Some(BendEffect {
        kind: BendType::Bend,
        points: vec![BendPoint {
            position: 0,
            value: 0,
            vibrato: false,
        }],
        ..BendEffect::default()
    });

    let xml = song.write_gpif_xml().expect("written");
    assert!(xml.contains("<Property name=\"Bended\">"), "{xml}");
    let bytes = song.write_gp().expect("written");
    let mut reread = Song::default();
    reread.read_gp(&bytes).expect("read back");
    let bend = reread.tracks[0].measures[0].voices[0].beats[0].notes[0]
        .effect
        .bend
        .as_ref()
        .expect("the zero bend is kept");
    assert!(bend.points.iter().all(|point| point.value == 0));
}

/// A staff's block, which GuitarScore does not model, survives: the tuning's name, its
/// instrument and flats, a partial capo, the fret count and the whole chord library.
#[test]
fn the_staff_block_round_trips_through_gpif() {
    let mut song = Song::default();
    song.read_gp(include_bytes!("../../../../../testdata/basic/staff.gp"))
        .expect("read");
    let kept = song.tracks[0].staff_kept.clone();
    assert_eq!(kept.name.as_deref(), Some("Standard"));
    assert_eq!(kept.tuning_instrument.as_deref(), Some("Guitar"));
    assert!(
        kept.tuning_flat_child,
        "the test file's tuning has a Flat child"
    );
    assert!(
        !kept.chord_libraries.is_empty(),
        "the test file has a chord library"
    );
    assert_eq!(song.tracks[0].fret_count, 24);

    let bytes = song.write_gp().expect("written");
    let mut reread = Song::default();
    reread.read_gp(&bytes).expect("read back");
    assert_eq!(reread.tracks[0].staff_kept, kept);
    assert_eq!(reread.tracks[0].fret_count, 24);
}

/// A song whose first beat has a plain 32nd grace beat on fret 3 before it, one that
/// reading folds into it.
fn song_with_a_grace_beat() -> Song {
    use crate::model::{Beat, Duration, Note, NoteType};
    let mut song = Song::default();
    song.read_gp(include_bytes!(
        "../../../../../testdata/basic/note_lengths.gp"
    ))
    .expect("read");
    let beats = &mut song.tracks[0].measures[0].voices[0].beats;
    let notes = beats[0].notes.iter().map(|note| Note {
        kind: NoteType::Normal,
        value: 3,
        ..note.clone()
    });
    let grace = Beat {
        grace: true,
        duration: Duration {
            value: 32,
            ..Duration::default()
        },
        notes: notes.collect(),
        ..Beat::default()
    };
    beats.insert(0, grace);
    song
}

fn first_beats(song: &Song) -> &[crate::model::Beat] {
    &song.tracks[0].measures[0].voices[0].beats
}

fn saved_as_gp(song: &Song) -> Song {
    let mut reread = Song::default();
    let bytes = song.write_gp().expect("written");
    reread.read_gp(&bytes).expect("read back");
    reread
}

/// A grace beat carrying Guitar Pro's `<Variation>` is not folded into the next note, so
/// the variation survives.
#[test]
fn a_grace_beat_with_a_variation_is_not_folded() {
    let mut song = song_with_a_grace_beat();
    first_beat(&mut song).kept.variation = Some("2".to_owned());
    let reread = saved_as_gp(&song);
    let beats = first_beats(&reread);
    assert!(beats[0].grace, "the grace beat stays a beat");
    assert_eq!(beats[0].kept.variation.as_deref(), Some("2"));
}

/// What else a grace beat carries keeps it a beat: a lyric syllable (they were lost on
/// opening a file), a chord diagram, an octave sign of its own, a moved column.
#[test]
fn a_grace_beat_with_a_syllable_or_a_diagram_is_not_folded() {
    use crate::model::{Beat, ChordDiagram, Octave};
    let edits: [fn(&mut Beat); 4] = [
        |beat| beat.lyrics = vec![String::new(), "oh".to_owned()],
        |beat| {
            beat.chord_diagram = Some(ChordDiagram {
                name: "Am".to_owned(),
                ..ChordDiagram::default()
            });
        },
        |beat| beat.octave = Octave::Ottava,
        |beat| beat.spacing = Some(1.5),
    ];
    for (index, edit) in edits.iter().enumerate() {
        let mut song = song_with_a_grace_beat();
        edit(first_beat(&mut song));
        let reread = saved_as_gp(&song);
        let (before, after) = (&first_beats(&song)[0], &first_beats(&reread)[0]);
        assert!(after.grace, "case {index}: the grace beat stays a beat");
        assert!(!after.kept.own_grace, "case {index}: without our own mark");
        assert_eq!(after.lyrics, before.lyrics, "case {index}");
        let name = |beat: &Beat| beat.chord_diagram.as_ref().map(|chord| chord.name.clone());
        assert_eq!(name(after), name(before), "case {index}");
        assert_eq!(after.octave, before.octave, "case {index}");
        assert_eq!(after.spacing, before.spacing, "case {index}");
        assert_eq!(first_beats(&saved_as_gp(&reread)), first_beats(&reread));
    }
}

/// A grace note under its main note's octave sign folds, and is written under it again.
#[test]
fn a_folded_grace_note_keeps_the_octave_sign() {
    use crate::model::Octave;
    let mut song = song_with_a_grace_beat();
    for beat in &mut song.tracks[0].measures[0].voices[0].beats[..2] {
        beat.octave = Octave::Ottava;
    }
    song.fold_grace_beats();
    assert!(!first_beats(&song)[0].grace, "it folds");
    let written = song.with_grace_beats().expect("a grace beat to write");
    assert!(first_beats(&written)[0].grace);
    assert_eq!(first_beats(&written)[0].octave, Octave::Ottava);
}

/// A grace beat without notes has no note to say that it is played on the beat; it was
/// written as one before the beat.
#[test]
fn an_empty_grace_beat_stays_on_the_beat() {
    use crate::model::BeatStatus;
    for on_beat in [true, false] {
        let mut song = song_with_a_grace_beat();
        let grace = first_beat(&mut song);
        grace.notes.clear();
        grace.status = BeatStatus::Rest;
        grace.kept.grace_on_beat = on_beat;
        let reread = saved_as_gp(&song);
        let beat = &first_beats(&reread)[0];
        assert!(beat.grace && beat.notes.is_empty());
        assert_eq!(beat.is_grace_on_beat(), on_beat);
    }
}

/// GP3-5 have no grace beats: the grace note stays, attached to its main note, although the
/// beat's syllable (or other kept data) has no place there.
#[test]
fn a_gp5_save_keeps_the_grace_note_of_a_beat_with_a_syllable() {
    let mut song = song_with_a_grace_beat();
    let grace = first_beat(&mut song);
    grace.lyrics = vec!["oh".to_owned()];
    grace.kept.variation = Some("2".to_owned());
    let bytes = song.write((5, 1, 0), None).expect("written");
    let mut reread = Song::default();
    reread.read_gp5(&bytes).expect("read back");
    let main = &first_beats(&reread)[0];
    assert!(!main.grace);
    let attached = main.notes[0].effect.grace.as_ref();
    assert_eq!(attached.map(|grace| grace.fret), Some(3));
    assert_eq!(first_beats(&reread).len(), first_beats(&song).len() - 1);
}

/// The fingers Guitar Pro 7 wrote on a diagram are read, and are still there when a new
/// diagram makes the collection be written anew.
#[test]
fn a_diagrams_fingers_are_kept() {
    use crate::model::{ChordDiagram, enums::Fingering};
    let mut song = Song::default();
    song.read_gp(include_bytes!("../../../../../testdata/basic/staff.gp"))
        .expect("read");
    let with_fingers = |song: &Song| -> Vec<ChordDiagram> {
        let diagrams = song.tracks.iter().flat_map(|track| &track.gpif_diagram_ids);
        diagrams
            .map(|(_, diagram)| diagram.clone())
            .filter(|diagram| diagram.show_fingers)
            .collect()
    };
    let before = with_fingers(&song);
    let first = before.first().expect("a diagram with fingers");
    let fingers = first.fingers.clone();
    assert_eq!(
        fingers,
        [
            (0, Fingering::Middle),
            (2, Fingering::Annular),
            (3, Fingering::Little),
            (4, Fingering::Index)
        ]
    );
    let hidden = ChordDiagram {
        name: "New".to_owned(),
        string_count: 6,
        fret_count: 5,
        frets: vec![(0, 3)],
        fingers: vec![(0, Fingering::Thumb)],
        ..ChordDiagram::default()
    };
    for track in &mut song.tracks {
        track.measures[0].voices[0].beats[0].chord_diagram = Some(hidden.clone());
    }
    let bytes = song.write_gp().expect("written");
    let mut reread = Song::default();
    reread.read_gp(&bytes).expect("read back");
    let after = with_fingers(&reread);
    assert_eq!(after.len(), before.len());
    assert_eq!(after[0].name, first.name);
    assert_eq!(after[0].fingers, fingers);
    let beat = &reread.tracks[0].measures[0].voices[0].beats[0];
    assert_eq!(beat.chord_diagram.as_ref(), Some(&hidden));
}

/// The beats' chord diagrams are numbered as the file numbered them, so the staff's kept
/// libraries (which refer to those ids) stay right; a diagram the file did not have gets
/// the next id, and the staff's diagram collection is then written anew with it.
#[test]
fn chord_diagrams_keep_the_files_ids_and_a_new_one_is_added() {
    use crate::model::ChordDiagram;
    let diagram = |name: &str, fret: i8| ChordDiagram {
        name: name.to_owned(),
        string_count: 6,
        fret_count: 5,
        base_fret: 0,
        frets: vec![(0, fret)],
        ..ChordDiagram::default()
    };
    let (a, b) = (diagram("A", 0), diagram("B", 2));
    // Its fingers are kept, too.
    let c = ChordDiagram {
        fingers: vec![(0, crate::model::enums::Fingering::Annular)],
        show_fingers: true,
        ..diagram("C", 3)
    };
    let mut song = Song::default();
    song.read_gp(include_bytes!(
        "../../../../../testdata/basic/note_lengths.gp"
    ))
    .expect("read");
    let library = String::from(
        "<Property name=\"DiagramCollection\"><Items>\
         <Item id=\"5\" name=\"A\"><Diagram stringCount=\"6\" fretCount=\"5\" baseFret=\"0\"><Fret string=\"0\" fret=\"0\"/></Diagram></Item>\
         <Item id=\"7\" name=\"B\"><Diagram stringCount=\"6\" fretCount=\"5\" baseFret=\"0\"><Fret string=\"0\" fret=\"2\"/></Diagram></Item>\
         </Items></Property>",
    );
    {
        let track = &mut song.tracks[0];
        track.gpif_diagram_ids = vec![(5, a.clone()), (7, b.clone())];
        track.staff_kept.chord_libraries = vec![library.clone()];
        track.measures[0].voices[0].beats[0].chord_diagram = Some(b.clone());
    }
    let chords = |song: &Song| -> Vec<ChordDiagram> {
        song.tracks[0]
            .measures
            .iter()
            .flat_map(|measure| &measure.voices[0].beats)
            .filter_map(|beat| beat.chord_diagram.clone())
            .collect()
    };

    // Unchanged: the file's ids and its library as written.
    let bytes = song.write_gp().expect("written");
    let mut reread = Song::default();
    reread.read_gp(&bytes).expect("read back");
    assert_eq!(chords(&reread), vec![b.clone()]);
    assert_eq!(reread.tracks[0].staff_kept.chord_libraries, vec![library]);
    assert_eq!(
        reread.tracks[0].gpif_diagram_ids,
        vec![(5, a.clone()), (7, b.clone())]
    );

    // A chord added in GuitarScore: it gets id 8 and both beats read back right.
    song.tracks[0].measures[1].voices[0].beats[0].chord_diagram = Some(c.clone());
    // Guitar Pro 7 reads the staff's collection: it must hold the new diagram, and the
    // beats must name the ids it has.
    let xml = song.write_gpif_xml().expect("written");
    let staff = &xml[xml.find("<Staves>").expect("a staff block")..];
    let staff = &staff[..staff.find("</Staves>").expect("its end")];
    assert!(staff.contains("<Item id=\"8\" name=\"C\">"), "{staff}");
    assert!(staff.contains("<Item id=\"7\" name=\"B\">"));
    assert!(xml.contains("<Chord>7</Chord>") && xml.contains("<Chord>8</Chord>"));
    let bytes = song.write_gp().expect("written");
    let mut reread = Song::default();
    reread.read_gp(&bytes).expect("read back");
    assert_eq!(chords(&reread), vec![b.clone(), c.clone()]);
    assert_eq!(
        reread.tracks[0].gpif_diagram_ids,
        vec![(5, a), (7, b), (8, c)]
    );
}

/// What a GP3-5 song keeps that GP7 has no place for, or lost on the way, survives a GP7
/// round trip: notes ending in empty lines, a note louder than its beat's dynamic, and a
/// section's color.
#[test]
fn notes_lines_note_velocities_and_section_colors_round_trip_through_gpif() {
    let mut song = Song::default();
    song.read_gp(include_bytes!(
        "../../../../../testdata/basic/note_lengths.gp"
    ))
    .expect("read");
    song.notice = vec![
        String::new(),
        "First line".to_owned(),
        String::new(),
        String::new(),
    ];
    song.measure_headers[0].marker = Some(crate::model::Marker {
        title: "Intro".to_owned(),
        color: 0x00_FF_00_00,
        ..Default::default()
    });
    // A chord whose second note is softer than the first (the beat's dynamic).
    let beat = first_beat(&mut song);
    let mut second = beat.notes[0].clone();
    second.string = if beat.notes[0].string == 1 { 2 } else { 1 };
    second.velocity = beat.notes[0].velocity.saturating_sub(16);
    beat.notes.push(second);
    let velocities: Vec<i16> = beat.notes.iter().map(|note| note.velocity).collect();

    let bytes = song.write_gp().expect("written");
    let mut reread = Song::default();
    reread.read_gp(&bytes).expect("read back");
    assert_eq!(
        reread.notice, song.notice,
        "every line, the empty last ones too"
    );
    let marker = reread.measure_headers[0]
        .marker
        .as_ref()
        .expect("a section");
    assert_eq!(
        (marker.title.as_str(), marker.color),
        ("Intro", 0x00_FF_00_00)
    );
    let reread_velocities: Vec<i16> = first_beat(&mut reread)
        .notes
        .iter()
        .map(|note| note.velocity)
        .collect();
    assert_eq!(
        reread_velocities, velocities,
        "each note keeps its own dynamic"
    );
}

/// A GP5 marker's title is an int-byte-size string: read without its length byte, and
/// written so Guitar Pro reads it the same way.
#[test]
fn a_gp5_marker_title_has_no_length_character() {
    let mut song = empty_song(1);
    song.measure_headers[0].marker = Some(crate::model::Marker {
        title: "Intro".to_owned(),
        ..Default::default()
    });
    let bytes = song.write((5, 1, 0), None).expect("written");
    // As Guitar Pro stores it: the size (length plus one), the length byte, the text.
    let stored = [6_u8, 0, 0, 0, 5, b'I', b'n', b't', b'r', b'o'];
    assert!(
        bytes.windows(stored.len()).any(|window| window == stored),
        "written as an int-byte-size string"
    );
    let mut reread = Song::default();
    reread.read_gp5(&bytes).expect("read back");
    assert_eq!(
        reread.measure_headers[0]
            .marker
            .as_ref()
            .map(|m| m.title.as_str()),
        Some("Intro")
    );
}

/// Guitar Pro's multivoice mode is kept, with the text Guitar Pro writes for it.
#[test]
fn the_multivoice_mode_is_kept() {
    let mut song = Song::default();
    song.read_gp(include_bytes!(
        "../../../../../testdata/basic/note_lengths.gp"
    ))
    .expect("read");
    assert!(!song.multi_voice, "Guitar Pro wrote 0> into this file");
    for on in [true, false] {
        song.multi_voice = on;
        let text = if on { "1>" } else { "0>" };
        let xml = song.write_gpif_xml().expect("xml");
        assert!(xml.contains(&format!("<MultiVoice>{text}</MultiVoice>")));
        let mut reread = Song::default();
        reread
            .read_gp(&song.write_gp().expect("written"))
            .expect("read back");
        assert_eq!(reread.multi_voice, on);
    }
}

/// GPIF's `<Accent>` is a bit mask: 1 staccato, 4 heavy accent, 8 accent. An accent was
/// written as 2, which no Guitar Pro file uses: only our own reader still saw it, so the
/// round trip looked right while other readers lost the accent.
#[test]
fn accents_are_written_with_guitar_pros_bits() {
    let mut song = Song::default();
    song.read_gp(include_bytes!(
        "../../../../../testdata/basic/note_lengths.gp"
    ))
    .expect("read");
    for (staccato, accent, heavy, written) in [
        (false, true, false, "<Accent>8</Accent>"),
        (true, true, false, "<Accent>9</Accent>"),
        (true, false, false, "<Accent>1</Accent>"),
        (false, false, true, "<Accent>4</Accent>"),
    ] {
        let effect = &mut song.tracks[0].measures[0].voices[0].beats[0].notes[0].effect;
        effect.staccato = staccato;
        effect.accentuated_note = accent;
        effect.heavy_accentuated_note = heavy;

        let xml = song.write_gpif_xml().expect("written");
        assert!(xml.contains(written), "missing {written}");

        let bytes = song.write_gp().expect("written");
        let mut reread = Song::default();
        reread.read_gp(&bytes).expect("read back");
        let effect = &reread.tracks[0].measures[0].voices[0].beats[0].notes[0].effect;
        assert_eq!(effect.staccato, staccato);
        assert_eq!(effect.accentuated_note, accent);
        assert_eq!(effect.heavy_accentuated_note, heavy);
    }
}
