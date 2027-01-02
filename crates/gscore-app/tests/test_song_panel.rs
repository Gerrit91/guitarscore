//! The track panel's two tabs: the Song tab (the song's information and its section list,
//! whose rows select all their bars) and the Track tab.

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::arithmetic_side_effects
)]
#![allow(unused_crate_dependencies)]

use std::path::PathBuf;
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use gscore_app::{GuitarScoreApp, MeasureSelection};
use gscore_edit::{Command, Selection};
use gscore_model::{MeasureIndex, Section};

mod common;

/// `note_lengths.gp` (nine bars, one track) with sections at bars 1, 3 and 6, rendered
/// offscreen when `gpu` (for a snapshot).
fn song_with_sections(gpu: bool) -> Harness<'static, GuitarScoreApp> {
    with_sections(
        gpu,
        "note_lengths.gp",
        [(0, "Intro"), (2, "Verse"), (5, "Chorus")],
    )
}

/// The app with the basic test song `name` and these sections, by their first bars.
fn with_sections(
    gpu: bool,
    name: &str,
    sections: [(usize, &str); 3],
) -> Harness<'static, GuitarScoreApp> {
    let basic = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/basic");
    let file = basic.join(name);
    let builder = Harness::builder().with_size(egui::vec2(1000.0, 700.0));
    let builder = if gpu { builder.wgpu() } else { builder };
    let mut harness = builder.build_eframe(|cc| GuitarScoreApp::new(&cc.egui_ctx, Some(file)));
    let started = Instant::now();
    harness.step();
    while harness.state().is_busy() {
        assert!(started.elapsed() < Duration::from_secs(30), "timed out");
        harness.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    {
        let editor = harness
            .state_mut()
            .document_mut()
            .expect("a document")
            .editor_mut();
        for (measure, title) in sections {
            editor
                .execute_command(Command::SetSection {
                    measure: MeasureIndex::new(measure),
                    title: title.to_owned(),
                    color: Section::DEFAULT_COLOR,
                })
                .expect("the section is set");
        }
    }
    harness.run();
    harness
}

#[test]
fn the_panel_offers_the_song_and_the_track_and_the_song_has_its_sections() {
    let mut harness = song_with_sections(false);
    // The track's settings are shown at first: the panel opens on the Track tab.
    harness.get_by_label("Track tab");
    harness.get_by_label("Instrument");
    assert!(harness.query_by_label("Title field").is_none());
    // The Song tab has the song's information and one row per section, each with its bars.
    harness.get_by_label("Song tab").click();
    harness.run();
    harness.get_by_label("Title field");
    harness.get_by_label("Artist field");
    assert!(harness.query_by_label("Instrument").is_none());
    harness.get_by_label("Go to section Intro");
    harness.get_by_label("Go to section Verse");
    harness.get_by_label("Go to section Chorus");
    // And back: the track's settings are as they were.
    harness.get_by_label("Track tab").click();
    harness.run();
    harness.get_by_label("Instrument");
}

/// Double-clicks a section's row in the Song tab, which selects its bars.
fn select_section(harness: &mut Harness<'static, GuitarScoreApp>, title: &str) {
    let at = section_row(harness, title);
    clicks_at(harness, at, 2);
}

/// The sections as they are in the song: their first bars and names.
fn section_order(harness: &Harness<'static, GuitarScoreApp>) -> Vec<(usize, String)> {
    let song = harness.state().document().unwrap().song();
    let named = |bar| Some((bar, song.section(MeasureIndex::new(bar))?.title));
    (0..song.measure_count()).filter_map(named).collect()
}

/// Right-clicks `at` and chooses Copy, with or without its keys behind it.
fn copy_at(harness: &mut Harness<'static, GuitarScoreApp>, at: egui::Pos2) -> Option<usize> {
    // The window's own menu.
    let others = harness.query_all_by_label("Track").count();
    harness.hover_at(at);
    harness.run();
    for pressed in [true, false] {
        harness.input_mut().events.push(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        harness.run();
    }
    let tracks = harness.query_all_by_label("Track").count();
    assert_eq!(tracks, others, "only its bars");
    let entry = harness.query_all_by_label_contains("Copy").last();
    entry.expect("the entry").click();
    harness.run();
    let editor = harness.state().document().unwrap().editor();
    editor.clipboard_bars()
}

fn selected(harness: &Harness<'static, GuitarScoreApp>) -> Option<(usize, usize)> {
    let selection = harness.state().selection()?;
    assert_eq!(selection.track, None);
    Some((selection.start(), selection.end()))
}

#[test]
fn a_right_click_on_a_section_or_bar_number_copies_its_bars() {
    let mut harness = song_with_sections(false);
    // A section in the grid is selected first.
    let verse = section_band(&harness, 3);
    assert_eq!(copy_at(&mut harness, verse), Some(3));
    assert_eq!(selected(&harness), Some((2, 4)));
    // A bar number: that bar, in every track.
    let number = section_band(&harness, 7) - egui::vec2(0.0, 15.0);
    assert_eq!(copy_at(&mut harness, number), Some(1));
    assert_eq!(selected(&harness), Some((7, 7)));
    // In a selection: all of it.
    clicks_at(&mut harness, verse, 3);
    assert_eq!(copy_at(&mut harness, number), Some(9));
    assert_eq!(selected(&harness), Some((0, 8)));
    // A row of the Song tab's list.
    harness.get_by_label("Song tab").click();
    harness.run();
    clicks_at(&mut harness, verse, 1);
    let chorus = section_row(&harness, "Chorus");
    assert_eq!(copy_at(&mut harness, chorus), Some(4));
    assert_eq!(selected(&harness), Some((5, 8)));
}

#[test]
fn a_click_on_a_section_row_goes_there_and_selects_nothing() {
    let mut harness = song_with_sections(false);
    harness.get_by_label("Song tab").click();
    harness.run();
    let cursor = |harness: &Harness<'static, GuitarScoreApp>| {
        let editor = harness.state().document().unwrap().editor();
        editor.cursor().measure.get()
    };
    let verse = section_row(&harness, "Verse");
    clicks_at(&mut harness, verse, 1);
    assert_eq!((selected(&harness), cursor(&harness)), (None, 2));
    clicks_at(&mut harness, verse, 2);
    assert_eq!((selected(&harness), cursor(&harness)), (Some((2, 4)), 2));
    clicks_at(&mut harness, verse, 3);
    assert_eq!((selected(&harness), cursor(&harness)), (Some((0, 8)), 2));
    clicks_at(&mut harness, verse, 1);
    assert_eq!(selected(&harness), None);
}

/// Escape while bars hang on the mouse puts them back; letting the button go then does
/// nothing, and a selection that was dragged stays.
#[test]
fn escape_puts_dragged_bars_back() {
    let mut harness = song_with_sections(false);
    let before = section_order(&harness);
    let give_up = |harness: &mut Harness<'static, GuitarScoreApp>, from, to| {
        harness.hover_at(from);
        harness.run();
        harness.drag_at(from);
        harness.step();
        harness.hover_at(from + egui::vec2(10.0, 0.0));
        harness.step();
        harness.hover_at(to);
        harness.step();
        harness.key_press(egui::Key::Escape);
        harness.step();
        harness.hover_at(to + egui::vec2(3.0, 0.0));
        harness.step();
        harness.drop_at(to);
        harness.run();
    };
    // A section in the grid.
    let (verse, chorus) = (section_band(&harness, 3), section_band(&harness, 6));
    give_up(&mut harness, verse, chorus);
    assert_eq!(section_order(&harness), before);
    // The selected bars.
    clicks_at(&mut harness, verse, 2);
    let (four, eight) = (track_row(&harness, 4), track_row(&harness, 8));
    give_up(&mut harness, four, eight);
    assert_eq!(section_order(&harness), before);
    assert_eq!(selected(&harness), Some((2, 4)));
    // A section in the list.
    harness.get_by_label("Song tab").click();
    harness.run();
    let (verse, chorus) = (
        section_row(&harness, "Verse"),
        section_row(&harness, "Chorus"),
    );
    give_up(&mut harness, verse, chorus);
    assert_eq!(section_order(&harness), before);
}

