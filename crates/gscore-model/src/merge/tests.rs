#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use super::*;
use crate::{
    BeatIndex, BeatPosition, Fret, MeasureIndex, NoteValue, Song, SongTextField, StaffIndex,
    StringNumber, TrackColor, TrackIndex, VoiceIndex,
};

fn base_song(measures: usize) -> Song {
    let mut song = Song::new_score().unwrap();
    for index in 1..measures {
        let _ = song.insert_measure(MeasureIndex::new(index)).unwrap();
    }
    song
}

fn at(measure: usize, beat: usize) -> BeatPosition {
    BeatPosition {
        staff: StaffIndex::new(0),
        track: TrackIndex::new(0),
        measure: MeasureIndex::new(measure),
        voice: VoiceIndex::new(0),
        beat: BeatIndex::new(beat),
    }
}

fn set_fret(song: &mut Song, measure: usize, beat: usize, fret: u8) {
    let _ = song
        .set_note(
            at(measure, beat),
            StringNumber::new(1).unwrap(),
            Fret::new(fret).unwrap(),
        )
        .unwrap();
}

fn fret_at(song: &Song, measure: usize, beat: usize) -> Option<i16> {
    let beat = song.beat(at(measure, beat))?;
    beat.notes()
        .next()
        .map(|note| note.fret().map_or(-1, |f| i16::from(f.get())))
}

#[test]
fn changes_to_different_bars_merge_without_conflicts() {
    let mut base = base_song(3);
    for measure in 0..3 {
        set_fret(&mut base, measure, 0, 1);
    }
    let mut mine = base.clone();
    let mut theirs = base.clone();
    set_fret(&mut mine, 0, 0, 5);
    set_fret(&mut theirs, 2, 0, 7);
    let merged = merge(&base, &mine, &theirs, &[]);
    assert!(merged.conflicts.is_empty(), "{:?}", merged.conflicts);
    assert_eq!(fret_at(&merged.song, 0, 0), Some(5));
    assert_eq!(fret_at(&merged.song, 1, 0), Some(1));
    assert_eq!(fret_at(&merged.song, 2, 0), Some(7));
}

#[test]
fn same_beat_changed_differently_is_one_conflict_and_choices_resolve_it() {
    let mut base = base_song(2);
    set_fret(&mut base, 0, 0, 1);
    let mut mine = base.clone();
    let mut theirs = base.clone();
    set_fret(&mut mine, 0, 0, 5);
    set_fret(&mut theirs, 0, 0, 7);
    let merged = merge(&base, &mine, &theirs, &[]);
    assert_eq!(merged.conflicts.len(), 1);
    assert_eq!(merged.conflicts[0].kind, ConflictKind::Beat);
    assert_eq!(merged.conflicts[0].bar, Some(0));
    assert_eq!(merged.conflicts[0].track, Some(0));
    assert_eq!(fret_at(&merged.song, 0, 0), Some(5), "mine kept by default");
    let chosen = merge(&base, &mine, &theirs, &[Choice::Theirs]);
    assert_eq!(chosen.conflicts.len(), 1);
    assert_eq!(fret_at(&chosen.song, 0, 0), Some(7));
}

#[test]
fn rhythm_change_on_one_side_and_a_change_on_the_other_is_a_bar_conflict() {
    let mut base = base_song(2);
    set_fret(&mut base, 0, 0, 1);
    let mut mine = base.clone();
    let mut theirs = base.clone();
    // Mine inserts a beat at the end of bar 1 (rhythm changed).
    let _ = mine
        .insert_beat(at(0, 0), NoteValue::new(4, 0, None).unwrap())
        .unwrap();
    // Theirs changes a fret in the same bar.
    set_fret(&mut theirs, 0, 0, 9);
    let merged = merge(&base, &mine, &theirs, &[]);
    assert_eq!(merged.conflicts.len(), 1, "{:?}", merged.conflicts);
    assert_eq!(merged.conflicts[0].kind, ConflictKind::BarRhythm);
    assert_eq!(
        fret_at(&merged.song, 0, 1),
        Some(1),
        "mine's bar (with the inserted rest before the note) kept"
    );
    let chosen = merge(&base, &mine, &theirs, &[Choice::Theirs]);
    assert_eq!(fret_at(&chosen.song, 0, 0), Some(9), "theirs' bar taken");
}

#[test]
fn header_and_song_fields_merge_field_by_field() {
    let mut base = base_song(3);
    let _ = base.set_text(SongTextField::Title, "Base").unwrap();
    let mut mine = base.clone();
    let mut theirs = base.clone();
    let _ = mine.set_measure_tempo(MeasureIndex::new(1), 140).unwrap();
    let _ = theirs
        .set_section(MeasureIndex::new(1), "Chorus", TrackColor::DEFAULT)
        .unwrap();
    let _ = mine.set_text(SongTextField::Artist, "Mine").unwrap();
    let _ = theirs.set_text(SongTextField::Album, "Theirs").unwrap();
    let merged = merge(&base, &mine, &theirs, &[]);
    assert!(merged.conflicts.is_empty(), "{:?}", merged.conflicts);
    assert_eq!(merged.song.title(), "Base");
    assert_eq!(merged.song.artist(), "Mine");
    assert_eq!(merged.song.album(), "Theirs");
    assert_eq!(merged.song.tempo_change(MeasureIndex::new(1)), Some(140));
    assert_eq!(
        merged
            .song
            .section(MeasureIndex::new(1))
            .map(|section| section.title),
        Some("Chorus".to_owned())
    );
}

#[test]
fn same_song_field_changed_differently_conflicts() {
    let mut base = base_song(1);
    let _ = base.set_text(SongTextField::Title, "Base").unwrap();
    let mut mine = base.clone();
    let mut theirs = base.clone();
    let _ = mine.set_text(SongTextField::Title, "Mine").unwrap();
    let _ = theirs.set_text(SongTextField::Title, "Theirs").unwrap();
    let merged = merge(&base, &mine, &theirs, &[]);
    assert_eq!(merged.conflicts.len(), 1);
    assert_eq!(merged.conflicts[0].kind, ConflictKind::SongField);
    assert_eq!(merged.song.title(), "Mine");
    let chosen = merge(&base, &mine, &theirs, &[Choice::Theirs]);
    assert_eq!(chosen.song.title(), "Theirs");
}

