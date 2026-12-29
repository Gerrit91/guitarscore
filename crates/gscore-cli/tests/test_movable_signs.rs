//! Every sign in the score can be moved by hand: a song with one of each, in every choice of
//! staves, and each sign goes where it is put, alone.

#![allow(clippy::panic, clippy::unwrap_used, clippy::arithmetic_side_effects)]
#![allow(unused_crate_dependencies)]

use std::collections::BTreeSet;

use gscore_edit::TabEditor;
use gscore_layout::{Fonts, Layout, LayoutOptions, MovableMark, Point, ScoreMarkKind};
use gscore_model::testing::GUITAR_6;
use gscore_model::{MarkKind, TrackIndex};

const TRACK: TrackIndex = TrackIndex::new(0);

fn editor() -> TabEditor {
    let song = gscore_model::testing::song(&[GUITAR_6], 14).unwrap();
    let mut editor = TabEditor::new(song, TRACK);
    // Four quarters in every bar first.
    let bars = (1..=14).flat_map(|bar| (1..=4).map(move |beat| (bar, beat)));
    let notes = bars.map(|(bar, beat)| {
        let fret = 4 + beat;
        format!("set_fret measure={bar} beat={beat} string=2 fret={fret}")
    });
    let signs = include_str!("scripts/every_sign.txt").lines();
    let lines: Vec<String> = notes.chain(signs.map(str::to_owned)).collect();
    for line in &lines {
        if let Some(command) = gscore_edit::parse_line(line).unwrap() {
            editor
                .execute_command(command)
                .unwrap_or_else(|error| panic!("{line}: {error}"));
        }
    }
    editor
}

fn page(editor: &TabEditor) -> Layout {
    let (options, fonts) = (LayoutOptions::default(), Fonts::bundled().unwrap());
    gscore_layout::layout_track(editor.song(), TRACK, &options, &fonts).unwrap()
}

fn same<'a>(page: &'a Layout, mark: &MovableMark) -> &'a MovableMark {
    let mut own = page.movable.iter();
    own.find(|own| (own.at, own.mark) == (mark.at, mark.mark))
        .unwrap_or_else(|| panic!("{:?} at {:?} is gone", mark.mark, mark.at))
}

#[test]
fn every_sign_can_be_moved_alone() {
    let mut editor = editor();
    if let Some(path) = std::env::var_os("EVERY_SIGN") {
        let saved = gscore_io::export::export_to_bytes(editor.song(), gscore_io::FileFormat::Gp);
        std::fs::write(path, saved.unwrap()).unwrap();
    }
    let mut kinds = BTreeSet::new();
    for staves in ["both", "tab", "notation"] {
        let line = format!("set_track_staves staves={staves}");
        let command = gscore_edit::parse_line(&line).unwrap().unwrap();
        editor.execute_command(command).unwrap();
        let before = page(&editor);
        for (index, mark) in before.movable.iter().enumerate() {
            let what = format!("{:?} at {:?} on {staves}", mark.mark, mark.at);
            let twice = before.movable.iter().skip(index + 1);
            assert!(
                !twice
                    .clone()
                    .any(|own| (own.at, own.mark) == (mark.at, mark.mark)),
                "{what} is there twice"
            );
            kinds.insert(mark.mark.id());
            let mut song = editor.song().clone();
            let to = Point::new(mark.corner.x, mark.corner.y - 1.5);
            let place = Some(mark.place_at(to));
            let _ = song
                .set_mark_place(mark.at, mark.mark, place)
                .unwrap_or_else(|error| panic!("{what}: {error}"));
            let options = LayoutOptions::default();
            let fonts = Fonts::bundled().unwrap();
            let after = gscore_layout::layout_track(&song, TRACK, &options, &fonts).unwrap();
            for old in &before.movable {
                let new = same(&after, old);
                let own = (old.at, old.mark) == (mark.at, mark.mark);
                let y = if own { to.y } else { old.corner.y };
                assert!(new.moved == own, "{what}: {:?}", new.mark);
                assert!(
                    (new.corner.x - old.corner.x).abs() < 0.02 && (new.corner.y - y).abs() < 0.02,
                    "{what}: {:?} {:?} {:?}",
                    old.mark,
                    old.corner,
                    new.corner
                );
            }
            // A click finds it where it is.
            let clicked = |page: &Layout| {
                let at = page.marks.iter().find(|own| match own.kind {
                    ScoreMarkKind::Section { measure } => {
                        mark.mark.kind == MarkKind::Section && measure == mark.at.measure
                    }
                    ScoreMarkKind::SoundSwitch { measure, .. } => {
                        mark.mark.kind == MarkKind::Sound && measure == mark.at.measure
                    }
                    _ => false,
                });
                at.map(|own| own.rect.origin.y)
            };
            if let (Some(old), Some(new)) = (clicked(&before), clicked(&after)) {
                assert!((old - new - 1.5).abs() < 0.02, "{what}: {old} {new}");
            }
        }
    }
    let missing: Vec<&str> = gscore_model::BeatMark::ids()
        .filter(|id| !kinds.contains(id))
        .collect();
    assert_eq!(missing, Vec::<&str>::new());
}

/// A mark over barlines is one, and one of its own on the next line of the page.
#[test]
fn a_barre_over_a_line_break_is_one_mark_on_each_line() {
    let mut editor = editor();
    let count = |editor: &TabEditor| {
        let page = page(editor);
        let marks = page.movable.iter();
        marks.filter(|own| own.mark.kind == MarkKind::Barre).count()
    };
    let bar = {
        let page = page(&editor);
        let mut marks = page.movable.iter();
        let barre = marks.find(|own| own.mark.kind == MarkKind::Barre);
        barre.unwrap().at.measure
    };
    let next = gscore_model::MeasureIndex::new(bar.get() + 1);
    // Counted from the verse, which starts a line at the second bar.
    let ends = u8::try_from(next.get() - 1).unwrap();
    for (first_line, marks) in [(None, 1), (Some(ends), 2)] {
        let mut song = editor.song().clone();
        // Narrow enough that all bars up to the barre's end share a line.
        for measure in (0..=next.get()).map(gscore_model::MeasureIndex::new) {
            let _ = song
                .set_measure_scale(gscore_model::ScaleScope::Song, measure, Some(0.5))
                .unwrap();
        }
        let first = gscore_model::MeasureIndex::new(1);
        let track = gscore_model::LineScope::Track(TRACK);
        let _ = song.set_line_bars(track, first, 0, first_line).unwrap();
        editor = TabEditor::new(song, TRACK);
        assert_eq!(count(&editor), marks, "{first_line:?}");
    }
}