/// A section carried by its name hangs on the mouse with its bars, half transparent; the one
/// it would trade places with is marked.
#[test]
fn a_carried_section_matches_its_snapshot() {
    let _gpu = common::lock_gpu();
    let mut harness = carrying_harness();
    let (from, to) = (section_band(&harness, 3), section_band(&harness, 6));
    carry(&mut harness, from, to);
    harness.snapshot("grid_carried_section");
}

/// Selected bars being moved: a line shows where they go in.
#[test]
fn carried_bars_match_their_snapshot() {
    let _gpu = common::lock_gpu();
    let mut harness = carrying_harness();
    let verse = section_band(&harness, 3);
    clicks_at(&mut harness, verse, 2);
    let (from, to) = (track_row(&harness, 4), track_row(&harness, 7));
    carry(&mut harness, from, to);
    harness.snapshot("grid_carried_bars");
}

/// Two selected rows of the Song tab's list hang on the mouse the same way.
#[test]
fn carried_section_rows_match_their_snapshot() {
    let _gpu = common::lock_gpu();
    let mut harness = carrying_harness();
    harness.get_by_label("Song tab").click();
    harness.run();
    select_section(&mut harness, "Intro");
    let verse = section_row(&harness, "Verse");
    click_with(&mut harness, verse, egui::Modifiers::SHIFT);
    let to = section_row(&harness, "Chorus");
    carry(&mut harness, verse, to - egui::vec2(0.0, 4.0));
    harness.snapshot("song_tab_carried_sections");
}

/// Three tracks, for the pictures.
fn carrying_harness() -> Harness<'static, GuitarScoreApp> {
    let mut harness = song_with_sections(true);
    let editor = harness.state_mut().document_mut().unwrap().editor_mut();
    for _ in 0..2 {
        let track = gscore_model::TrackIndex::new(0);
        let _ = editor
            .execute_command(Command::DuplicateTrack { track })
            .unwrap();
    }
    harness.run();
    harness
}

fn carry(harness: &mut Harness<'static, GuitarScoreApp>, from: egui::Pos2, to: egui::Pos2) {
    harness.hover_at(from);
    harness.run();
    harness.drag_at(from);
    harness.step();
    harness.hover_at(from.lerp(to, 0.5));
    harness.step();
    harness.hover_at(to + egui::vec2(7.0, 0.0));
    harness.run_steps(4);
}

#[test]
fn a_section_row_selects_all_its_bars_in_every_track() {
    let mut harness = song_with_sections(false);
    harness.get_by_label("Song tab").click();
    harness.run();
    // The Verse lasts from bar 3 to the bar before the Chorus (bar 5).
    select_section(&mut harness, "Verse");
    let app = harness.state();
    assert_eq!(
        app.selection(),
        Some(MeasureSelection {
            anchor: 2,
            focus: 4,
            track: None,
        })
    );
    let editor = app.document().expect("a document").editor();
    assert_eq!(
        editor.selection(),
        Some(Selection::Measures {
            anchor: MeasureIndex::new(2),
            focus: MeasureIndex::new(4),
            track: None,
        })
    );
    // The cursor is on the section's first bar, so the score shows it.
    assert_eq!(editor.cursor().measure, MeasureIndex::new(2));
    // The last section runs to the song's last bar.
    select_section(&mut harness, "Chorus");
    assert_eq!(
        harness.state().selection(),
        Some(MeasureSelection {
            anchor: 5,
            focus: 8,
            track: None,
        })
    );
}

/// Clicks at `pos` with `modifiers` held.
fn click_with(
    harness: &mut Harness<'static, GuitarScoreApp>,
    pos: egui::Pos2,
    modifiers: egui::Modifiers,
) {
    harness
        .input_mut()
        .events
        .push(egui::Event::ModifiersChanged(modifiers));
    harness.hover_at(pos);
    for pressed in [true, false] {
        harness.input_mut().events.push(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers,
        });
    }
    harness.run();
    harness
        .input_mut()
        .events
        .push(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
    harness.run();
}

/// Shift-click on a section row grows the selection to take in that section and every
/// one between, in either direction.
#[test]
fn shift_click_in_the_section_list_selects_several_sections() {
    let mut harness = song_with_sections(false);
    harness.get_by_label("Song tab").click();
    harness.run();
    select_section(&mut harness, "Verse");
    let chorus = harness.get_by_label("Go to section Chorus").rect().center();
    click_with(&mut harness, chorus, egui::Modifiers::SHIFT);
    let span = |harness: &Harness<'static, GuitarScoreApp>| {
        harness
            .state()
            .selection()
            .map(|selection| (selection.start(), selection.end()))
    };
    assert_eq!(span(&harness), Some((2, 8)), "Verse and Chorus");
    // Up again: the Intro joins, the far end stays.
    let intro = harness.get_by_label("Go to section Intro").rect().center();
    click_with(&mut harness, intro, egui::Modifiers::SHIFT);
    assert_eq!(span(&harness), Some((0, 8)), "every section");
    // A plain click selects one section again.
    select_section(&mut harness, "Verse");
    assert_eq!(span(&harness), Some((2, 4)));
}

#[test]
fn the_song_tab_edits_the_song_and_undoes_a_field_as_one_step() {
    let mut harness = song_with_sections(false);
    harness.get_by_label("Song tab").click();
    harness.run();
    harness.get_by_label("Title field").click();
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    harness.run();
    harness.get_by_label("Title field").type_text("A new title");
    harness.run();
    assert_eq!(
        harness.state().document().unwrap().song().title(),
        "A new title"
    );
    // Enter leaves the field; Undo then takes the whole typing back, not one letter.
    harness.key_press(egui::Key::Enter);
    harness.run();
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    harness.run();
    assert_eq!(
        harness.state().document().unwrap().song().title(),
        "Note Lengths"
    );
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Y);
    harness.run();
    assert_eq!(
        harness.state().document().unwrap().song().title(),
        "A new title"
    );
}

/// Tab goes from field to field with the whole text selected, so it can be copied, and
/// pasting or typing replaces it. A click only places the cursor.
#[test]
fn tabbing_through_the_song_fields_selects_their_text() {
    let mut harness = song_with_sections(false);
    harness.get_by_label("Song tab").click();
    harness.run();
    let info = |harness: &Harness<'static, GuitarScoreApp>| {
        harness.state().document().unwrap().song().info()
    };
    let (title, artist) = (info(&harness).title, info(&harness).artist);
    // From the title over the subtitle to the artist, and paste.
    harness.get_by_label("Title field").click();
    harness.run();
    for _ in 0..2 {
        harness.key_press(egui::Key::Tab);
        harness.run();
    }
    assert!(harness.get_by_label("Artist field").is_focused());
    harness.event(egui::Event::Paste("The Band".to_owned()));
    harness.run();
    assert_eq!(info(&harness).artist, "The Band", "it was {artist:?}");
    // Back again: pasting once more replaces it, it is not added to it.
    harness.key_press(egui::Key::Tab);
    harness.run();
    harness.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::Tab);
    harness.run();
    assert!(harness.get_by_label("Artist field").is_focused());
    harness.event(egui::Event::Copy);
    harness.step();
    let copied = harness.output().platform_output.commands.clone();
    assert!(
        copied.iter().any(
            |command| matches!(command, egui::OutputCommand::CopyText(text) if text == "The Band")
        ),
        "the selected text is copied: {copied:?}"
    );
    harness.event(egui::Event::Paste("Another Band".to_owned()));
    harness.run();
    assert_eq!(info(&harness).artist, "Another Band");
    assert_eq!(info(&harness).title, title, "the other fields stay");
}