#[test]
fn inserted_and_removed_bars_are_carried_over() {
    let mut base = base_song(3);
    for measure in 0..3 {
        set_fret(&mut base, measure, 0, (measure as u8) + 1);
    }
    let mut mine = base.clone();
    let mut theirs = base.clone();
    let _ = mine.insert_measure(MeasureIndex::new(1)).unwrap();
    set_fret(&mut mine, 1, 0, 8);
    let _ = theirs.delete_measure(MeasureIndex::new(2)).unwrap();
    let merged = merge(&base, &mine, &theirs, &[]);
    assert!(merged.conflicts.is_empty(), "{:?}", merged.conflicts);
    assert_eq!(merged.song.measure_count(), 3, "3 + 1 inserted - 1 removed");
    assert_eq!(fret_at(&merged.song, 0, 0), Some(1));
    assert_eq!(fret_at(&merged.song, 1, 0), Some(8));
    assert_eq!(fret_at(&merged.song, 2, 0), Some(2));
}

/// The measures where the multitrack layout starts a line.
fn score_starts(song: &Song) -> Vec<usize> {
    song.score_line_breaks()
        .iter()
        .enumerate()
        .filter(|&(_, &on)| on)
        .map(|(index, _)| index)
        .collect()
}

/// Bars with a note each, so they are told apart, and a multitrack line starting at the
/// fourth.
fn song_with_a_score_break() -> Song {
    let mut song = base_song(6);
    for (measure, fret) in (1..=6).enumerate() {
        set_fret(&mut song, measure, 0, fret);
    }
    let _ = song
        .set_score_line_break(MeasureIndex::new(3), true)
        .unwrap();
    song
}

/// Both sides add bars and one adds a break: every multitrack line break stays on its bar,
/// and nothing is asked.
#[test]
fn multitrack_line_breaks_merge_with_their_bars() {
    let base = song_with_a_score_break();
    let mut mine = base.clone();
    let mut theirs = base.clone();
    let _ = mine.insert_measure(MeasureIndex::new(1)).unwrap();
    set_fret(&mut mine, 1, 0, 11);
    let _ = theirs.insert_measure(MeasureIndex::new(5)).unwrap();
    set_fret(&mut theirs, 5, 0, 12);
    let _ = theirs
        .set_score_line_break(MeasureIndex::new(5), true)
        .unwrap();
    let merged = merge(&base, &mine, &theirs, &[]);
    assert!(merged.conflicts.is_empty(), "{:?}", merged.conflicts);
    assert_eq!(merged.song.measure_count(), 8);
    assert_eq!(fret_at(&merged.song, 4, 0), Some(4));
    assert_eq!(fret_at(&merged.song, 6, 0), Some(12));
    assert_eq!(score_starts(&merged.song), vec![4, 6]);
}

/// Without the original, a multitrack line break only one song has on a shared bar is one
/// question.
#[test]
fn multitrack_line_breaks_of_two_songs_are_one_question() {
    let mine = song_with_a_score_break();
    let mut theirs = mine.clone();
    let same = merge_two(&mine, &theirs, &[]);
    assert!(same.conflicts.is_empty(), "{:?}", same.conflicts);
    let _ = theirs
        .set_score_line_break(MeasureIndex::new(3), false)
        .unwrap();
    let _ = theirs
        .set_score_line_break(MeasureIndex::new(4), true)
        .unwrap();
    let merged = merge_two(&mine, &theirs, &[]);
    assert_eq!(merged.conflicts.len(), 1, "{:?}", merged.conflicts);
    assert_eq!(merged.conflicts[0].location, "systems layout");
    assert_eq!(score_starts(&merged.song), vec![3]);
    let chosen = merge_two(&mine, &theirs, &[Choice::Theirs]);
    assert_eq!(score_starts(&chosen.song), vec![4]);
}

#[test]
fn added_track_is_kept_and_removed_vs_changed_track_conflicts() {
    let base = base_song(2);
    let mut mine = base.clone();
    let theirs = base.clone();
    let _ = mine.insert_track(TrackIndex::new(1)).unwrap();
    let _ = mine.rename_track(TrackIndex::new(1), "Lead").unwrap();
    let merged = merge(&base, &mine, &theirs, &[]);
    assert!(merged.conflicts.is_empty(), "{:?}", merged.conflicts);
    assert_eq!(merged.song.track_count(), 2);
    assert_eq!(
        merged
            .song
            .track(TrackIndex::new(1))
            .map(|track| track.name().to_owned()),
        Some("Lead".to_owned())
    );

    // Theirs removes track 0 while mine changes it: a conflict; mine keeps it by default.
    let mut base2 = base_song(2);
    let _ = base2.insert_track(TrackIndex::new(1)).unwrap();
    let _ = base2.rename_track(TrackIndex::new(1), "Bass").unwrap();
    set_fret(&mut base2, 0, 0, 3);
    let mut mine2 = base2.clone();
    let mut theirs2 = base2.clone();
    let _ = mine2.rename_track(TrackIndex::new(0), "Renamed").unwrap();
    let _ = theirs2.delete_track(TrackIndex::new(0)).unwrap();
    let merged2 = merge(&base2, &mine2, &theirs2, &[]);
    assert!(
        merged2
            .conflicts
            .iter()
            .any(|c| c.kind == ConflictKind::TrackStructure),
        "{:?}",
        merged2.conflicts
    );
    assert_eq!(merged2.song.track_count(), 2);
    assert_eq!(
        merged2
            .song
            .track(TrackIndex::new(0))
            .map(|track| track.name().to_owned()),
        Some("Renamed".to_owned())
    );
    let chosen = merge(&base2, &mine2, &theirs2, &[Choice::Theirs]);
    assert_eq!(chosen.song.track_count(), 1);
    assert_eq!(
        chosen
            .song
            .track(TrackIndex::new(0))
            .map(|track| track.name().to_owned()),
        Some("Bass".to_owned())
    );
}

