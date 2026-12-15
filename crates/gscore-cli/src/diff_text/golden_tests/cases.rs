//! The diff golden scenarios built from `testdata/basic/` edits.

use super::*;

#[test]
fn diff_fret_golden() {
    let old = load("basic/steel_guitar_dadgad.gp");
    let new = edited(
        "basic/steel_guitar_dadgad.gp",
        &["set_fret track=1 measure=1 beat=1 string=6 fret=7"],
    );
    let diff = SongDiff {
        song: Vec::new(),
        bars: BarAlignment(vec![BarPair::Changed { old: 0, new: 0 }]),
        headers: Vec::new(),
        tracks: vec![matched_track(0, 0, |track| {
            if let TrackDiff::Matched { bars, .. } = track {
                bars.push(BarDiff {
                    old: Some(0),
                    new: Some(0),
                    voices: vec![VoiceDiff {
                        voice: 0,
                        beats: vec![BeatChange::Changed {
                            at: BeatPos {
                                index: 0,
                                onset: Fraction::new(0, 1),
                            },
                            beat: Vec::new(),
                            notes: vec![NoteChange::Changed {
                                string: 6,
                                fields: vec![field("fret", "0", "7")],
                            }],
                        }],
                    }],
                    rhythm_changed: false,
                });
            }
        })],
        summaries: Vec::new(),
    };
    check_golden(
        "diff_fret",
        &render(&old, &new, &diff, &SoundDiff::default()),
    );
}

#[test]
fn diff_inserted_bars_golden() {
    let old = load("basic/steel_guitar_dadgad.gp");
    let new = edited(
        "basic/steel_guitar_dadgad.gp",
        &["insert_measure measure=2"],
    );
    let diff = SongDiff {
        song: Vec::new(),
        bars: BarAlignment(vec![
            BarPair::Same { old: 0, new: 0 },
            BarPair::Inserted { new: 1 },
        ]),
        headers: Vec::new(),
        tracks: vec![matched_track(0, 0, |track| {
            if let TrackDiff::Matched { bars, .. } = track {
                bars.push(BarDiff {
                    old: None,
                    new: Some(1),
                    voices: vec![VoiceDiff {
                        voice: 0,
                        beats: vec![BeatChange::Added {
                            at: BeatPos {
                                index: 0,
                                onset: Fraction::new(0, 1),
                            },
                            beat: Vec::new(),
                            notes: Vec::new(),
                            description: "whole rest".to_owned(),
                        }],
                    }],
                    rhythm_changed: false,
                });
            }
        })],
        summaries: Vec::new(),
    };
    check_golden(
        "diff_inserted_bars",
        &render(&old, &new, &diff, &SoundDiff::default()),
    );
}

#[test]
fn diff_deleted_bars_golden() {
    let old = edited(
        "basic/steel_guitar_dadgad.gp",
        &["insert_measure measure=2"],
    );
    let new = load("basic/steel_guitar_dadgad.gp");
    let diff = SongDiff {
        song: Vec::new(),
        bars: BarAlignment(vec![
            BarPair::Same { old: 0, new: 0 },
            BarPair::Removed { old: 1 },
        ]),
        headers: Vec::new(),
        tracks: vec![matched_track(0, 0, |track| {
            if let TrackDiff::Matched { bars, .. } = track {
                bars.push(BarDiff {
                    old: Some(1),
                    new: None,
                    voices: vec![VoiceDiff {
                        voice: 0,
                        beats: vec![BeatChange::Removed {
                            at: BeatPos {
                                index: 0,
                                onset: Fraction::new(0, 1),
                            },
                            beat: Vec::new(),
                            notes: Vec::new(),
                            description: "whole rest".to_owned(),
                        }],
                    }],
                    rhythm_changed: false,
                });
            }
        })],
        summaries: Vec::new(),
    };
    check_golden(
        "diff_deleted_bars",
        &render(&old, &new, &diff, &SoundDiff::default()),
    );
}

#[test]
fn diff_added_track_golden() {
    let old = load("basic/steel_guitar_dadgad.gp");
    let new = edited(
        "basic/steel_guitar_dadgad.gp",
        &[
            "duplicate_track track=1",
            "rename_track track=2 name=Rhythm",
        ],
    );
    let diff = SongDiff {
        bars: aligned(1),
        tracks: vec![TrackDiff::Added {
            new: 1,
            name: "Rhythm".to_owned(),
            instrument: "Steel Guitar".to_owned(),
        }],
        ..SongDiff::default()
    };
    check_golden(
        "diff_added_track",
        &render(&old, &new, &diff, &SoundDiff::default()),
    );
}

#[test]
fn diff_renamed_track_golden() {
    let old = load("basic/steel_guitar_dadgad.gp");
    let new = edited(
        "basic/steel_guitar_dadgad.gp",
        &["rename_track track=1 name=Lead"],
    );
    let diff = SongDiff {
        bars: aligned(1),
        tracks: vec![TrackDiff::Matched {
            old: 0,
            new: 0,
            renamed: Some(("Steel Guitar".to_owned(), "Lead".to_owned())),
            fields: Vec::new(),
            sound_changes: Vec::new(),
            bars: Vec::new(),
        }],
        ..SongDiff::default()
    };
    check_golden(
        "diff_renamed_track",
        &render(&old, &new, &diff, &SoundDiff::default()),
    );
}