#[test]
fn the_song_tab_matches_its_snapshot() {
    let _gpu = common::lock_gpu();
    let mut harness = song_with_sections(true);
    harness.get_by_label("Song tab").click();
    harness.run();
    harness.snapshot("song_panel");
}

/// Clicks at `pos` with `modifiers` held for the click (the modifiers stay held until the
/// frame has run, so the widget sees them).
fn click_at(
    harness: &mut Harness<'static, GuitarScoreApp>,
    pos: egui::Pos2,
    modifiers: egui::Modifiers,
) {
    harness
        .input_mut()
        .events
        .push(egui::Event::ModifiersChanged(modifiers));
    harness.hover_at(pos);
    for pressed in [true, false] {
        harness.input_mut().events.push(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers,
        });
    }
    harness.run();
    if modifiers != egui::Modifiers::NONE {
        harness
            .input_mut()
            .events
            .push(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
        harness.run();
    }
}

/// A spot on the sections in the grid's ruler (under the measure numbers) on `measure`.
fn section_band(harness: &Harness<'static, GuitarScoreApp>, measure: usize) -> egui::Pos2 {
    let ruler = harness.get_by_label("Measure ruler").rect();
    ruler.left_top() + egui::vec2(24.0 * measure as f32 + 12.0, 21.0)
}

/// Clicks `pos` `count` times, quickly enough for a double or triple click.
fn clicks_at(harness: &mut Harness<'static, GuitarScoreApp>, pos: egui::Pos2, count: usize) {
    // Any clicks before are long over.
    harness.hover_at(pos);
    harness.run_steps(8);
    for _ in 0..count {
        for pressed in [true, false] {
            harness.input_mut().events.push(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
        }
        harness.step();
    }
    harness.run();
}

#[test]
fn clicks_on_a_section_in_the_grid_go_there_select_it_or_the_song() {
    let mut harness = song_with_sections(false);
    let bars = |anchor, focus| {
        Some(MeasureSelection {
            anchor,
            focus,
            track: None,
        })
    };
    let cursor = |harness: &Harness<'static, GuitarScoreApp>| {
        let editor = harness.state().document().unwrap().editor();
        editor.cursor().measure.get()
    };
    // The Verse is bars 3 to 5: a click in the middle of it goes to its first bar.
    let pos = section_band(&harness, 3);
    clicks_at(&mut harness, pos, 1);
    assert_eq!((harness.state().selection(), cursor(&harness)), (None, 2));
    clicks_at(&mut harness, pos, 2);
    assert_eq!(
        (harness.state().selection(), cursor(&harness)),
        (bars(2, 4), 2)
    );
    clicks_at(&mut harness, pos, 3);
    assert_eq!(
        (harness.state().selection(), cursor(&harness)),
        (bars(0, 8), 2)
    );
    // As on a bar, one click drops the selection.
    clicks_at(&mut harness, pos, 1);
    assert_eq!(harness.state().selection(), None);
    clicks_at(&mut harness, pos, 2);
    // A shift click on the Chorus's name extends the selection over the whole Chorus
    // (bars 6-9).
    let pos = section_band(&harness, 6);
    click_at(&mut harness, pos, egui::Modifiers::SHIFT);
    assert_eq!(
        harness.state().selection(),
        Some(MeasureSelection {
            anchor: 2,
            focus: 8,
            track: None,
        })
    );
}

#[test]
fn shift_up_and_down_narrow_a_sections_selection_to_the_cursor_track() {
    let mut harness = song_with_sections(false);
    harness.get_by_label("Song tab").click();
    harness.run();
    select_section(&mut harness, "Verse");
    assert_eq!(
        harness
            .state()
            .selection()
            .and_then(|selection| selection.track),
        None
    );
    // Every track is selected already: the key narrows the selection to the cursor's
    // track, and the other direction takes in every track again.
    harness.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::ArrowUp);
    harness.run();
    assert_eq!(
        harness
            .state()
            .selection()
            .and_then(|selection| selection.track),
        Some(0)
    );
    harness.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::ArrowDown);
    harness.run();
    assert_eq!(
        harness
            .state()
            .selection()
            .and_then(|selection| selection.track),
        None
    );
}

/// The notes of `track`'s `measure` (string and fret).
fn notes_in(
    harness: &Harness<'static, GuitarScoreApp>,
    track: usize,
    measure: usize,
) -> Vec<(u8, u8)> {
    let song = harness.state().document().unwrap().song();
    let position = gscore_model::BeatPosition {
        track: gscore_model::TrackIndex::new(track),
        staff: gscore_model::StaffIndex::new(0),
        measure: MeasureIndex::new(measure),
        voice: gscore_model::VoiceIndex::new(0),
        beat: gscore_model::BeatIndex::new(0),
    };
    let Some(measure) = song.measure_at(position) else {
        return Vec::new();
    };
    measure
        .voices()
        .flat_map(|voice| voice.beats())
        .flat_map(|beat| beat.notes())
        .map(|note| {
            (
                note.string().map(|string| string.get()).unwrap_or(0),
                note.fret().map(|fret| fret.get()).unwrap_or(0),
            )
        })
        .collect()
}

#[test]
fn a_section_copies_and_pastes_its_bars_after_itself_in_every_track() {
    let mut harness = song_with_sections(false);
    // A second track, so the copy proves it takes every track.
    {
        let editor = harness
            .state_mut()
            .document_mut()
            .expect("a document")
            .editor_mut();
        editor
            .execute_command(Command::DuplicateTrack {
                track: gscore_model::TrackIndex::new(0),
            })
            .expect("the track is duplicated");
    }
    harness.run();
    harness.get_by_label("Song tab").click();
    harness.run();
    select_section(&mut harness, "Verse");
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::C);
    harness.run();
    assert_eq!(
        harness
            .state()
            .document()
            .unwrap()
            .editor()
            .clipboard_text()
            .as_deref(),
        Some("GuitarScore: 3 bars of 2 tracks")
    );
    // Pasting with the selection still on the section puts a copy right after it.
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::V);
    harness.run();
    let song = harness.state().document().unwrap().song();
    assert_eq!(song.measure_count(), 12);
    for track in 0..2 {
        assert_eq!(
            notes_in(&harness, track, 5),
            notes_in(&harness, track, 2),
            "track {track}'s copy"
        );
        assert_eq!(notes_in(&harness, track, 7), notes_in(&harness, track, 4));
    }
    assert_eq!(
        harness.state().selection(),
        Some(MeasureSelection {
            anchor: 5,
            focus: 7,
            track: None,
        })
    );
}