/// The track names of `song`, first to last.
fn track_names(song: &Song) -> Vec<String> {
    song.tracks().map(|track| track.name().to_owned()).collect()
}

/// A merge put the tracks back in the original's order.
#[test]
fn the_order_one_side_gave_the_tracks_is_kept() {
    let mut base = base_song(1);
    for (index, name) in ["A", "B", "C"].into_iter().enumerate() {
        let track = TrackIndex::new(index);
        if index > 0 {
            let _ = base.insert_track(track).unwrap();
        }
        let _ = base.rename_track(track, name).unwrap();
    }
    let moved = |from: usize, to: usize| {
        let mut song = base.clone();
        let _ = song
            .move_track(TrackIndex::new(from), TrackIndex::new(to))
            .unwrap();
        song
    };
    let last_first = moved(2, 0);
    let mut with_new = base.clone();
    let _ = with_new.insert_track(TrackIndex::new(1)).unwrap();
    let _ = with_new.rename_track(TrackIndex::new(1), "New").unwrap();

    // One side moved a track, the other added one behind A.
    for (mine, theirs) in [(&last_first, &with_new), (&with_new, &last_first)] {
        let merged = merge(&base, mine, theirs, &[]);
        assert!(merged.conflicts.is_empty(), "{:?}", merged.conflicts);
        assert_eq!(track_names(&merged.song), ["C", "A", "New", "B"]);
    }
    // Both moved one: a question, unless they agree.
    let first_last = moved(0, 1);
    let merged = merge(&base, &last_first, &first_last, &[]);
    assert_eq!(merged.conflicts.len(), 1, "{:?}", merged.conflicts);
    assert_eq!(merged.conflicts[0].location, "Order of the tracks");
    assert_eq!(track_names(&merged.song), ["C", "A", "B"]);
    let merged = merge(&base, &last_first, &first_last, &[Choice::Theirs]);
    assert_eq!(track_names(&merged.song), ["B", "A", "C"]);
    let merged = merge(&base, &last_first, &last_first, &[]);
    assert!(merged.conflicts.is_empty(), "{:?}", merged.conflicts);
    // Without the original, another order is a question too.
    let merged = merge_two(&base, &last_first, &[Choice::Theirs]);
    assert_eq!(merged.conflicts.len(), 1, "{:?}", merged.conflicts);
    assert_eq!(track_names(&merged.song), ["C", "A", "B"]);
}

#[test]
fn each_merged_bar_knows_its_bar_on_every_side() {
    // Mine inserts a bar after bar 1; theirs changes bar 3. The merged song's bar 4 (base
    // bar 3) is mine's bar 4 and theirs' bar 3; the inserted bar is mine's alone.
    let mut base = base_song(3);
    for measure in 0..3 {
        set_fret(&mut base, measure, 0, u8::try_from(measure).unwrap() + 1);
    }
    let mut mine = base.clone();
    let _ = mine.insert_measure(MeasureIndex::new(1)).unwrap();
    let mut theirs = base.clone();
    set_fret(&mut theirs, 2, 0, 7);
    let merged = merge(&base, &mine, &theirs, &[]);
    assert!(merged.conflicts.is_empty(), "{:?}", merged.conflicts);
    assert_eq!(merged.bar_origins.len(), merged.song.measure_count());
    assert_eq!(
        merged.bar_origins[1],
        BarOrigin {
            base: None,
            mine: Some(1),
            theirs: None
        }
    );
    assert_eq!(
        merged.bar_origins[3],
        BarOrigin {
            base: Some(2),
            mine: Some(3),
            theirs: Some(2)
        }
    );
}

#[test]
fn two_songs_alone_make_every_difference_a_conflict() {
    // Without the original, a beat only theirs changed is still a question.
    let mut base = base_song(3);
    // Each bar its own: a note on string 1 and another on strings 2 to 4.
    for measure in 0..3 {
        set_fret(&mut base, measure, 0, 1);
        for string in 2..5 {
            let _ = base
                .set_note(
                    at(measure, 0),
                    StringNumber::new(string).unwrap(),
                    Fret::new(u8::try_from(measure).unwrap() + string).unwrap(),
                )
                .unwrap();
        }
    }
    let mut mine = base.clone();
    set_fret(&mut mine, 0, 0, 5);
    let mut theirs = base.clone();
    set_fret(&mut theirs, 2, 0, 7);
    let merged = merge_two(&mine, &theirs, &[]);
    assert_eq!(merged.conflicts.len(), 2, "{:?}", merged.conflicts);
    assert!(
        merged
            .conflicts
            .iter()
            .all(|conflict| conflict.kind == ConflictKind::Beat),
        "{:#?}",
        merged.conflicts
    );
    // Mine by default; theirs where chosen.
    assert_eq!(fret_at(&merged.song, 0, 0), Some(5));
    assert_eq!(fret_at(&merged.song, 2, 0), Some(1));
    let chosen = merge_two(&mine, &theirs, &[Choice::Theirs, Choice::Theirs]);
    assert_eq!(fret_at(&chosen.song, 0, 0), Some(1));
    assert_eq!(fret_at(&chosen.song, 2, 0), Some(7));
    // Equal songs have nothing to decide.
    assert!(merge_two(&mine, &mine.clone(), &[]).conflicts.is_empty());
}

/// `song` with every note's pitch stored as a GP7 file read with the track transposed by
/// `transpose` has it, spelled `step` and `accidental`.
fn with_stored_pitches(song: &Song, transpose: i32, (step, accidental): (&str, &str)) -> Song {
    let mut gp = crate::interop::as_gp(song).clone();
    for note in gp.tracks[0]
        .measures
        .iter_mut()
        .flat_map(|measure| &mut measure.voices)
        .flat_map(|voice| &mut voice.beats)
        .flat_map(|beat| &mut beat.notes)
    {
        let pitch = |octave| gscore_gp::SpelledPitch {
            step: step.to_owned(),
            accidental: accidental.to_owned(),
            octave,
        };
        note.gpif_pitch = Some(Box::new(gscore_gp::KeptPitch {
            string: 6,
            fret: note.value,
            open: Some(64),
            transpose,
            key: Some(0),
            concert: pitch(5),
            transposed: pitch(if transpose == 0 { 5 } else { 6 }),
        }));
    }
    crate::interop::from_gp(gp).unwrap()
}

