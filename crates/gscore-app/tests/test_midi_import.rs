//! The import window: it opens for every MIDI file and for a MusicXML score with parts that
//! have no tablature, its choices make the song, and they are kept.
#![allow(clippy::unwrap_used, clippy::panic, unused_crate_dependencies)]

mod common;

use std::path::PathBuf;

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use gscore_app::GuitarScoreApp;

fn midi() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/basic/multi_staff.mid")
}

/// Runs frames until the window is shown (`true`) or a song is open.
fn wait(harness: &mut Harness<'_, GuitarScoreApp>, window: bool) {
    for _ in 0..2000 {
        harness.step();
        let shown = harness.query_by_label_contains("Close Import").is_some();
        let open = harness.state().document().is_some();
        if if window { shown } else { open } {
            harness.run_steps(3);
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("timed out");
}

fn asked() -> Harness<'static, GuitarScoreApp> {
    asked_about(midi())
}

fn asked_about(file: PathBuf) -> Harness<'static, GuitarScoreApp> {
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1200.0, 700.0))
        .wgpu()
        .build_eframe(|cc| GuitarScoreApp::new(&cc.egui_ctx, Some(file)));
    wait(&mut harness, true);
    harness
}

#[test]
fn enter_imports_what_is_proposed() {
    let _gpu = common::lock_gpu();
    let mut harness = asked();
    assert!(harness.state().document().is_none());
    harness.key_press(egui::Key::Enter);
    wait(&mut harness, false);
    assert!(harness.query_by_label("Close Import MIDI").is_none());
    assert_eq!(harness.state().tab_count(), 1);
}

#[test]
fn escape_opens_nothing() {
    let _gpu = common::lock_gpu();
    let mut harness = asked();
    harness.key_press(egui::Key::Escape);
    harness.run_steps(5);
    assert!(harness.query_by_label("Close Import MIDI").is_none());
    assert_eq!(harness.state().tab_count(), 0);
}

#[test]
fn another_instrument_and_tuning_make_another_song() {
    let _gpu = common::lock_gpu();
    let mut harness = asked();
    harness.get_by_label("Instrument of track 1").click();
    harness.run_steps(3);
    harness.get_by_label("Bass").click();
    harness.run_steps(3);
    harness.get_by_label("Tuning of track 1").click();
    harness.run_steps(3);
    harness.snapshot("midi_import_tunings");
    harness.key_press(egui::Key::Escape);
    harness.run_steps(3);
    // Closing the list keeps the window. The fourth track does not fit an E standard.
    harness.get_by_label("Tuning of track 4").click();
    harness.run_steps(3);
    let unfit = "E standard (guitar)  (";
    harness.get_by_label_contains(unfit).scroll_to_me();
    harness.run_steps(30);
    harness.get_by_label_contains(unfit).click();
    harness.run_steps(30);
    assert!(harness.query_by_label_contains(unfit).is_none());
    harness.get_by_label_contains("moved by an octave");
    harness.get_by_label_contains("Drumkit").click();
    harness.run_steps(3);
    harness.snapshot("midi_import");
    harness.get_by_label("Tuning of track 1").click();
    harness.run_steps(3);
    harness.get_by_label_contains("Drop D (bass)").click();
    harness.run_steps(3);
    harness.get_by_label("Import").click();
    wait(&mut harness, false);
    let song = harness.state().document().unwrap().song();
    assert_eq!(song.track_count(), 5);
    let track = song.track(gscore_model::TrackIndex::new(0)).unwrap();
    assert_eq!(track.tuning_name().unwrap().as_deref(), Some("Drop D"));
    assert_eq!(track.string_count(), 4);
}

/// The test song as a score in which the parts `without` have no strings and frets.
fn score(without: &[&str]) -> String {
    let song = midi().with_extension("gp");
    let song = gscore_io::import_guitar_pro_from_bytes(&std::fs::read(song).unwrap()).unwrap();
    let score = String::from_utf8(gscore_io::export_musicxml(&song.song).unwrap()).unwrap();
    let part = |part: &str| {
        if !without
            .iter()
            .any(|id| part.starts_with(&format!(" id=\"{id}\"")))
        {
            return part.to_owned();
        }
        let pieces = part.split("<string>").map(|piece| {
            let end = piece.find("</fret>").map_or(0, |at| at + "</fret>".len());
            &piece[end..]
        });
        pieces.collect()
    };
    let parts: Vec<String> = score.split("<part").map(part).collect();
    parts.join("<part")
}

#[test]
fn a_score_asks_only_about_the_parts_without_tablature() {
    let _gpu = common::lock_gpu();
    let dir = std::env::temp_dir().join(format!("gscore-score-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("The Shelter.musicxml");
    std::fs::write(&file, score(&["P2", "P4"])).unwrap();
    let mut harness = asked_about(file);
    harness.get_by_label("Close Import MusicXML");
    assert!(harness.query_by_label("Rhythm").is_none());
    assert!(harness.query_by_label("Instrument of track 1").is_none());
    harness.get_by_label("Instrument of track 2");
    harness.snapshot("musicxml_import");
    harness.get_by_label("Import").click();
    wait(&mut harness, false);
    let song = harness.state().document().unwrap().song();
    assert_eq!(song.track_count(), 6);
    std::fs::remove_dir_all(dir).unwrap();
}