#[test]
fn ctrl_shift_c_and_v_copy_every_track_and_ask_where_to_paste() {
    let mut harness = song_with_sections(false);
    // A second track, to prove that copying one track's bars takes every track.
    {
        let editor = harness
            .state_mut()
            .document_mut()
            .expect("a document")
            .editor_mut();
        editor
            .execute_command(Command::DuplicateTrack {
                track: gscore_model::TrackIndex::new(0),
            })
            .expect("the track is duplicated");
    }
    harness.run();
    let grid = harness.get_by_label("Song grid").rect();
    let cell = |measure: usize| grid.left_top() + egui::vec2(24.0 * measure as f32 + 12.0, 12.0);
    // A bar selection in the first track only: bar 3, shift-clicked to bar 4.
    click_at(&mut harness, cell(2), egui::Modifiers::NONE);
    click_at(&mut harness, cell(3), egui::Modifiers::SHIFT);
    assert_eq!(
        harness
            .state()
            .selection()
            .and_then(|selection| selection.track),
        Some(0)
    );
    let ctrl_shift = egui::Modifiers {
        command: true,
        shift: true,
        ..egui::Modifiers::NONE
    };
    harness.key_press_modifiers(ctrl_shift, egui::Key::C);
    harness.run();
    assert_eq!(
        harness
            .state()
            .document()
            .unwrap()
            .editor()
            .clipboard_text()
            .as_deref(),
        Some("GuitarScore: 2 bars of 2 tracks")
    );
    harness.key_press_modifiers(ctrl_shift, egui::Key::V);
    harness.run();
    // The dialog asks where the bars go.
    harness.get_by_label("Before the selection");
    harness.get_by_label("After the selection");
    harness.get_by_label("After the selection").click();
    harness.run();
    harness.get_by_label("Paste").click();
    harness.run();
    let song = harness.state().document().unwrap().song();
    assert_eq!(song.measure_count(), 11);
    for track in 0..2 {
        assert_eq!(
            notes_in(&harness, track, 4),
            notes_in(&harness, track, 2),
            "track {track}'s pasted bar"
        );
        assert_eq!(notes_in(&harness, track, 5), notes_in(&harness, track, 3));
    }
}

#[test]
fn dragging_a_section_name_onto_another_swaps_their_bars() {
    let mut harness = song_with_sections(false);
    // The Verse's bars (3-5) and the Chorus's (6-9), as they are now.
    let verse: Vec<Vec<(u8, u8)>> = (2..=4)
        .map(|measure| notes_in(&harness, 0, measure))
        .collect();
    let chorus: Vec<Vec<(u8, u8)>> = (5..=8)
        .map(|measure| notes_in(&harness, 0, measure))
        .collect();
    // Drag the Verse's name in the ruler onto the Chorus's.
    let from = section_band(&harness, 3);
    let to = section_band(&harness, 6);
    harness.hover_at(from);
    harness.run();
    harness.drag_at(from);
    harness.step();
    harness.hover_at(from + egui::vec2(10.0, 0.0));
    harness.step();
    harness.hover_at(to);
    harness.step();
    harness.drop_at(to);
    harness.run();
    // The two sections trade places, bars and names with them.
    let song = harness.state().document().unwrap().song();
    assert_eq!(
        song.section(MeasureIndex::new(2))
            .map(|section| section.title),
        Some("Chorus".to_owned())
    );
    assert_eq!(
        song.section(MeasureIndex::new(6))
            .map(|section| section.title),
        Some("Verse".to_owned())
    );
    for (index, notes) in chorus.iter().enumerate() {
        assert_eq!(
            &notes_in(&harness, 0, 2 + index),
            notes,
            "the Chorus's bar {index} moved"
        );
    }
    for (index, notes) in verse.iter().enumerate() {
        assert_eq!(
            &notes_in(&harness, 0, 6 + index),
            notes,
            "the Verse's bar {index} moved"
        );
    }
    // The dragged section (the Verse) is selected where it went.
    assert_eq!(
        harness.state().selection(),
        Some(MeasureSelection {
            anchor: 6,
            focus: 8,
            track: None,
        })
    );
}

#[test]
fn the_paste_dialog_matches_its_snapshot() {
    let _gpu = common::lock_gpu();
    let mut harness = song_with_sections(true);
    harness.get_by_label("Song tab").click();
    harness.run();
    select_section(&mut harness, "Verse");
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::C);
    harness.run();
    let ctrl_shift = egui::Modifiers {
        command: true,
        shift: true,
        ..egui::Modifiers::NONE
    };
    harness.key_press_modifiers(ctrl_shift, egui::Key::V);
    harness.run();
    harness.snapshot("paste_around");
}

/// All and None tick and clear what comes along at once, and only that.
#[test]
fn the_paste_dialog_includes_all_or_none_at_once() {
    let mut harness = song_with_sections(true);
    harness.get_by_label("Song tab").click();
    harness.run();
    select_section(&mut harness, "Verse");
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::C);
    harness.run();
    let ctrl_shift = egui::Modifiers {
        command: true,
        shift: true,
        ..egui::Modifiers::NONE
    };
    harness.key_press_modifiers(ctrl_shift, egui::Key::V);
    harness.run();
    let ticked = |harness: &Harness<'static, GuitarScoreApp>, label: &str| {
        let boxes = harness.get_by_role_and_label(egui::accesskit::Role::CheckBox, label);
        egui_kittest::kittest::NodeT::accesskit_node(&boxes).toggled()
            == Some(egui::accesskit::Toggled::True)
    };
    let included = [
        "Time signatures",
        "Tempo",
        "Sections",
        "Texts",
        "Automations",
    ];
    for (button, on) in [("Include none", false), ("Include all", true)] {
        harness.get_by_label(button).click();
        harness.run();
        for label in included {
            assert_eq!(ticked(&harness, label), on, "{button}: {label}");
        }
        assert!(ticked(&harness, "Keep the pitch"), "not one of them");
    }
}

/// A beat copied before the track was tuned a tone higher: the window warns that its open
/// low string is below the strings now.
#[test]
fn pasted_beats_keep_their_pitch_and_warn_about_low_notes() {
    use gscore_edit::{BeatSpot, Command, Selection};
    use gscore_model::{BeatIndex, Fret, MeasureIndex, Pitch, StringNumber};
    let _gpu = common::lock_gpu();
    let mut harness = song_with_sections(true);
    let editor = harness.state_mut().document_mut().unwrap().editor_mut();
    let at = editor.cursor().position();
    let spot = BeatSpot {
        measure: MeasureIndex::new(0),
        beat: BeatIndex::new(0),
    };
    let beat = Selection::Beats {
        track: at.track,
        staff: at.staff,
        voice: at.voice,
        anchor: spot,
        focus: spot,
    };
    for command in [
        Command::SetBeatRest { at },
        Command::SetFret {
            at,
            string: StringNumber::new(6).unwrap(),
            fret: Fret::OPEN,
        },
    ] {
        let _ = editor.execute_command(command).unwrap();
    }
    editor.set_selection(Some(beat));
    let _ = editor.copy_selection().unwrap();
    let strings = [42, 47, 52, 57, 61, 66].map(|pitch| Pitch::new(pitch).unwrap());
    let _ = editor
        .execute_command(Command::SetTrackTuning {
            track: at.track,
            strings: strings.to_vec(),
            capo: 0,
        })
        .unwrap();
    editor.set_selection(Some(beat));
    harness.run();
    let ctrl_shift = egui::Modifiers::COMMAND | egui::Modifiers::SHIFT;
    harness.key_press_modifiers(ctrl_shift, egui::Key::V);
    harness.run();
    harness.get_by_label("Keep the pitch").click();
    harness.run();
    harness.snapshot("paste_beats_low_notes");
    harness.get_by_label("Paste").click();
    harness.run();
    let document = harness.state().document().unwrap();
    let beat = document.song().beat(at).unwrap();
    let notes: Vec<_> = beat.notes().map(|note| note.steps_from_open()).collect();
    assert_eq!(notes, [Some(-2)]);
}

/// The center of a section's row in the Song tab's table.
fn section_row(harness: &Harness<'static, GuitarScoreApp>, title: &str) -> egui::Pos2 {
    harness
        .get_by_label(&format!("Go to section {title}"))
        .rect()
        .center()
}