#[test]
fn how_a_file_stored_the_pitches_is_no_difference_but_an_own_accidental_is() {
    let mut song = base_song(3);
    for measure in 0..3 {
        set_fret(&mut song, measure, 0, 1);
    }
    let mine = with_stored_pitches(&song, -12, ("F", ""));
    let theirs = with_stored_pitches(&song, 0, ("F", ""));
    let conflicts = merge_two(&mine, &theirs, &[]).conflicts;
    assert!(conflicts.is_empty(), "{conflicts:#?}");
    // One other note: that beat alone is asked about, three ways nothing is.
    let mut changed = theirs.clone();
    set_fret(&mut changed, 1, 0, 5);
    let conflicts = merge_two(&mine, &changed, &[]).conflicts;
    assert_eq!(conflicts.len(), 1, "{conflicts:#?}");
    assert_eq!(conflicts[0].bar, Some(1));
    let merged = merge(&theirs, &mine, &changed, &[]);
    assert!(merged.conflicts.is_empty(), "{:#?}", merged.conflicts);
    assert_eq!(fret_at(&merged.song, 1, 0), Some(5));
    // Written E sharp instead of F: a difference one sees.
    let own = with_stored_pitches(&song, 0, ("E", "#"));
    assert_eq!(merge_two(&mine, &own, &[]).conflicts.len(), 3);
}

#[test]
fn a_guitar_whose_file_does_not_say_its_octave_is_written_like_one_that_does() {
    let song = base_song(1);
    let read = |octave: Option<i32>| {
        let mut gp = crate::interop::as_gp(&song).clone();
        gp.tracks[0].transpose_chromatic = 0;
        gp.tracks[0].transpose_octave = octave.unwrap_or(0);
        gp.tracks[0].transpose_set = octave.is_some();
        crate::interop::from_gp(gp).unwrap()
    };
    let pitch = |song: &Song| crate::interop::as_gp(song).tracks[0].notation_transposition();
    let (silent, says) = (read(None), read(Some(-1)));
    assert!(merge_two(&silent, &says, &[]).conflicts.is_empty());
    // At pitch is another thing: one question, and the answer is kept.
    let at_pitch = read(Some(0));
    let merged = merge_two(&silent, &at_pitch, &[Choice::Theirs]);
    assert_eq!(merged.conflicts.len(), 1, "{:#?}", merged.conflicts);
    assert_eq!(pitch(&merged.song), (0, 0));
    let merged = merge(&silent, &silent, &at_pitch, &[]);
    assert!(merged.conflicts.is_empty(), "{:#?}", merged.conflicts);
    assert_eq!(pitch(&merged.song), (0, 0));
}

#[test]
fn two_songs_alone_ask_about_a_bar_only_one_has() {
    let mut mine = base_song(3);
    for measure in 0..3 {
        set_fret(&mut mine, measure, 0, u8::try_from(measure).unwrap() + 1);
    }
    let mut theirs = mine.clone();
    let _ = theirs.insert_measure(MeasureIndex::new(1)).unwrap();
    let merged = merge_two(&mine, &theirs, &[]);
    assert_eq!(merged.conflicts.len(), 1, "{:?}", merged.conflicts);
    assert_eq!(merged.conflicts[0].kind, ConflictKind::BarStructure);
    assert_eq!(merged.song.measure_count(), 3, "mine: no extra bar");
    let taken = merge_two(&mine, &theirs, &[Choice::Theirs]);
    assert_eq!(taken.song.measure_count(), 4, "theirs' bar taken");
    // The other way round: a bar only mine has.
    let merged = merge_two(&theirs, &mine, &[Choice::Theirs]);
    assert_eq!(merged.song.measure_count(), 3, "mine's extra bar dropped");
}

#[test]
fn a_bar_s_music_can_be_taken_from_another_song() {
    // A one-bar excerpt with an edited note goes back into bar 2 of the song.
    let mut song = base_song(3);
    for measure in 0..3 {
        set_fret(&mut song, measure, 0, 1);
    }
    let mut excerpt = base_song(1);
    set_fret(&mut excerpt, 0, 0, 9);
    let at = (TrackIndex::new(0), MeasureIndex::new(1));
    let from = (TrackIndex::new(0), MeasureIndex::new(0));
    song.take_bar_music(at, &excerpt, from).unwrap();
    assert_eq!(fret_at(&song, 1, 0), Some(9));
    assert_eq!(fret_at(&song, 0, 0), Some(1), "other bars stay");
    assert_eq!(fret_at(&song, 2, 0), Some(1));
    // A bar that does not exist is refused and nothing changes.
    let beyond = (TrackIndex::new(0), MeasureIndex::new(5));
    assert!(song.take_bar_music(beyond, &excerpt, from).is_err());
}

#[test]
fn a_conflict_detail_is_plain_words_never_stored_data() {
    assert_eq!(detail_pair(&120_u32, &140_u32), "mine: 120; theirs: 140");
    assert_eq!(
        detail_pair(&Some("Intro".to_owned()), &None),
        "mine: Intro; theirs: none"
    );
    let xml = Some("<Sounds><Sound><Name><![CDATA[Drum Kit]]></Name></Sound></Sounds>".to_owned());
    assert_eq!(
        detail_pair(&xml, &None),
        "mine and theirs set it differently"
    );
    assert_eq!(field_label("gpif_sounds"), "Guitar Pro sounds");
    assert_eq!(field_label("marker"), "section");
    assert_eq!(field_label("volume"), "volume");
    assert_eq!(readable::program_value_with(&Some(16), true), "16 (Power)");
    assert_eq!(readable::program_value_with(&Some(0), true), "0 (Standard)");
    assert!(readable::program_value_with(&Some(0), false).contains("Piano"));
}