#[test]
fn diff_tempo_section_golden() {
    let old = load("basic/note_lengths.gp");
    let new = edited(
        "basic/note_lengths.gp",
        &[
            "set_tempo tempo=90",
            "set_measure_tempo measure=3 tempo=100",
            "set_section measure=3 title=Intro",
        ],
    );
    let diff = SongDiff {
        song: vec![field("tempo", "120", "90")],
        bars: aligned(9),
        headers: vec![HeaderChange {
            old: Some(2),
            new: Some(2),
            fields: vec![
                field("tempo change", "nothing", "100"),
                field("section", "nothing", "Intro"),
            ],
        }],
        tracks: Vec::new(),
        summaries: Vec::new(),
    };
    check_golden(
        "diff_tempo_section",
        &render(&old, &new, &diff, &SoundDiff::default()),
    );
}

#[test]
fn diff_sound_knob_golden() {
    let old = load("basic/steel_guitar_dadgad.gp");
    let new = edited(
        "basic/steel_guitar_dadgad.gp",
        &[
            "set_track_volume track=1 volume=80",
            "set_track_pan track=1 pan=40",
        ],
    );
    let diff = SongDiff {
        bars: aligned(1),
        tracks: vec![matched_track(0, 0, |track| {
            if let TrackDiff::Matched { fields, .. } = track {
                fields.push(field("volume", "101", "80"));
                fields.push(field("pan", "64", "40"));
            }
        })],
        ..SongDiff::default()
    };
    check_golden(
        "diff_sound_knob",
        &render(&old, &new, &diff, &SoundDiff::default()),
    );
}

#[test]
fn diff_chain_block_golden() {
    let song = load("basic/steel_guitar_dadgad.gp");
    let sound = SoundDiff {
        tracks: vec![
            TrackSoundDiff {
                old: Some(0),
                new: Some(0),
                name: "Steel Guitar".to_owned(),
                tone_name: None,
                added: false,
                removed: false,
                unreadable: false,
                fields: vec![field("output level", "100 %", "80 %")],
                blocks: vec![
                    BlockChange {
                        slot: Some(1),
                        label: "Amp".to_owned(),
                        kind: BlockChangeKind::Changed,
                        changes: vec![field("gain", "4.5", "6.0")],
                    },
                    BlockChange {
                        slot: Some(3),
                        label: "Delay".to_owned(),
                        kind: BlockChangeKind::Added,
                        changes: vec![field("time", "", "380 ms"), field("mix", "", "25 %")],
                    },
                ],
            },
            TrackSoundDiff {
                old: None,
                new: Some(1),
                name: "Rhythm".to_owned(),
                tone_name: Some("Clean".to_owned()),
                added: true,
                removed: false,
                unreadable: false,
                fields: Vec::new(),
                blocks: Vec::new(),
            },
        ],
        buses: vec![field("reverb size", "2.0", "3.0")],
        master: vec![BlockChange {
            slot: None,
            label: "Compressor".to_owned(),
            kind: BlockChangeKind::Changed,
            changes: vec![field("threshold", "-18 dB", "-20 dB")],
        }],
    };
    check_golden(
        "diff_chain_block",
        &render(&song, &song, &SongDiff::default(), &sound),
    );
}

#[test]
fn diff_layout_golden() {
    let old = load("basic/note_lengths.gp");
    let new = edited(
        "basic/note_lengths.gp",
        &["set_page_setup width=216 height=279"],
    );
    let diff = SongDiff {
        bars: aligned(9),
        summaries: vec![Summary {
            what: "page setup",
            before: "A4".to_owned(),
            after: "Letter".to_owned(),
        }],
        ..SongDiff::default()
    };
    check_golden(
        "diff_layout",
        &render(&old, &new, &diff, &SoundDiff::default()),
    );
}

#[test]
fn diff_identical_golden() {
    let song = load("basic/steel_guitar_dadgad.gp");
    let diff = SongDiff {
        bars: aligned(1),
        ..SongDiff::default()
    };
    check_golden(
        "diff_identical",
        &render(&song, &song, &diff, &SoundDiff::default()),
    );
}

#[test]
fn color_paints_removed_values_red_and_added_values_green() {
    let song = load("basic/steel_guitar_dadgad.gp");
    let diff = SongDiff {
        song: vec![field("tempo", "120", "90")],
        bars: aligned(1),
        ..SongDiff::default()
    };
    let options = RenderOptions {
        old_label: "old.gp".to_owned(),
        new_label: "new.gp".to_owned(),
        width: 100,
        paint: Paint::new(ColorChoice::Always.enabled(false)),
    };
    let out = render_diff(&song, &song, &diff, &SoundDiff::default(), &options);
    assert!(out.contains("\x1b[31m120\x1b[0m"), "{out}");
    assert!(out.contains("\x1b[32m90\x1b[0m"), "{out}");
}