#[test]
fn dragging_a_section_row_in_the_song_tab_swaps_the_sections() {
    let mut harness = song_with_sections(false);
    harness.get_by_label("Song tab").click();
    harness.run();
    // Selecting the Verse first shows the drag dropping that selection.
    select_section(&mut harness, "Verse");
    assert!(harness.state().selection().is_some());
    // Drag the Chorus's row onto the Verse's.
    let from = section_row(&harness, "Chorus");
    let to = section_row(&harness, "Verse");
    harness.hover_at(from);
    harness.run();
    harness.drag_at(from);
    harness.step();
    harness.hover_at(from + egui::vec2(10.0, 0.0));
    harness.step();
    // While dragging, the old selection is gone: only the dragged section is marked.
    assert_eq!(harness.state().selection(), None);
    harness.hover_at(to);
    harness.step();
    harness.drop_at(to);
    harness.run();
    // The Chorus's bars now start where the Verse did, and the Verse's after them.
    let song = harness.state().document().unwrap().song();
    assert_eq!(
        song.section(MeasureIndex::new(2))
            .map(|section| section.title),
        Some("Chorus".to_owned())
    );
    assert_eq!(
        song.section(MeasureIndex::new(6))
            .map(|section| section.title),
        Some("Verse".to_owned())
    );
    assert_eq!(
        harness.state().selection(),
        Some(MeasureSelection {
            anchor: 2,
            focus: 5,
            track: None,
        })
    );
}

/// Several sections selected with shift-click are dragged together: the run swaps with
/// the section it is dropped on, and stays selected where it went.
#[test]
fn several_selected_sections_are_dragged_together() {
    let mut harness = song_with_sections(false);
    harness.get_by_label("Song tab").click();
    harness.run();
    // Intro (bars 1-2) and Verse (3-5) selected together.
    select_section(&mut harness, "Intro");
    let verse = section_row(&harness, "Verse");
    click_with(&mut harness, verse, egui::Modifiers::SHIFT);
    assert_eq!(
        harness
            .state()
            .selection()
            .map(|selection| (selection.start(), selection.end())),
        Some((0, 4))
    );
    // Drag the Verse's row (part of the selection) onto the Chorus's.
    let to = section_row(&harness, "Chorus");
    harness.hover_at(verse);
    harness.run();
    harness.drag_at(verse);
    harness.step();
    harness.hover_at(verse + egui::vec2(10.0, 0.0));
    harness.step();
    // The selection stays while the run is dragged.
    assert!(harness.state().selection().is_some());
    harness.hover_at(to);
    harness.step();
    harness.drop_at(to);
    harness.run();
    // The Chorus (bars 6-9) comes first, then the Intro and the Verse.
    let song = harness.state().document().unwrap().song();
    let order: Vec<(usize, String)> = (0..song.measure_count())
        .filter_map(|measure| {
            song.section(MeasureIndex::new(measure))
                .map(|section| (measure, section.title))
        })
        .collect();
    assert_eq!(
        order,
        [
            (0, "Chorus".to_owned()),
            (4, "Intro".to_owned()),
            (6, "Verse".to_owned())
        ]
    );
    assert_eq!(
        harness
            .state()
            .selection()
            .map(|selection| (selection.start(), selection.end())),
        Some((4, 8))
    );
}

#[test]
fn starting_a_section_drag_in_the_ruler_drops_the_selection() {
    let mut harness = song_with_sections(false);
    // Select the Verse from the ruler, then drag the Chorus.
    let verse = section_band(&harness, 3);
    clicks_at(&mut harness, verse, 2);
    assert_eq!(
        harness.state().selection(),
        Some(MeasureSelection {
            anchor: 2,
            focus: 4,
            track: None,
        })
    );
    let from = section_band(&harness, 6);
    let to = section_band(&harness, 3);
    harness.hover_at(from);
    harness.run();
    harness.drag_at(from);
    harness.step();
    harness.hover_at(from + egui::vec2(10.0, 0.0));
    harness.step();
    // Only the dragged section is marked while it moves.
    assert_eq!(harness.state().selection(), None);
    harness.hover_at(to);
    harness.step();
    harness.drop_at(to);
    harness.run();
    // The Chorus was dropped on the Verse, so their bars trade places.
    let song = harness.state().document().unwrap().song();
    assert_eq!(
        song.section(MeasureIndex::new(2))
            .map(|section| section.title),
        Some("Chorus".to_owned())
    );
    assert_eq!(
        song.section(MeasureIndex::new(6))
            .map(|section| section.title),
        Some("Verse".to_owned())
    );
}

#[test]
fn the_paste_dialog_pastes_at_a_typed_bar_and_can_overwrite() {
    let mut harness = song_with_sections(false);
    harness.get_by_label("Song tab").click();
    harness.run();
    select_section(&mut harness, "Verse");
    let verse: Vec<Vec<(u8, u8)>> = (2..=4)
        .map(|measure| notes_in(&harness, 0, measure))
        .collect();
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::C);
    harness.run();
    let ctrl_shift = egui::Modifiers {
        command: true,
        shift: true,
        ..egui::Modifiers::NONE
    };
    harness.key_press_modifiers(ctrl_shift, egui::Key::V);
    harness.run();
    // At bar 6, writing over the bars there: the song keeps its nine bars.
    harness.get_by_label("At bar").click();
    harness.get_by_label("Paste bar").click();
    harness.run();
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    harness.get_by_label("Paste bar").type_text("6");
    harness.run();
    harness.key_press(egui::Key::Enter);
    harness.run();
    harness
        .get_by_label_contains("Overwrite the bars there")
        .click();
    harness.run();
    harness.get_by_label("Paste").click();
    harness.run();
    let song = harness.state().document().unwrap().song();
    assert_eq!(song.measure_count(), 9);
    for (index, notes) in verse.iter().enumerate() {
        assert_eq!(&notes_in(&harness, 0, 5 + index), notes);
    }
    // One track, so the paste selects that track's row.
    assert_eq!(
        harness.state().selection(),
        Some(MeasureSelection {
            anchor: 5,
            focus: 7,
            track: Some(0),
        })
    );
}

#[test]
fn a_section_row_dropped_off_the_table_or_on_itself_swaps_nothing() {
    let mut harness = song_with_sections(false);
    harness.get_by_label("Song tab").click();
    harness.run();
    let before = harness.state().document().unwrap().editor().undo_depth();
    let from = section_row(&harness, "Chorus");
    let over = section_row(&harness, "Verse");
    // Over the Verse's row, then off the table (onto the score) before dropping.
    let off = egui::pos2(200.0, 300.0);
    // And over the Verse's row, then back onto the dragged row itself.
    for drop in [off, from] {
        harness.hover_at(from);
        harness.run();
        harness.drag_at(from);
        harness.step();
        harness.hover_at(from + egui::vec2(10.0, 0.0));
        harness.step();
        harness.hover_at(over);
        harness.step();
        harness.hover_at(drop);
        harness.step();
        harness.drop_at(drop);
        harness.run();
        let song = harness.state().document().unwrap().song();
        assert_eq!(
            song.section(MeasureIndex::new(2))
                .map(|section| section.title),
            Some("Verse".to_owned()),
            "dropped at {drop:?}"
        );
        assert_eq!(
            harness.state().document().unwrap().editor().undo_depth(),
            before
        );
    }
}