/// A song of 4 bars with a note on each, and the same with a lyric line from bar 2.
fn with_and_without_lyrics() -> (Song, Song) {
    let mut plain = base_song(4);
    for measure in 0..4 {
        set_fret(&mut plain, measure, 0, 3);
    }
    let mut sung = plain.clone();
    let _ = sung
        .set_lyric_line(sung.lyric_track(), 0, MeasureIndex::new(1), "la la la")
        .unwrap();
    (plain, sung)
}

#[test]
fn lyrics_added_on_one_side_are_one_conflict_not_one_per_beat() {
    let (plain, sung) = with_and_without_lyrics();
    let merged = merge_two(&sung, &plain, &[]);
    assert_eq!(merged.conflicts.len(), 1, "{:?}", merged.conflicts);
    let conflict = &merged.conflicts[0];
    assert_eq!(conflict.location, "Track 1: lyrics");
    let (mine, theirs) = conflict.values.clone().unwrap();
    assert!(mine.contains("la la la"), "{mine}");
    assert_eq!(theirs, "no lyrics");
    assert_eq!(merged.song.lyric_lines(merged.song.lyric_track()).len(), 1);
    // Theirs' lyrics (none) take the syllables off the beats too.
    let merged = merge_two(&sung, &plain, &[Choice::Theirs]);
    assert!(
        merged
            .song
            .lyric_lines(merged.song.lyric_track())
            .is_empty()
    );
    assert!(
        merged
            .song
            .inner()
            .tracks
            .iter()
            .flat_map(|track| &track.measures)
            .flat_map(|measure| &measure.voices)
            .flat_map(|voice| &voice.beats)
            .all(|beat| beat.lyrics.iter().all(String::is_empty))
    );
}

#[test]
fn a_tempo_change_and_a_fermata_conflict_read_in_words() {
    let mut base = base_song(2);
    let bar = MeasureIndex::new(1);
    let _ = base.set_measure_tempo(bar, 120).unwrap();
    let _ = base
        .set_fermata(bar, crate::Duration::ZERO, Some(crate::Fermata::Medium))
        .unwrap();
    let mut mine = base.clone();
    let _ = mine.set_measure_tempo(bar, 130).unwrap();
    let _ = mine
        .set_fermata(bar, crate::Duration::ZERO, Some(crate::Fermata::Long))
        .unwrap();
    let mut theirs = base.clone();
    let _ = theirs.set_measure_tempo(bar, 140).unwrap();
    let _ = theirs
        .set_fermata(bar, crate::Duration::ZERO, Some(crate::Fermata::VeryLong))
        .unwrap();
    let merged = merge(&base, &mine, &theirs, &[]);
    let tempo = merged
        .conflicts
        .iter()
        .find(|conflict| conflict.location.ends_with("tempo change"))
        .unwrap_or_else(|| panic!("a tempo conflict: {:?}", merged.conflicts));
    assert_eq!(
        tempo.values,
        Some(("130 BPM".to_owned(), "140 BPM".to_owned()))
    );
    let fermata = merged
        .conflicts
        .iter()
        .find(|conflict| conflict.location.ends_with("fermata"))
        .unwrap_or_else(|| panic!("a fermata conflict: {:?}", merged.conflicts));
    assert_eq!(
        fermata.values,
        Some(("Long".to_owned(), "Very long".to_owned()))
    );
}

#[test]
fn lyrics_on_two_tracks_are_decided_separately_and_name_their_first_different_bar() {
    // Four quarter notes in each of two bars on both tracks, so every syllable has a beat.
    let bar = crate::test_support::measure(
        (4, 4),
        vec![vec![crate::test_support::beat(4, &[(1, 1)]); 4]],
    );
    let tracks = (0usize..2)
        .map(|index| {
            crate::test_support::track(
                &format!("Track {}", index.saturating_add(1)),
                crate::test_support::GUITAR_6,
                vec![bar.clone(), bar.clone()],
            )
        })
        .collect();
    let base = crate::interop::from_gp(crate::test_support::song(tracks)).unwrap();
    let mut mine = base.clone();
    let mut theirs = base.clone();
    // Both sides start alike in bar 1 and differ from bar 2 on, track by track.
    for (song, word) in [(&mut mine, "mine"), (&mut theirs, "theirs")] {
        for track in 0..2 {
            let _ = song
                .set_lyric_line(
                    TrackIndex::new(track),
                    0,
                    MeasureIndex::new(0),
                    &format!("same same same same {word}"),
                )
                .unwrap();
        }
    }
    let merged = merge(&base, &mine, &theirs, &[Choice::Theirs, Choice::Mine]);
    assert_eq!(merged.conflicts.len(), 2, "{:?}", merged.conflicts);
    for (index, conflict) in merged.conflicts.iter().enumerate() {
        assert_eq!(
            conflict.location,
            format!("Track {}: lyrics", index.saturating_add(1))
        );
        assert_eq!(conflict.track, Some(index));
        assert_eq!(conflict.bar, Some(1), "bar 1 is the same, bar 2 differs");
    }
    let line = |track: TrackIndex| {
        merged
            .song
            .lyric_lines(track)
            .first()
            .map(|line| line.text.clone())
    };
    assert_eq!(
        line(TrackIndex::new(0)),
        Some("same same same same theirs".to_owned()),
        "track 1 took theirs"
    );
    assert_eq!(
        line(TrackIndex::new(1)),
        Some("same same same same mine".to_owned()),
        "track 2 took mine"
    );
    let syllables = |track: TrackIndex| -> Vec<String> {
        merged
            .song
            .lyric_syllables(track)
            .into_iter()
            .filter(|syllable| syllable.measure.get() == 1)
            .map(|syllable| syllable.text)
            .collect()
    };
    assert_eq!(syllables(TrackIndex::new(0)), ["theirs"]);
    assert_eq!(syllables(TrackIndex::new(1)), ["mine"]);
}

#[test]
fn lyrics_one_side_added_merge_with_notes_the_other_changed() {
    let (plain, sung) = with_and_without_lyrics();
    let mut changed = plain.clone();
    set_fret(&mut changed, 2, 0, 5);
    let merged = merge(&plain, &sung, &changed, &[]);
    assert!(merged.conflicts.is_empty(), "{:?}", merged.conflicts);
    assert_eq!(
        merged.song.lyric_lines(merged.song.lyric_track()),
        sung.lyric_lines(sung.lyric_track())
    );
    let merged = merge(&plain, &changed, &sung, &[]);
    assert!(merged.conflicts.is_empty(), "{:?}", merged.conflicts);
    assert_eq!(
        merged.song.lyric_lines(merged.song.lyric_track()),
        sung.lyric_lines(sung.lyric_track())
    );
}