/// Starts playback to ALSA's silent "Midi Through" port; false (test skipped) without one.
fn start_playing(harness: &mut Harness<'static, GuitarScoreApp>) -> bool {
    const THROUGH: &str = "Midi Through";
    let playback = harness.state_mut().playback_mut();
    let port = playback.refresh_ports().ok().and_then(|()| {
        playback
            .ports()
            .iter()
            .find(|p| p.contains(THROUGH))
            .cloned()
    });
    let Some(port) = port else {
        eprintln!("skipped: no \"{THROUGH}\" MIDI port");
        return false;
    };
    harness.state_mut().playback_mut().choose_port(Some(port));
    harness.get_by_label("Play").click();
    harness.step();
    let started = Instant::now();
    while harness.state().playback().state() != gscore_play::PlayState::Playing {
        assert!(started.elapsed() < Duration::from_secs(5), "did not start");
        std::thread::sleep(Duration::from_millis(10));
    }
    true
}

#[test]
fn a_paste_from_the_paste_dialog_stops_playback_like_any_edit() {
    let mut harness = song_with_sections(false);
    harness.get_by_label("Song tab").click();
    harness.run();
    select_section(&mut harness, "Verse");
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::C);
    harness.run();
    if !start_playing(&mut harness) {
        return;
    }
    assert!(harness.state().playback().sequence().is_some());
    let ctrl_shift = egui::Modifiers {
        command: true,
        shift: true,
        ..egui::Modifiers::NONE
    };
    harness.key_press_modifiers(ctrl_shift, egui::Key::V);
    harness.run();
    harness.get_by_label("Paste").click();
    harness.step();
    assert_eq!(
        harness.state().document().unwrap().song().measure_count(),
        12
    );
    // The old song's sequence is gone: the next play builds the song as it is now.
    assert!(harness.state().playback().sequence().is_none());
    // The player stops on its own thread.
    let stopping = Instant::now();
    while harness.state().playback().state() == gscore_play::PlayState::Playing {
        assert!(stopping.elapsed() < Duration::from_secs(5), "still playing");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// A spot in the one track's row of the grid on `measure` (1-based, as the ruler counts).
fn track_row(harness: &Harness<'static, GuitarScoreApp>, measure: usize) -> egui::Pos2 {
    let grid = harness.get_by_label("Song grid").rect();
    grid.left_top() + egui::vec2(24.0 * (measure - 1) as f32 + 12.0, 12.0)
}

/// Drags in the grid from `from` to `to`, a frame per step as a hand would.
fn drag_in_grid(harness: &mut Harness<'static, GuitarScoreApp>, from: egui::Pos2, to: egui::Pos2) {
    harness.hover_at(from);
    harness.run();
    harness.drag_at(from);
    harness.step();
    harness.hover_at(from + egui::vec2(6.0, 0.0));
    harness.step();
    harness.hover_at(to);
    harness.step();
    harness.drop_at(to);
    harness.run();
}

/// A click on a bar goes there, a double click selects it in every track, a triple click the
/// track's whole row.
#[test]
fn more_clicks_on_a_bar_in_the_grid_select_more() {
    let selected = |times: usize| {
        let mut harness = song_with_sections(false);
        let at = track_row(&harness, 3);
        harness.hover_at(at);
        harness.run();
        // In one frame: a test's frames are too far apart for a double click.
        for press in 0..times * 2 {
            harness.input_mut().events.push(egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed: press % 2 == 0,
                modifiers: egui::Modifiers::NONE,
            });
        }
        harness.run();
        let cursor = harness.state().document().unwrap().editor().cursor();
        assert_eq!(cursor.measure.get(), 2, "{times} clicks");
        harness.state().selection()
    };
    assert_eq!(selected(1), None);
    assert_eq!(selected(2), Some(MeasureSelection::new(2)));
    assert_eq!(selected(3), Some(MeasureSelection::on(0, 0).to(8)));
}

#[test]
fn dragging_the_selected_bars_moves_them_by_as_many_bars() {
    let mut harness = song_with_sections(false);
    let bars: Vec<Vec<(u8, u8)>> = (0..9)
        .map(|measure| notes_in(&harness, 0, measure))
        .collect();
    // Select bars 2-3 by dragging over them.
    let (two, three) = (track_row(&harness, 2), track_row(&harness, 3));
    drag_in_grid(&mut harness, two, three);
    assert_eq!(
        harness.state().selection(),
        Some(MeasureSelection {
            anchor: 1,
            focus: 2,
            track: Some(0),
        })
    );
    // Grab them at bar 3 and drop four bars to the right: they now start at bar 6.
    let seven = track_row(&harness, 7);
    drag_in_grid(&mut harness, three, seven);
    let song = harness.state().document().unwrap().song();
    assert_eq!(song.measure_count(), 9, "bars move, none are added");
    // Bars 4-7 moved left by two; the dragged ones follow them.
    let order = [0, 3, 4, 5, 6, 1, 2, 7, 8];
    for (index, &was) in order.iter().enumerate() {
        assert_eq!(notes_in(&harness, 0, index), bars[was], "bar {}", index + 1);
    }
    // The moved bars stay selected where they went, and the section names moved with
    // their bars: the Verse (bar 3) is at bar 7 now, the Chorus (bar 6) at bar 4.
    assert_eq!(
        harness.state().selection(),
        Some(MeasureSelection {
            anchor: 5,
            focus: 6,
            track: Some(0),
        })
    );
    assert_eq!(
        song.section(MeasureIndex::new(6))
            .map(|section| section.title),
        Some("Verse".to_owned())
    );
    assert_eq!(
        song.section(MeasureIndex::new(3))
            .map(|section| section.title),
        Some("Chorus".to_owned())
    );
    // One undo step puts them back.
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    harness.run();
    for (measure, notes) in bars.iter().enumerate() {
        assert_eq!(&notes_in(&harness, 0, measure), notes);
    }
}

#[test]
fn while_playing_the_hidden_grid_selection_cannot_be_dragged() {
    // Plays a sine-wave SoundFont on the default audio device; skipped where there is none.
    let dir = std::env::temp_dir().join(format!("gscore-grid-playing-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("sine.sf2");
    std::fs::write(&path, gscore_audio::testing::sine_soundfont("Sine")).unwrap();
    let mut harness = song_with_sections(false);
    harness.state_mut().playback_mut().use_soundfont(path);
    let bars: Vec<Vec<(u8, u8)>> = (0..9)
        .map(|measure| notes_in(&harness, 0, measure))
        .collect();
    let (two, three) = (track_row(&harness, 2), track_row(&harness, 3));
    drag_in_grid(&mut harness, two, three);
    assert!(harness.state().selection().is_some());

    harness.state_mut().play_pause();
    let started = Instant::now();
    while harness.state().playback().state() != gscore_play::PlayState::Playing {
        if let Some(notice) = harness.state().notice() {
            eprintln!("skipped: no usable audio device ({notice})");
            return;
        }
        assert!(started.elapsed() < Duration::from_secs(10), "did not start");
        harness.step();
        std::thread::sleep(Duration::from_millis(20));
    }
    // The selection stays (a loop plays it) but is not shown, so a drag from its bars
    // does not move them, as the score hides its selection while playing.
    let seven = track_row(&harness, 7);
    drag_in_grid(&mut harness, three, seven);
    harness.state_mut().play_pause();
    harness.run();
    for (measure, notes) in bars.iter().enumerate() {
        assert_eq!(
            &notes_in(&harness, 0, measure),
            notes,
            "bar {}",
            measure + 1
        );
    }
}

#[test]
fn a_drag_that_starts_outside_the_selection_still_selects() {
    let mut harness = song_with_sections(false);
    let (two, three) = (track_row(&harness, 2), track_row(&harness, 3));
    drag_in_grid(&mut harness, two, three);
    let depth = harness.state().document().unwrap().editor().undo_depth();
    let (five, seven) = (track_row(&harness, 5), track_row(&harness, 7));
    drag_in_grid(&mut harness, five, seven);
    assert_eq!(
        harness.state().selection(),
        Some(MeasureSelection {
            anchor: 4,
            focus: 6,
            track: Some(0),
        })
    );
    assert_eq!(
        harness.state().document().unwrap().editor().undo_depth(),
        depth,
        "nothing moved"
    );
}

#[test]
fn the_paste_dialog_repeats_copies_and_leaves_attributes_out() {
    let _gpu = common::lock_gpu();
    let mut harness = song_with_sections(false);
    harness.get_by_label("Song tab").click();
    harness.run();
    select_section(&mut harness, "Verse");
    let verse: Vec<Vec<(u8, u8)>> = (2..=4)
        .map(|measure| notes_in(&harness, 0, measure))
        .collect();
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::C);
    harness.run();
    let ctrl_shift = egui::Modifiers {
        command: true,
        shift: true,
        ..egui::Modifiers::NONE
    };
    harness.key_press_modifiers(ctrl_shift, egui::Key::V);
    harness.run();
    harness.get_by_label("Automations");
    if let Ok(path) = std::env::var("GSCORE_LANE_PICTURE") {
        let picture = harness.render().unwrap();
        picture.save(path + ".paste.png").unwrap();
    }
    // Two copies, without their section markers, after the selection (bars 6-8).
    harness.get_by_label("Paste copies").click();
    harness.run();
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    harness.get_by_label("Paste copies").type_text("2");
    harness.run();
    harness.key_press(egui::Key::Enter);
    harness.run();
    harness.get_by_label("Sections").click();
    harness.run();
    harness.get_by_label("Paste").click();
    harness.run();
    let song = harness.state().document().unwrap().song();
    assert_eq!(
        song.measure_count(),
        15,
        "nine bars and two copies of three"
    );
    // The copies carry no section marker; the Chorus moved right with its own.
    assert!(song.section(MeasureIndex::new(5)).is_none());
    assert_eq!(
        song.section(MeasureIndex::new(11))
            .map(|section| section.title),
        Some("Chorus".to_owned())
    );
    for copy in 0..2 {
        for (index, notes) in verse.iter().enumerate() {
            let measure = 5 + copy * verse.len() + index;
            assert_eq!(&notes_in(&harness, 0, measure), notes, "bar {measure}");
        }
    }
}

#[test]
fn ctrl_shift_insert_opens_the_paste_dialog_too() {
    let mut harness = song_with_sections(false);
    harness.get_by_label("Song tab").click();
    harness.run();
    select_section(&mut harness, "Verse");
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::C);
    harness.run();
    let ctrl_shift = egui::Modifiers {
        command: true,
        shift: true,
        ..egui::Modifiers::NONE
    };
    harness.key_press_modifiers(ctrl_shift, egui::Key::Insert);
    harness.run();
    harness.get_by_label("After the selection");
}

#[test]
fn a_paste_event_with_shift_opens_the_paste_dialog() {
    // Some platforms send Ctrl+Shift+V as a paste event rather than a key; the held
    // Shift still asks for the dialog.
    let mut harness = song_with_sections(false);
    harness.get_by_label("Song tab").click();
    harness.run();
    select_section(&mut harness, "Verse");
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::C);
    harness.run();
    harness
        .input_mut()
        .events
        .push(egui::Event::ModifiersChanged(egui::Modifiers {
            shift: true,
            ..egui::Modifiers::NONE
        }));
    harness.run();
    harness
        .input_mut()
        .events
        .push(egui::Event::Paste("GuitarScore: 3 bars".to_owned()));
    harness.run();
    harness.get_by_label("After the selection");
    harness
        .input_mut()
        .events
        .push(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
    harness.run();
}

/// Selects from the cursor over the first bar lines in the score, as Shift+Right does: a
/// beat selection, not a bar selection.
fn select_beats_in_the_score(harness: &mut Harness<'static, GuitarScoreApp>) {
    for _ in 0..12 {
        harness.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::ArrowRight);
        harness.run();
    }
    assert!(matches!(
        harness.state().document().unwrap().editor().selection(),
        Some(Selection::Beats { .. })
    ));
}

#[test]
fn ctrl_shift_c_on_a_score_selection_copies_its_bars_for_the_paste_dialog() {
    let mut harness = song_with_sections(false);
    select_beats_in_the_score(&mut harness);
    let ctrl_shift = egui::Modifiers {
        command: true,
        shift: true,
        ..egui::Modifiers::NONE
    };
    harness.key_press_modifiers(ctrl_shift, egui::Key::C);
    harness.run();
    // The beats from bar 1 into bar 3: those three bars, whole.
    assert_eq!(
        harness
            .state()
            .document()
            .unwrap()
            .editor()
            .clipboard_bars(),
        Some(3)
    );
    harness.key_press_modifiers(ctrl_shift, egui::Key::V);
    harness.run();
    harness.get_by_label("After the selection");
}

#[test]
fn the_paste_dialog_for_copied_beats_has_no_places_for_bars_and_waits() {
    let mut harness = song_with_sections(false);
    select_beats_in_the_score(&mut harness);
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::C);
    harness.run();
    let depth = harness.state().document().unwrap().editor().undo_depth();
    let ctrl_shift = egui::Modifiers {
        command: true,
        shift: true,
        ..egui::Modifiers::NONE
    };
    harness.key_press_modifiers(ctrl_shift, egui::Key::V);
    harness.run();
    assert!(harness.query_by_label("After the selection").is_none());
    assert_eq!(
        harness.state().document().unwrap().editor().undo_depth(),
        depth,
        "nothing was pasted"
    );
    // The same strings: there is no pitch to keep, and the beats go to the cursor.
    harness.get_by_label("Keep the pitch");
    harness.get_by_label("Cancel").click();
    harness.run();
    assert!(harness.query_by_label("Keep the pitch").is_none());
}

/// The Song tab has the layout of the view the score shows, and changes it as the layout
/// manager does.
#[test]
fn the_song_tab_sets_the_layout_of_the_view_shown() {
    use gscore_model::{LineBars, LineScope};
    let mut harness = song_with_sections(false);
    // High enough to show the whole tab.
    harness.set_size(egui::vec2(1000.0, 1300.0));
    harness.run();
    let click = |harness: &mut Harness<'static, GuitarScoreApp>, label: &str| {
        harness.get_by_label(label).click();
        harness.run();
    };
    let bars = |harness: &Harness<'static, GuitarScoreApp>, scope| {
        let song = harness.state().document().unwrap().song();
        song.line_rules(scope).and_then(|rules| rules.bars)
    };
    let alone = LineScope::Track(gscore_model::TrackIndex::new(0));
    click(&mut harness, "Song tab");
    click(&mut harness, "Whole song: bars per line");
    click(&mut harness, "3");
    assert_eq!(bars(&harness, alone), Some(LineBars::Number(3)));
    assert_eq!(bars(&harness, LineScope::Song), None);
    // Another view has another layout; the score goes to it.
    click(&mut harness, "View of the layout");
    click(&mut harness, "All tracks");
    click(&mut harness, "Whole song: bars per line");
    click(&mut harness, "5");
    assert_eq!(bars(&harness, LineScope::Song), Some(LineBars::Number(5)));
    assert_eq!(bars(&harness, alone), Some(LineBars::Number(3)));
    // The rest is in the layout manager, in the middle of the screen.
    click(&mut harness, "Views and layouts\u{2026}");
    let close = harness
        .get_by_label("Close Views and layouts: All tracks")
        .rect();
    assert!(close.top() > 300.0 && close.top() < 600.0, "{close:?}");
}