/// `song` with a volume change in the first track's `bar`.
fn with_volume(song: &Song, bar: usize, value: f32) -> Song {
    let mut song = song.clone();
    let measure = &mut song.inner_mut().tracks[0].measures[bar];
    measure.mix_points.push(gscore_gp::MixPoint {
        position: 0.5,
        target: gscore_gp::MixTarget::Volume,
        value,
        gradual: false,
    });
    song
}

/// `song` with a second sound switched to in the first track's `bar`.
fn with_switch(song: &Song, bar: usize) -> Song {
    let mut song = song.clone();
    let switch = crate::SoundSwitch::new(0.5, 1, None);
    let _ = song
        .set_sound_switch(TrackIndex::new(0), MeasureIndex::new(bar), switch)
        .unwrap();
    song
}

#[test]
fn a_renamed_sound_is_no_sound_change_in_the_bars() {
    let named = |name: Option<&str>, at: usize, sound: usize| {
        let mut song = base_song(3);
        if let Some(name) = name {
            let switch = gscore_gp::SoundSwitch {
                position: 0.0,
                sound,
                value: Some(format!("Guitars;{name};User")),
            };
            let measure = &mut song.inner_mut().tracks[0].measures[at];
            measure.sound_switches.push(switch);
        }
        song
    };
    let count = |a: &Song, b: &Song| merge_two(a, b, &[]).conflicts.len();
    // The first sound, called otherwise or not named at all; a later switch, called otherwise.
    assert_eq!(
        count(&named(Some("Lead"), 0, 0), &named(Some("Lead_Edit"), 0, 0)),
        0
    );
    assert_eq!(count(&named(Some("Lead"), 0, 0), &named(None, 0, 0)), 0);
    assert_eq!(
        count(&named(Some("Lead"), 1, 1), &named(Some("Lead_Edit"), 1, 1)),
        0
    );
    // Back to the first sound in a later bar is a change, also in a song read from a file,
    // whose bars do not say which they are.
    let (mine, mut theirs) = (named(None, 1, 0), named(Some("Lead"), 1, 0));
    theirs.inner_mut().tracks[0].measures[1].header_index = 0;
    let merged = merge_two(&mine, &theirs, &[Choice::Theirs]);
    assert_eq!(merged.conflicts.len(), 1, "{:#?}", merged.conflicts);
    let track = &crate::interop::as_gp(&merged.song).tracks[0];
    assert_eq!(track.measures[1].sound_switches.len(), 1);
    // Another sound is a change, told by its name.
    let (mine, theirs) = (named(Some("Lead"), 1, 1), named(Some("Clean"), 1, 2));
    let merged = merge_two(&mine, &theirs, &[Choice::Theirs]);
    assert_eq!(merged.conflicts.len(), 1, "{:#?}", merged.conflicts);
    let values = merged.conflicts[0].values.clone().unwrap();
    assert!(
        values.0.contains("Lead") && values.1.contains("Clean"),
        "{values:?}"
    );
    let track = &crate::interop::as_gp(&merged.song).tracks[0];
    assert_eq!(track.measures[1].sound_switches[0].sound, 2);
}

#[test]
fn a_channel_strip_is_asked_about_only_beside_the_volume_and_pan_it_repeats() {
    let with = |eq: &str, pan: &str, volume: i8| {
        let mut song = base_song(2);
        let gp = song.inner_mut();
        gp.tracks[0].gpif_channel_strip = Some(format!(
            "<ChannelStrip version=\"E56\"><Parameters>{eq} 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0 0.5 \
             {pan} 0.6 0.5 0.5 0.5</Parameters><Automations><Automation><Type>DSPParam_11</Type>\
             <Bar>0</Bar><Position>0</Position><Value>{pan}</Value></Automation></Automations>\
             </ChannelStrip>"
        ));
        let channel = gp.tracks[0].channel_index;
        gp.channels[channel].volume = volume;
        song
    };
    let places = |a: &Song, b: &Song| -> Vec<String> {
        let merged = merge_two(a, b, &[]);
        merged
            .conflicts
            .iter()
            .map(|c| c.location.clone())
            .collect()
    };
    let mine = with("0.5", "0.1", 80);
    assert_eq!(places(&mine, &with("0.5", "0.9", 80)), [""; 0]);
    assert_eq!(places(&mine, &with("0.5", "0.9", 90)), ["Track 1: volume"]);
    let other = with("0.7", "0.1", 80);
    assert_eq!(places(&mine, &other), ["Track 1: Guitar Pro channel strip"]);
    let merged = merge_two(&mine, &other, &[Choice::Theirs]);
    let strip = &crate::interop::as_gp(&merged.song).tracks[0].gpif_channel_strip;
    assert!(
        strip.as_ref().unwrap().contains("<Parameters>0.7 "),
        "{strip:?}"
    );
}

#[test]
fn a_color_is_written_the_same_way_everywhere() {
    let mut other = base_song(2);
    let color = TrackColor::new(0x00_12_34_ab);
    let _ = other.set_track_color(TrackIndex::new(0), color).unwrap();
    let _ = other
        .set_section(MeasureIndex::new(1), "Verse", color)
        .unwrap();
    let merged = merge_two(&other, &base_song(2), &[]);
    let values: Vec<_> = merged
        .conflicts
        .iter()
        .filter_map(|c| c.values.clone())
        .collect();
    assert!(
        values.iter().any(|(mine, _)| mine == "#1234ab"),
        "{values:?}"
    );
    let section = ("Verse\ncolor: #1234ab".to_owned(), "no section".to_owned());
    assert!(values.contains(&section), "{values:?}");
}