/// Crowded bars have a sign in their section's row, or in the whole song's while the section has
/// none; a click on it opens the layout manager.
#[test]
fn crowded_bars_have_a_sign_in_the_song_tab() {
    let sections = [(0, "Verse"), (2, "Solo"), (10, "Chorus")];
    let mut harness = with_sections(false, "ornaments.gp", sections);
    // High enough to show the whole tab.
    harness.set_size(egui::vec2(1000.0, 1300.0));
    harness.run();
    let click = |harness: &mut Harness<'static, GuitarScoreApp>, label: &str| {
        harness.get_by_label(label).click();
        harness.run();
        harness.run();
    };
    let whole = "Crowded bars in the whole song";
    let solo = "Crowded bars in Solo (bar 3)";
    let signs = |harness: &Harness<'static, GuitarScoreApp>| {
        [whole, solo].map(|label| harness.query_by_label(label).is_some())
    };
    click(&mut harness, "Song tab");
    assert_eq!(signs(&harness), [false, false]);
    click(&mut harness, "Whole song: bars per line");
    click(&mut harness, "8");
    click(&mut harness, "Whole song: even grid");
    click(&mut harness, "On");
    assert_eq!(signs(&harness), [true, false], "no section has a row yet");
    click(&mut harness, "Add a section");
    click(&mut harness, "Solo (bar 3)");
    assert!(signs(&harness)[1], "the section's own row has it");
    click(&mut harness, solo);
    let manager = harness.query_by_label_contains("Close Views and layouts");
    assert!(manager.is_some(), "the layout manager is open");
}

/// [`drag_in_grid`] with Ctrl held.
fn copy_by_drag(harness: &mut Harness<'static, GuitarScoreApp>, from: egui::Pos2, to: egui::Pos2) {
    harness.event(egui::Event::ModifiersChanged(egui::Modifiers::COMMAND));
    drag_in_grid(harness, from, to);
    harness.event(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
    harness.run();
}

#[test]
fn with_ctrl_dragged_bars_and_sections_are_copied() {
    let mut harness = song_with_sections(false);
    let bars = |harness: &Harness<'static, GuitarScoreApp>| -> Vec<Vec<(u8, u8)>> {
        let count = harness.state().document().unwrap().song().measure_count();
        (0..count).map(|bar| notes_in(harness, 0, bar)).collect()
    };
    let before = bars(&harness);
    let undo = |harness: &mut Harness<'static, GuitarScoreApp>| {
        harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
        harness.run();
    };
    // Bars 2-3 over bars 6-7; the song stays as long as it is.
    let (two, three) = (track_row(&harness, 2), track_row(&harness, 3));
    drag_in_grid(&mut harness, two, three);
    let seven = track_row(&harness, 7);
    copy_by_drag(&mut harness, three, seven);
    let mut copied = before.clone();
    copied[5..7].clone_from_slice(&before[1..3]);
    assert_eq!(bars(&harness), copied);
    undo(&mut harness);
    assert_eq!(bars(&harness), before);

    // The Verse (bars 3-5) onto the Chorus (6-9), by its name and by its row.
    let mut copied = before[..5].to_vec();
    copied.extend_from_slice(&before[2..5]);
    let (from, to) = (section_band(&harness, 3), section_band(&harness, 6));
    copy_by_drag(&mut harness, from, to);
    assert_eq!(bars(&harness), copied);
    undo(&mut harness);
    assert_eq!(bars(&harness), before);
    harness.get_by_label("Song tab").click();
    harness.run();
    let (from, to) = (
        section_row(&harness, "Verse"),
        section_row(&harness, "Chorus"),
    );
    copy_by_drag(&mut harness, from, to);
    assert_eq!(bars(&harness), copied);
}

/// While a copy is to go in between, a sign beside the pointer says so: as soon as Shift is
/// held, without moving, for bars side by side and for the rows of the section list.
#[test]
fn a_sign_beside_the_pointer_shows_a_copy_going_in_between() {
    let _gpu = common::lock_gpu();
    let mut harness = song_with_sections(true);
    harness.get_by_label("Song tab").click();
    harness.run();
    let hold = |harness: &mut Harness<'static, GuitarScoreApp>, from: egui::Pos2, to| {
        harness.event(egui::Event::ModifiersChanged(egui::Modifiers::COMMAND));
        harness.hover_at(from);
        harness.run();
        harness.drag_at(from);
        harness.step();
        harness.hover_at(from + egui::vec2(6.0, 6.0));
        harness.step();
        harness.hover_at(to);
        harness.step();
        let both = egui::Modifiers::COMMAND | egui::Modifiers::SHIFT;
        harness.event(egui::Event::ModifiersChanged(both));
        harness.step();
        harness.step();
    };
    let (two, three) = (track_row(&harness, 2), track_row(&harness, 3));
    drag_in_grid(&mut harness, two, three);
    let seven = track_row(&harness, 7);
    hold(&mut harness, three, seven);
    harness.snapshot("insert_sign_bars");
    harness.key_press(egui::Key::Escape);
    harness.drop_at(seven);
    harness.event(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
    harness.run();
    let (from, to) = (
        section_row(&harness, "Verse"),
        section_row(&harness, "Chorus") + egui::vec2(0.0, 6.0),
    );
    hold(&mut harness, from, to);
    harness.snapshot("insert_sign_sections");
}

#[test]
fn with_ctrl_and_shift_a_copy_goes_in_between() {
    let mut harness = song_with_sections(false);
    let bars = |harness: &Harness<'static, GuitarScoreApp>| -> Vec<Vec<(u8, u8)>> {
        let count = harness.state().document().unwrap().song().measure_count();
        (0..count).map(|bar| notes_in(harness, 0, bar)).collect()
    };
    let drag = |harness: &mut Harness<'static, GuitarScoreApp>, from, to| {
        let both = egui::Modifiers::COMMAND | egui::Modifiers::SHIFT;
        harness.event(egui::Event::ModifiersChanged(both));
        drag_in_grid(harness, from, to);
        harness.event(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
        harness.run();
    };
    let before = bars(&harness);
    let with = |range: std::ops::Range<usize>, at: usize| {
        let mut bars = before.clone();
        bars.splice(at..at, before[range].to_vec());
        bars
    };
    let undo = |harness: &mut Harness<'static, GuitarScoreApp>| {
        harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
        harness.run();
        assert_eq!(bars(harness), before);
    };
    // Bars 2-3 before bar 7, dropped on its left half.
    let (two, three) = (track_row(&harness, 2), track_row(&harness, 3));
    drag_in_grid(&mut harness, two, three);
    let seven = track_row(&harness, 7) - egui::vec2(6.0, 0.0);
    drag(&mut harness, three, seven);
    assert_eq!(bars(&harness), with(1..3, 6));
    undo(&mut harness);

    // The Verse (bars 3-5) near the Chorus's end: after it, whole sections stay whole.
    let (from, to) = (section_band(&harness, 3), section_band(&harness, 8));
    drag(&mut harness, from, to);
    assert_eq!(bars(&harness), with(2..5, 9));
    undo(&mut harness);
    harness.get_by_label("Song tab").click();
    harness.run();
    let (from, to) = (
        section_row(&harness, "Chorus"),
        section_row(&harness, "Verse"),
    );
    drag(&mut harness, from, to - egui::vec2(0.0, 6.0));
    assert_eq!(bars(&harness), with(5..9, 2));
    undo(&mut harness);
    let (from, to) = (
        section_row(&harness, "Verse"),
        section_row(&harness, "Chorus"),
    );
    drag(&mut harness, from, to + egui::vec2(0.0, 6.0));
    assert_eq!(bars(&harness), with(2..5, 9));
}