/// Songs with the first track's bar 2 changed only in how it sounds.
fn sounding_differently() -> (Song, Vec<Song>) {
    let mut base = base_song(3);
    let sound = crate::SoundEntry {
        name: "Second".to_owned(),
        path: String::new(),
        role: None,
        program: Some(30),
    };
    let _ = base.add_track_sound(TrackIndex::new(0), sound).unwrap();
    let _ = base.insert_track(TrackIndex::new(1)).unwrap();
    let _ = base.rename_track(TrackIndex::new(1), "Bass").unwrap();
    for bar in 0..3 {
        set_fret(&mut base, bar, 0, [3, 4, 5][bar]);
    }
    let mut pedal = base.clone();
    let span = crate::PedalSpan {
        start: crate::PedalSpot::new(1, 0.25),
        end: crate::PedalSpot::new(1, 1.0),
    };
    let _ = pedal.set_pedal(TrackIndex::new(0), span, true).unwrap();
    let changed = vec![with_volume(&base, 1, 0.25), with_switch(&base, 1), pedal];
    (base, changed)
}

#[test]
fn a_bar_or_track_deleted_on_one_side_asks_when_the_other_changed_how_it_sounds() {
    let (base, changed) = sounding_differently();
    for (index, louder) in changed.iter().enumerate() {
        let mut without_bar = base.clone();
        let _ = without_bar.delete_measure(MeasureIndex::new(1)).unwrap();
        let mut without_track = base.clone();
        let _ = without_track.delete_track(TrackIndex::new(0)).unwrap();
        for (kind, without) in [
            (ConflictKind::BarStructure, &without_bar),
            (ConflictKind::TrackStructure, &without_track),
        ] {
            for (mine, theirs) in [(louder, without), (without, louder)] {
                let merged = merge(&base, mine, theirs, &[]);
                let kinds: Vec<_> = merged.conflicts.iter().map(|c| c.kind).collect();
                assert_eq!(kinds, [kind], "change {index}");
            }
        }
    }
}

#[test]
fn a_new_rhythm_and_a_change_of_volume_or_sound_in_one_bar_merge() {
    let (base, changed) = sounding_differently();
    let mut rhythm = base.clone();
    let _ = rhythm
        .insert_beat(at(1, 0), NoteValue::new(4, 0, None).unwrap())
        .unwrap();
    let (track, bar) = (TrackIndex::new(0), MeasureIndex::new(1));
    for (index, louder) in changed.iter().enumerate() {
        for (mine, theirs) in [(louder, &rhythm), (&rhythm, louder)] {
            let merged = merge(&base, mine, theirs, &[]);
            let song = &merged.song;
            assert!(
                merged.conflicts.is_empty(),
                "change {index}: {:?}",
                merged.conflicts
            );
            assert_eq!(fret_at(song, 1, 1), Some(4), "change {index}: the rhythm");
            assert_eq!(song.mix_points(track, bar), louder.mix_points(track, bar));
            assert_eq!(song.pedal_marks(track, bar), louder.pedal_marks(track, bar));
            assert_eq!(
                song.sound_switches(track, bar),
                louder.sound_switches(track, bar)
            );
        }
    }
}

#[test]
fn two_new_tracks_with_one_name_and_other_notes_are_a_question() {
    let base = base_song(2);
    let added = |fret: Option<u8>| {
        let mut song = base.clone();
        let _ = song.insert_track(TrackIndex::new(1)).unwrap();
        let _ = song.rename_track(TrackIndex::new(1), "Bass").unwrap();
        if let Some(fret) = fret {
            let mut first = at(0, 0);
            first.track = TrackIndex::new(1);
            let string = StringNumber::new(1).unwrap();
            let _ = song
                .set_note(first, string, Fret::new(fret).unwrap())
                .unwrap();
        }
        song
    };
    // The same track on both sides is one track.
    let merged = merge(&base, &added(Some(3)), &added(Some(3)), &[]);
    assert!(merged.conflicts.is_empty(), "{:?}", merged.conflicts);
    assert_eq!(merged.song.track_count(), 2);
    for mine in [Some(5), None] {
        let merged = merge(&base, &added(mine), &added(Some(3)), &[]);
        assert_eq!(merged.conflicts.len(), 1, "{mine:?}: the notes got lost");
        assert_eq!(merged.conflicts[0].kind, ConflictKind::TrackStructure);
    }
}

/// `song` with a master volume (or pan) change at the start of `bar`.
fn with_master(song: &Song, bar: usize, target: crate::MixTarget, value: u8) -> Song {
    let mut song = song.clone();
    let point = crate::MixPoint {
        position: 0.0,
        target,
        value,
        gradual: false,
    };
    let _ = song
        .set_master_point(MeasureIndex::new(bar), point)
        .unwrap();
    song
}

fn master_bars(song: &Song, target: crate::MixTarget) -> Vec<(usize, u8)> {
    let points = song.written_master_points(target).into_iter();
    points
        .map(|(bar, point)| (bar.get(), point.value))
        .collect()
}

#[test]
fn master_changes_merge_bar_by_bar_and_go_with_their_bars() {
    use crate::MixTarget::{Pan, Volume};
    let mut base = base_song(6);
    for bar in 0..6 {
        set_fret(&mut base, bar, 0, bar as u8 + 1);
    }
    let base = with_master(&base, 4, Volume, 90);
    // Mine puts a bar in front of the change and pans; theirs changes the volume elsewhere.
    let mut mine = with_master(&base, 5, Pan, 20);
    let _ = mine.insert_measure(MeasureIndex::new(2)).unwrap();
    set_fret(&mut mine, 2, 0, 12);
    let theirs = with_master(&base, 3, Volume, 50);
    for (mine, theirs) in [(&mine, &theirs), (&theirs, &mine)] {
        let merged = merge(&base, mine, theirs, &[]);
        assert!(merged.conflicts.is_empty(), "{:?}", merged.conflicts);
        assert_eq!(master_bars(&merged.song, Volume), [(4, 50), (5, 90)]);
        assert_eq!(master_bars(&merged.song, Pan), [(6, 20)]);
    }
    // Without a change of its own a side's list stays as it is.
    let merged = merge(&base, &base, &base, &[]);
    assert_eq!(
        merged.song.inner().gpif_master_effects,
        base.inner().gpif_master_effects
    );
    // The same bar on both sides is a question, in words.
    let louder = with_master(&base, 4, Volume, 120);
    let softer = with_master(&base, 4, Volume, 10);
    let merged = merge(&base, &louder, &softer, &[Choice::Theirs]);
    let [conflict] = merged.conflicts.as_slice() else {
        panic!("{:?}", merged.conflicts);
    };
    assert_eq!(conflict.location, "bar 5: master volume changes");
    assert_eq!(conflict.values, Some(("120".to_owned(), "10".to_owned())));
    assert_eq!(master_bars(&merged.song, Volume), [(4, 10)]);
}

#[test]
fn switched_off_automation_merges_volume_and_pan_apart() {
    use crate::MixTarget::{Pan, Volume};
    let track = TrackIndex::new(0);
    let base = with_master(&with_master(&base_song(3), 1, Volume, 90), 1, Pan, 20);
    let (mut mine, mut theirs) = (base.clone(), base.clone());
    let _ = mine.switch_mix_points(track, Volume, false).unwrap();
    let _ = mine.switch_master_points(Volume, false).unwrap();
    let _ = theirs.switch_mix_points(track, Pan, false).unwrap();
    let _ = theirs.switch_master_points(Pan, false).unwrap();
    let merged = merge(&base, &mine, &theirs, &[]);
    assert!(merged.conflicts.is_empty(), "{:?}", merged.conflicts);
    for target in [Volume, Pan] {
        assert!(!merged.song.mix_points_play(track, target), "{target:?}");
        assert!(!merged.song.master_points_play(target), "{target:?}");
    }
    assert_eq!(master_bars(&merged.song, Volume), [(1, 90)]);
}

#[test]
fn volume_and_pan_of_one_bar_merge_and_two_volumes_are_a_question() {
    let track = TrackIndex::new(0);
    let set = |song: &Song, target, value| {
        let mut song = song.clone();
        let bar = MeasureIndex::new(1);
        let point = crate::MixPoint {
            position: 0.5,
            target,
            value,
            gradual: false,
        };
        let _ = song.set_mix_point(track, bar, point).unwrap();
        song
    };
    let base = base_song(3);
    let louder = set(&base, crate::MixTarget::Volume, 120);
    let panned = set(&base, crate::MixTarget::Pan, 10);
    let merged = merge(&base, &louder, &panned, &[]);
    assert!(merged.conflicts.is_empty(), "{:?}", merged.conflicts);
    let points = merged.song.mix_points(track, MeasureIndex::new(1));
    assert_eq!(points.len(), 2);
    let softer = set(&base, crate::MixTarget::Volume, 30);
    let merged = merge(&base, &louder, &softer, &[]);
    let [conflict] = merged.conflicts.as_slice() else {
        panic!("{:?}", merged.conflicts);
    };
    assert_eq!(conflict.location, "bar 2, Track 1: volume changes");
    let values = ("at 50%: 120".to_owned(), "at 50%: 30".to_owned());
    assert_eq!(conflict.values, Some(values));
}

#[test]
fn a_tempo_within_a_bar_is_not_lost_beside_a_new_rhythm() {
    let base = base_song(3);
    let mut rhythm = base.clone();
    set_fret(&mut rhythm, 1, 0, 3);
    for place in [0.25, 0.3] {
        let mut slower = base.clone();
        let _ = slower
            .set_tempo_point(MeasureIndex::new(1), place, 70, true)
            .unwrap();
        for (mine, theirs) in [(&slower, &rhythm), (&rhythm, &slower)] {
            let merged = merge(&base, mine, theirs, &[]);
            assert!(merged.conflicts.is_empty(), "{:?}", merged.conflicts);
            assert_eq!(merged.song.tempo_changes(), slower.tempo_changes());
            assert_eq!(fret_at(&merged.song, 1, 0), Some(3));
        }
    }
}

/// Mute with the other side's solo, or a drum kit with the other side's instrument, is no
/// track that can be saved: one question each, and its side is taken whole.
#[test]
fn what_only_goes_together_on_a_track_is_one_question() {
    let side = |edit: fn(&mut gscore_gp::Track)| {
        let mut song = base_song(2);
        edit(&mut song.inner_mut().tracks[0]);
        song
    };
    let first = |song: &Song| crate::interop::as_gp(song).tracks[0].clone();
    let (mute, solo) = (
        side(|track| track.mute = true),
        side(|track| track.solo = true),
    );
    let base = base_song(2);
    for (choice, wanted) in [
        (Choice::Mine, (true, false)),
        (Choice::Theirs, (false, true)),
    ] {
        let merged = merge(&base, &mute, &solo, &[choice]);
        assert_eq!(merged.conflicts.len(), 1, "{:#?}", merged.conflicts);
        let track = first(&merged.song);
        assert_eq!((track.mute, track.solo), wanted);
    }
    let mut kit = base.clone();
    let _ = kit.set_track_drums(TrackIndex::new(0), true).unwrap();
    for choice in [Choice::Mine, Choice::Theirs] {
        let merged = merge_two(&kit, &base, &[choice; 9]);
        let own = first(if choice == Choice::Mine { &kit } else { &base });
        let track = first(&merged.song);
        assert_eq!(track.percussion_track, own.percussion_track);
        assert_eq!(track.instrument_type, own.instrument_type);
        assert_eq!(track.strings, own.strings);
    }
}

/// A tempo's label, sign and glide have no place without the tempo.
#[test]
fn a_label_does_not_stay_without_its_tempo() {
    let base = base_song(3);
    let mut labelled = base.clone();
    let header = &mut labelled.inner_mut().measure_headers[1];
    (header.tempo, header.gradual_tempo) = (77, true);
    header.tempo_name = "Slow".to_owned();
    // The tempo from the song without one, everything else from the other.
    let merged = merge_two(&labelled, &base, &[Choice::Theirs]);
    let header = &crate::interop::as_gp(&merged.song).measure_headers[1];
    assert_eq!((header.tempo, header.gradual_tempo), (0, false));
    assert_eq!(header.tempo_name, "");
}
